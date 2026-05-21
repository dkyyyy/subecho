//! Pipeline orchestration: wires [capture] → [asr] → [Tauri events].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};
use tracing::{error, info, warn};

use crate::asr;
use crate::audio::AudioCapture;
use crate::events::SubtitleEvent;
use crate::session::history;
use crate::settings::AppSettings;
use crate::translate::context::TranslationContext;
use crate::translate::local::LocalTranslator;
use crate::translate::{self, Translator, TranslatorConfig};

pub struct PipelineHandle {
    stop_flag: Arc<AtomicBool>,
    capture: Option<AudioCapture>,
    asr_join: Option<std::thread::JoinHandle<()>>,
    emit_join: Option<std::thread::JoinHandle<()>>,
    translate_join: Option<std::thread::JoinHandle<()>>,
    pub backend: String,
    pub session_id: String,
}

impl PipelineHandle {
    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(c) = self.capture.take() {
            c.stop();
        }
        if let Some(j) = self.asr_join.take() {
            let _ = j.join();
        }
        if let Some(j) = self.emit_join.take() {
            let _ = j.join();
        }
        if let Some(j) = self.translate_join.take() {
            let _ = j.join();
        }
        info!("pipeline stopped");
    }
}

pub fn start(
    app: AppHandle,
    device_id: Option<String>,
    settings: Arc<Mutex<AppSettings>>,
) -> Result<PipelineHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let session_id = uuid::Uuid::new_v4().to_string();

    let (pcm_tx, pcm_rx) = bounded::<Vec<f32>>(128);
    let (evt_tx, evt_rx) = bounded::<SubtitleEvent>(256);
    let (translate_tx, translate_rx) = unbounded::<SubtitleEvent>();

    let capture = AudioCapture::start(device_id, pcm_tx)?;
    let started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    history::create_session(&session_id, started_at)?;

    let (engine, backend_label) = asr::build_engine();
    info!("ASR backend selected: {backend_label}");
    let asr_join = asr::spawn(engine, pcm_rx, evt_tx, stop.clone());

    let translate_join =
        spawn_translation_worker(app.clone(), translate_rx, settings, session_id.clone());

    let app2 = app.clone();
    let emit_session_id = session_id.clone();
    let emit_join = std::thread::Builder::new()
        .name("subecho-emit".into())
        .spawn(move || {
            while let Ok(e) = evt_rx.recv() {
                if let Err(err) = history::save_entry(&emit_session_id, &e) {
                    error!(subtitle_id = %e.id, "persist subtitle failed: {err}");
                }
                if let Err(err) = app2.emit("subtitle:update", &e) {
                    error!("emit subtitle failed: {err}");
                }
                if let Err(err) = maybe_queue_translation(&translate_tx, &e) {
                    warn!(
                        subtitle_id = %err.id,
                        "translation queue disconnected before subtitle could be queued"
                    );
                    break;
                }
            }
        })
        .expect("spawn emit worker");

    Ok(PipelineHandle {
        stop_flag: stop,
        capture: Some(capture),
        asr_join: Some(asr_join),
        emit_join: Some(emit_join),
        translate_join: Some(translate_join),
        backend: backend_label,
        session_id,
    })
}

fn maybe_queue_translation(
    tx: &Sender<SubtitleEvent>,
    event: &SubtitleEvent,
) -> std::result::Result<(), SubtitleEvent> {
    if !event.is_final {
        return Ok(());
    }

    tx.send(event.clone()).map_err(|err| err.0)
}

fn spawn_translation_worker(
    app: AppHandle,
    translate_rx: Receiver<SubtitleEvent>,
    settings: Arc<Mutex<AppSettings>>,
    session_id: String,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("subecho-translate".into())
        .spawn(move || {
            let local = LocalTranslator;
            let mut context = TranslationContext::default();
            let mut current_config = TranslatorConfig::LocalStub;
            let mut translator = init_translator(&current_config);

            while let Ok(event) = translate_rx.recv() {
                let next_config = TranslatorConfig::from_key(settings.lock().deepl_api_key.clone());

                if next_config != current_config {
                    current_config = next_config;
                    translator = init_translator(&current_config);
                }

                let used_deepl = matches!(current_config, TranslatorConfig::DeepLFree { .. });
                let translated = match translator.translate(&event.source, &context) {
                    Ok(text) => {
                        if used_deepl {
                            context.push_success(&event.source, &text);
                        }
                        text
                    }
                    Err(err) => {
                        warn!(
                            subtitle_id = %event.id,
                            "translation failed; falling back to local stub: {err}"
                        );
                        match local.translate(&event.source, &context) {
                            Ok(text) => text,
                            Err(fallback_err) => {
                                error!(
                                    subtitle_id = %event.id,
                                    "local translation fallback failed: {fallback_err}"
                                );
                                continue;
                            }
                        }
                    }
                };

                let mut translated_event = event.clone();
                translated_event.translated = Some(translated);
                if let Err(err) = history::save_entry(&session_id, &translated_event) {
                    error!(
                        subtitle_id = %translated_event.id,
                        "persist translated subtitle failed: {err}"
                    );
                }

                if let Err(err) = app.emit("subtitle:translated", &translated_event) {
                    error!("emit translated subtitle failed: {err}");
                }
            }
        })
        .expect("spawn translation worker")
}

fn init_translator(config: &TranslatorConfig) -> Box<dyn Translator> {
    match translate::build_translator(config) {
        Ok(translator) => translator,
        Err(err) => {
            warn!("failed to initialize translator config {config:?}; using local stub: {err}");
            Box::new(LocalTranslator)
        }
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, unbounded};

    use super::maybe_queue_translation;
    use crate::events::SubtitleEvent;

    #[test]
    fn only_final_events_are_queued_for_translation() {
        let (tx, rx) = unbounded();
        let final_evt = SubtitleEvent {
            id: "1".into(),
            ts_ms: 1,
            source: "hello".into(),
            translated: None,
            is_final: true,
        };
        let partial_evt = SubtitleEvent {
            is_final: false,
            ..final_evt.clone()
        };

        maybe_queue_translation(&tx, &final_evt).unwrap();
        maybe_queue_translation(&tx, &partial_evt).unwrap();

        assert_eq!(rx.recv().unwrap().id, "1");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn queueing_translation_does_not_block_when_receiver_is_idle() {
        let (tx, rx) = unbounded();
        let first = SubtitleEvent {
            id: "1".into(),
            ts_ms: 1,
            source: "hello".into(),
            translated: None,
            is_final: true,
        };
        let second = SubtitleEvent {
            id: "2".into(),
            ts_ms: 2,
            source: "world".into(),
            translated: None,
            is_final: true,
        };

        maybe_queue_translation(&tx, &first).unwrap();
        maybe_queue_translation(&tx, &second).unwrap();

        assert_eq!(rx.recv().unwrap().id, "1");
        assert_eq!(rx.recv().unwrap().id, "2");
    }

    #[test]
    fn receiver_drains_remaining_items_after_sender_disconnect() {
        let (tx, rx) = bounded(2);
        tx.send("first").unwrap();
        tx.send("second").unwrap();
        drop(tx);

        assert_eq!(rx.recv().unwrap(), "first");
        assert_eq!(rx.recv().unwrap(), "second");
        assert!(rx.recv().is_err());
    }
}
