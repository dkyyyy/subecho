use std::sync::Arc;

use parking_lot::Mutex;
use tauri::{Emitter, Manager};
use vocab::VocabEntry;

mod asr;
mod audio;
mod dict;
mod events;
mod pipeline;
mod session;
mod settings;
mod translate;
mod vocab;

use pipeline::PipelineHandle;

pub struct AppState {
    pub pipeline: Arc<Mutex<Option<PipelineHandle>>>,
    pub current_session_id: Arc<Mutex<Option<String>>>,
    pub last_backend: Arc<Mutex<Option<String>>>,
    pub settings: Arc<Mutex<settings::AppSettings>>,
}

#[tauri::command]
fn list_audio_devices() -> Result<Vec<audio::DeviceInfo>, String> {
    audio::list_output_devices().map_err(|e| e.to_string())
}

#[tauri::command]
fn probe_model() -> events::ModelProbe {
    match asr::resolve_model_path() {
        asr::ModelResolution::Found { path, label } => events::ModelProbe {
            installed: true,
            label: Some(label),
            path: Some(path.display().to_string()),
            searched: vec![],
        },
        asr::ModelResolution::NotFound { searched } => events::ModelProbe {
            installed: false,
            label: None,
            path: None,
            searched: searched
                .into_iter()
                .map(|p| p.display().to_string())
                .collect(),
        },
    }
}

#[tauri::command]
async fn start_capture(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    device_id: Option<String>,
) -> Result<events::StatusEvent, String> {
    {
        let guard = state.pipeline.lock();
        if guard.is_some() {
            return Err("pipeline already running".into());
        }
    }

    let _ = app.emit(
        "pipeline:status",
        events::StatusEvent {
            status: "starting".into(),
            message: None,
            backend: None,
        },
    );

    let handle = pipeline::start(app.clone(), device_id, state.settings.clone()).map_err(|e| {
        let _ = app.emit(
            "pipeline:status",
            events::StatusEvent {
                status: "error".into(),
                message: Some(e.to_string()),
                backend: None,
            },
        );
        e.to_string()
    })?;
    let backend = handle.backend.clone();
    let session_id = handle.session_id.clone();

    {
        let mut guard = state.pipeline.lock();
        *guard = Some(handle);
    }
    *state.current_session_id.lock() = Some(session_id);
    *state.last_backend.lock() = Some(backend.clone());

    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.show();
    }

    let evt = events::StatusEvent {
        status: "running".into(),
        message: None,
        backend: Some(backend),
    };
    let _ = app.emit("pipeline:status", &evt);
    Ok(evt)
}

#[tauri::command]
async fn stop_capture(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let handle = { state.pipeline.lock().take() };
    if let Some(h) = handle {
        h.stop();
    }
    *state.current_session_id.lock() = None;
    let _ = app.emit(
        "pipeline:status",
        events::StatusEvent {
            status: "idle".into(),
            message: None,
            backend: None,
        },
    );
    Ok(())
}

#[tauri::command]
fn set_deepl_key(key: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut next = state.settings.lock().clone();
    next.deepl_api_key = settings::normalize_deepl_key(&key);
    settings::save(&next).map_err(|e| e.to_string())?;
    *state.settings.lock() = next;
    Ok(())
}

#[tauri::command]
fn get_settings(state: tauri::State<'_, AppState>) -> settings::AppSettings {
    state.settings.lock().clone()
}

#[tauri::command]
fn set_subtitle_font_size(size: u8, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let normalized = settings::normalize_subtitle_font_size(size)
        .ok_or_else(|| "unsupported subtitle font size".to_string())?;
    let mut next = state.settings.lock().clone();
    next.subtitle_font_size = Some(normalized);
    settings::save(&next).map_err(|e| e.to_string())?;
    *state.settings.lock() = next;
    Ok(())
}

#[tauri::command]
fn set_overlay_opacity(opacity: u8, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let normalized = settings::normalize_overlay_opacity(opacity)
        .ok_or_else(|| "unsupported overlay opacity".to_string())?;
    let mut next = state.settings.lock().clone();
    next.overlay_opacity = Some(normalized);
    settings::save(&next).map_err(|e| e.to_string())?;
    *state.settings.lock() = next;
    Ok(())
}

#[tauri::command]
fn get_pipeline_status(state: tauri::State<'_, AppState>) -> events::StatusEvent {
    let running = state.pipeline.lock().is_some();
    let backend = state.last_backend.lock().clone();
    events::StatusEvent {
        status: if running { "running" } else { "idle" }.into(),
        message: None,
        backend: if running { backend } else { None },
    }
}

