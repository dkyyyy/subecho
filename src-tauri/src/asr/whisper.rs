//! Real Whisper engine backed by `whisper-rs`.
//!
//! Implements a sliding-window streaming approach: accumulates PCM in a ring
//! buffer, and every `STEP_SAMPLES` new samples runs `whisper_full()` on the
//! most recent `WINDOW_SAMPLES` of audio. New segments (compared to the
//! previous run) are emitted as subtitle events.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use uuid::Uuid;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::asr::{now_ms, AsrEngine};
use crate::events::SubtitleEvent;

const SAMPLE_RATE: usize = 16_000;
const STEP_SECS: f32 = 1.5;
const WINDOW_SECS: f32 = 8.0;
const STEP_SAMPLES: usize = (SAMPLE_RATE as f32 * STEP_SECS) as usize;
const WINDOW_SAMPLES: usize = (SAMPLE_RATE as f32 * WINDOW_SECS) as usize;
const SLOW_FULL_WARN_THRESHOLD: Duration = Duration::from_secs(3);

pub struct WhisperEngine {
    ctx: WhisperContext,
    buffer: Vec<f32>,
    pending: usize,
    prev_text: String,
}

impl WhisperEngine {
    pub fn new(model_path: &Path) -> Result<Self> {
        let ctx = WhisperContext::new_with_params(
            model_path
                .to_str()
                .ok_or_else(|| anyhow!("invalid model path"))?,
            WhisperContextParameters::default(),
        )
        .map_err(|e| anyhow!("WhisperContext init failed: {e}"))?;

        Ok(Self {
            ctx,
            buffer: Vec::with_capacity(WINDOW_SAMPLES * 2),
            pending: 0,
            prev_text: String::new(),
        })
    }
}

impl AsrEngine for WhisperEngine {
    fn feed(&mut self, pcm: &[f32], emit: &mut dyn FnMut(SubtitleEvent)) {
        self.buffer.extend_from_slice(pcm);
        self.pending += pcm.len();

        if self.pending < STEP_SAMPLES {
            return;
        }
        self.pending = 0;

        // Take the last WINDOW_SAMPLES (or all if shorter).
        let start = self.buffer.len().saturating_sub(WINDOW_SAMPLES);
        let window = &self.buffer[start..];

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("en"));
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_n_threads(4);
        params.set_no_context(true);
        params.set_single_segment(false);

        let mut state = match self.ctx.create_state() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("create_state failed: {e}");
                return;
            }
        };

        let started_at = Instant::now();
        if let Err(e) = state.full(params, window) {
            tracing::warn!("whisper_full failed: {e}");
            return;
        }
        warn_if_slow_full(started_at.elapsed());

        let n = state.full_n_segments();
        let mut full_text = String::new();
        for i in 0..n {
            if let Some(seg) = state.get_segment(i) {
                let trimmed = seg.to_str().unwrap_or("").trim();
                if !trimmed.is_empty() {
                    if !full_text.is_empty() {
                        full_text.push(' ');
                    }
                    full_text.push_str(trimmed);
                }
            }
        }

        if full_text.is_empty() || full_text == self.prev_text {
            return;
        }

        // Find the new suffix that wasn't in the previous transcription.
        let new_text = diff_suffix(&self.prev_text, &full_text);
        self.prev_text = full_text;

        if !new_text.is_empty() {
            emit(SubtitleEvent {
                id: Uuid::new_v4().to_string(),
                ts_ms: now_ms(),
                source: new_text,
                translated: None,
                is_final: true,
            });
        }

        // Trim buffer to avoid unbounded growth.
        if self.buffer.len() > WINDOW_SAMPLES * 3 {
            let drain = self.buffer.len() - WINDOW_SAMPLES * 2;
            self.buffer.drain(..drain);
        }
    }

    fn flush(&mut self, emit: &mut dyn FnMut(SubtitleEvent)) {
        if self.buffer.is_empty() {
            return;
        }
        self.pending = STEP_SAMPLES;
        let remaining: Vec<f32> = self.buffer.clone();
        self.feed(&remaining, emit);
    }
}

fn warn_if_slow_full(elapsed: Duration) {
    if is_slow_full(elapsed) {
        tracing::warn!(
            elapsed_ms = elapsed.as_millis() as u64,
            threshold_ms = SLOW_FULL_WARN_THRESHOLD.as_millis() as u64,
            "whisper_full took more than 3 seconds; the model may be too large for real-time subtitles"
        );
    }
}

fn is_slow_full(elapsed: Duration) -> bool {
    elapsed > SLOW_FULL_WARN_THRESHOLD
}

/// Extract the new text that appears at the end of `current` but not in `prev`.
fn diff_suffix(prev: &str, current: &str) -> String {
    if prev.is_empty() {
        return current.to_string();
    }
    // Find the longest common prefix, then return the rest.
    let common = prev
        .chars()
        .zip(current.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = &current[current
        .char_indices()
        .nth(common)
        .map(|(i, _)| i)
        .unwrap_or(current.len())..];
    suffix.trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{diff_suffix, is_slow_full};

    #[test]
    fn slow_full_warning_uses_strictly_greater_than_three_seconds() {
        assert!(!is_slow_full(Duration::from_secs(3)));
        assert!(is_slow_full(Duration::from_millis(3001)));
    }

    #[test]
    fn diff_suffix_trims_shared_prefix_and_whitespace() {
        assert_eq!(diff_suffix("hello", "hello world"), "world");
        assert_eq!(diff_suffix("hello", "hello   "), "");
    }
}
