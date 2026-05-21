//! ASR (speech recognition) stage.
//!
//! All engines implement [`AsrEngine`]. The stub engine emits heartbeats
//! whenever it sees non-trivial audio — useful for end-to-end pipeline
//! validation when no Whisper model is available. The whisper engine wraps
//! `whisper-cpp-plus` and produces real transcriptions.
//!
//! Engine selection is owned by [`build_engine`], which inspects the user
//! settings / environment and decides which backend to instantiate.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use crate::events::SubtitleEvent;

mod model;
mod stub;
mod whisper;

pub use model::{resolve_model_path, ModelResolution};
pub use stub::StubEngine;
pub use whisper::WhisperEngine;

/// Backend-agnostic ASR engine. Implementations consume mono 16 kHz f32
/// audio and emit subtitle events via the supplied callback.
pub trait AsrEngine: Send + 'static {
    fn feed(&mut self, pcm: &[f32], emit: &mut dyn FnMut(SubtitleEvent));
    /// Called when the pipeline shuts down — gives the engine a chance to
    /// flush any in-flight audio.
    fn flush(&mut self, _emit: &mut dyn FnMut(SubtitleEvent)) {}
}

/// Try to build the best available engine, falling back to the stub if no
/// model can be located. Returns the engine plus a human-readable label
/// describing what was selected.
pub fn build_engine() -> (Box<dyn AsrEngine>, String) {
    match resolve_model_path() {
        ModelResolution::Found { path, label } => match WhisperEngine::new(&path) {
            Ok(engine) => {
                tracing::info!("ASR backend: whisper [{label}] @ {}", path.display());
                (Box::new(engine), format!("whisper · {label}"))
            }
            Err(e) => {
                tracing::warn!("failed to init whisper engine ({e}); using stub");
                (
                    Box::new(StubEngine::new()),
                    format!("stub (whisper init failed: {e})"),
                )
            }
        },
        ModelResolution::NotFound { searched } => {
            tracing::warn!(
                "no whisper model found; using stub. searched: {:?}",
                searched
            );
            (
                Box::new(StubEngine::new()),
                "stub (no model installed)".into(),
            )
        }
    }
}

/// Spawn the ASR worker thread.
pub fn spawn(
    mut engine: Box<dyn AsrEngine>,
    pcm_rx: Receiver<Vec<f32>>,
    evt_tx: Sender<SubtitleEvent>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("subecho-asr".into())
        .spawn(move || {
            let mut emit = |e: SubtitleEvent| {
                let _ = send_subtitle_event(&evt_tx, e);
            };
            while !stop.load(Ordering::Relaxed) {
                match pcm_rx.recv_timeout(std::time::Duration::from_millis(200)) {
                    Ok(chunk) => engine.feed(&chunk, &mut emit),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                }
            }
            engine.flush(&mut emit);
        })
        .expect("spawn asr worker")
}

fn send_subtitle_event(
    evt_tx: &Sender<SubtitleEvent>,
    event: SubtitleEvent,
) -> Result<(), crossbeam_channel::SendError<SubtitleEvent>> {
    evt_tx.send(event)
}

pub(crate) fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::thread;

    use crossbeam_channel::bounded;

    use super::send_subtitle_event;
    use crate::events::SubtitleEvent;

    fn event(id: &str) -> SubtitleEvent {
        SubtitleEvent {
            id: id.to_string(),
            ts_ms: 1,
            source: "hello".into(),
            translated: None,
            is_final: true,
        }
    }

    #[test]
    fn send_subtitle_event_waits_for_capacity_instead_of_dropping() {
        let (tx, rx) = bounded(1);
        tx.send(event("first")).unwrap();

        let tx2 = tx.clone();
        let join = thread::spawn(move || send_subtitle_event(&tx2, event("second")).unwrap());

        assert_eq!(rx.recv().unwrap().id, "first");
        assert_eq!(rx.recv().unwrap().id, "second");
        join.join().unwrap();
    }
}