#[tauri::command]
fn list_sessions() -> Result<Vec<session::SessionMeta>, String> {
    session::history::list_sessions().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_session(id: String) -> Result<Vec<events::SubtitleEvent>, String> {
    session::history::get_session_entries(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn export_session(id: String, format: String) -> Result<String, String> {
    let entries = session::history::get_session_entries(&id).map_err(|e| e.to_string())?;
    render_export(&format, &entries)
}

#[tauri::command]
fn delete_session(id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let current_session_id = state.current_session_id.lock().clone();
    ensure_session_deletable(current_session_id.as_deref(), &id)?;
    session::history::delete_session(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn lookup_word(word: String) -> Result<Option<dict::WordEntry>, String> {
    dict::lookup_word(&word).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_to_vocab(entry: VocabEntry) -> Result<(), String> {
    vocab::add_to_vocab(&entry).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_vocab() -> Result<Vec<VocabEntry>, String> {
    vocab::list_vocab().map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_from_vocab(word: String) -> Result<(), String> {
    vocab::remove_from_vocab(&word).map_err(|e| e.to_string())
}

#[tauri::command]
fn export_anki_vocab() -> Result<String, String> {
    let entries = vocab::list_vocab().map_err(|e| e.to_string())?;
    Ok(vocab::export_anki(&entries))
}

fn render_export(format: &str, entries: &[events::SubtitleEvent]) -> Result<String, String> {
    match format {
        "srt" => Ok(session::export::export_srt(entries)),
        "txt" => Ok(session::export::export_txt(entries)),
        _ => Err("unsupported export format".into()),
    }
}

fn ensure_session_deletable(active_session_id: Option<&str>, id: &str) -> Result<(), String> {
    if active_session_id == Some(id) {
        return Err("cannot delete the active live session".into());
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,subecho=debug".into()),
        )
        .try_init()
        .ok();

    let app_settings = match settings::load() {
        Ok(settings) => settings,
        Err(err) => {
            tracing::warn!("failed to load settings; using defaults: {err}");
            settings::AppSettings::default()
        }
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_decorum::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            pipeline: Arc::new(Mutex::new(None)),
            current_session_id: Arc::new(Mutex::new(None)),
            last_backend: Arc::new(Mutex::new(None)),
            settings: Arc::new(Mutex::new(app_settings)),
        })
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            probe_model,
            start_capture,
            stop_capture,
            get_settings,
            set_deepl_key,
            set_subtitle_font_size,
            set_overlay_opacity,
            get_pipeline_status,
            list_sessions,
            get_session,
            export_session,
            delete_session,
            lookup_word,
            add_to_vocab,
            list_vocab,
            remove_from_vocab,
            export_anki_vocab,
        ])
        .setup(|app| {
            #[cfg(target_os = "windows")]
            {
                use window_vibrancy::apply_mica;

                if let Some(window) = app.get_webview_window("main") {
                    let _ = apply_mica(&window, Some(true));
                }
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{ensure_session_deletable, render_export};
    use crate::events::SubtitleEvent;
    use crate::settings::{normalize_overlay_opacity, normalize_subtitle_font_size};

    fn entry(id: &str, ts_ms: u64, source: &str, translated: Option<&str>) -> SubtitleEvent {
        SubtitleEvent {
            id: id.to_string(),
            ts_ms,
            source: source.to_string(),
            translated: translated.map(str::to_string),
            is_final: true,
        }
    }

    #[test]
    fn render_export_rejects_unknown_format() {
        let error = render_export("md", &[]).unwrap_err();

        assert_eq!(error, "unsupported export format");
    }

    #[test]
    fn render_export_routes_srt_and_txt() {
        let entries = vec![
            entry("a", 1_000, "hello", Some("ni hao")),
            entry("b", 2_500, "world", None),
        ];

        let srt = render_export("srt", &entries).unwrap();
        let txt = render_export("txt", &entries).unwrap();

        assert_eq!(
            srt,
            "1\n00:00:01,000 --> 00:00:02,499\nhello\nni hao\n\n2\n00:00:02,500 --> 00:00:04,500\nworld"
        );
        assert_eq!(txt, "[00:01] hello\n        ni hao\n[00:02] world");
    }

    #[test]
    fn delete_session_rejects_active_live_session() {
        let error = ensure_session_deletable(Some("live-session"), "live-session").unwrap_err();

        assert_eq!(error, "cannot delete the active live session");
    }

    #[test]
    fn setters_reject_unsupported_overlay_preferences() {
        assert_eq!(normalize_subtitle_font_size(18), None);
        assert_eq!(normalize_overlay_opacity(42), None);
    }
}
