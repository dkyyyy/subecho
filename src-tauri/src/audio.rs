//! Audio capture via cpal (WASAPI loopback on Windows).
//!
//! `cpal::Stream` is `!Send + !Sync` (Windows COM constraint), so the stream
//! is owned by a dedicated audio thread and never moves across threads.
//! The thread parks until the supplied stop flag is set.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, StreamConfig};
use crossbeam_channel::Sender;
use rubato::{FftFixedIn, Resampler};
use serde::Serialize;
use tracing::{info, warn};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_output_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.name().ok());

    let mut out = Vec::new();
    for device in host.output_devices()? {
        if let Ok(name) = device.name() {
            out.push(DeviceInfo {
                id: name.clone(),
                is_default: default_name.as_deref() == Some(name.as_str()),
                name,
            });
        }
    }
    Ok(out)
}

fn pick_device(id: Option<&str>) -> Result<Device> {
    let host = cpal::default_host();
    if let Some(id) = id {
        for d in host.output_devices()? {
            if d.name().ok().as_deref() == Some(id) {
                return Ok(d);
            }
        }
        warn!("device '{}' not found, falling back to default", id);
    }
    host.default_output_device()
        .ok_or_else(|| anyhow!("no default output device available"))
}

/// Owns the dedicated audio thread. Drop or call `stop()` to terminate.
pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl AudioCapture {
    pub fn start(device_id: Option<String>, pcm_tx: Sender<Vec<f32>>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();

        // Spin up the audio thread and wait for it to either successfully
        // build the stream or report an error.
        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), String>>(1);

        let join = std::thread::Builder::new()
            .name("subecho-audio".into())
            .spawn(move || {
                let device = match pick_device(device_id.as_deref()) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        return;
                    }
                };

                let stream = match build_stream(&device, pcm_tx) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                if let Err(e) = stream.play() {
                    let _ = init_tx.send(Err(format!("stream.play(): {e}")));
                    return;
                }
                let _ = init_tx.send(Ok(()));

                // Park here until asked to stop. Stream lives on this thread.
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                drop(stream);
            })
            .map_err(|e| anyhow!("spawn audio thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                stop,
                join: Some(join),
            }),
            Ok(Err(msg)) => Err(anyhow!("audio init failed: {msg}")),
            Err(_) => Err(anyhow!("audio init timed out")),
        }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn build_stream(device: &Device, pcm_tx: Sender<Vec<f32>>) -> Result<cpal::Stream> {
    let config = device
        .default_output_config()
        .map_err(|e| anyhow!("no default output config: {e}"))?;
    let sample_format = config.sample_format();
    let stream_config: StreamConfig = config.clone().into();
    let channels_in = stream_config.channels;
    let sample_rate_in = stream_config.sample_rate.0;

    info!(
        "capturing '{}' @ {} Hz / {} ch / {:?}",
        device.name().unwrap_or_default(),
        sample_rate_in,
        channels_in,
        sample_format
    );

    let mut resampler = FixedResampler::new(sample_rate_in, channels_in)?;
    let err_fn = |e| warn!("audio stream error: {e}");

    let stream = match sample_format {
        SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _| {
                resampler.process(data, &pcm_tx);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _| {
                let buf: Vec<f32> = data.iter().map(|s| *s as f32 / i16::MAX as f32).collect();
                resampler.process(&buf, &pcm_tx);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _| {
                let buf: Vec<f32> = data
                    .iter()
                    .map(|s| (*s as f32 - 32768.0) / 32768.0)
                    .collect();
                resampler.process(&buf, &pcm_tx);
            },
            err_fn,
            None,
        ),
        other => return Err(anyhow!("unsupported sample format {:?}", other)),
    }
    .map_err(|e| anyhow!("build_input_stream failed: {e}"))?;

    Ok(stream)
}

/// Downmix + resample interleaved frames to 16 kHz mono.
struct FixedResampler {
    channels_in: u16,
    resampler: Option<FftFixedIn<f32>>,
    mono_buffer: Vec<f32>,
    chunk_size: usize,
}

impl FixedResampler {
    fn new(sample_rate_in: u32, channels_in: u16) -> Result<Self> {
        let chunk_size = (sample_rate_in as usize / 50).max(160);
        let resampler = if sample_rate_in == TARGET_SAMPLE_RATE {
            None
        } else {
            Some(FftFixedIn::<f32>::new(
                sample_rate_in as usize,
                TARGET_SAMPLE_RATE as usize,
                chunk_size,
                2,
                1,
            )?)
        };
        Ok(Self {
            channels_in,
            resampler,
            mono_buffer: Vec::with_capacity(chunk_size * 4),
            chunk_size,
        })
    }

    fn process(&mut self, interleaved: &[f32], tx: &Sender<Vec<f32>>) {
        let ch = self.channels_in as usize;
        if ch <= 1 {
            self.mono_buffer.extend_from_slice(interleaved);
        } else {
            for frame in interleaved.chunks_exact(ch) {
                let sum: f32 = frame.iter().sum();
                self.mono_buffer.push(sum / ch as f32);
            }
        }

        let Some(resampler) = self.resampler.as_mut() else {
            if !self.mono_buffer.is_empty() {
                let _ = tx.try_send(std::mem::take(&mut self.mono_buffer));
            }
            return;
        };

        while self.mono_buffer.len() >= self.chunk_size {
            let chunk: Vec<f32> = self.mono_buffer.drain(..self.chunk_size).collect();
            match resampler.process(&[chunk], None) {
                Ok(out) => {
                    if let Some(ch0) = out.into_iter().next() {
                        let _ = tx.try_send(ch0);
                    }
                }
                Err(e) => warn!("resample error: {e}"),
            }
        }
    }
}
