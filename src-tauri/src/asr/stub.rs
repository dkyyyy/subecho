//! Heartbeat stub engine — emits a placeholder line whenever it sees
//! non-trivial audio energy. Used as a fallback when no model is installed
//! and as a validation harness for the pipeline event path.

use uuid::Uuid;

use crate::asr::{now_ms, AsrEngine};
use crate::events::SubtitleEvent;

pub struct StubEngine {
    accum: Vec<f32>,
    window_samples: usize,
}

impl StubEngine {
    pub fn new() -> Self {
        Self {
            accum: Vec::with_capacity(16_000),
            window_samples: 16_000, // 1 s at 16 kHz
        }
    }
}

impl AsrEngine for StubEngine {
    fn feed(&mut self, pcm: &[f32], emit: &mut dyn FnMut(SubtitleEvent)) {
        self.accum.extend_from_slice(pcm);
        while self.accum.len() >= self.window_samples {
            let window: Vec<f32> = self.accum.drain(..self.window_samples).collect();
            let rms = (window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32).sqrt();
            tracing::debug!("stub asr window rms={rms:.4}");
            if rms > 0.01 {
                emit(SubtitleEvent {
                    id: Uuid::new_v4().to_string(),
                    ts_ms: now_ms(),
                    source: format!(
                        "[audio detected · rms {:.3}] (stub backend — install a Whisper model for real subtitles)",
                        rms
                    ),
                    translated: None,
                    is_final: true,
                });
            }
        }
    }
}
