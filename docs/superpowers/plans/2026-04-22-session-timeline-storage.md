# Session Timeline And Storage Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add persisted subtitle sessions, timeline history browsing, search, delete, and SRT/TXT export to the Tauri main window while keeping bookmark state frontend-only.

**Architecture:** Rust remains the source of truth for persisted sessions. `pipeline::start()` creates a live session id, the emit worker writes every `subtitle:update` entry into SQLite, and the translation worker upserts successful translated text before emitting `subtitle:translated`. The React main window uses a dedicated `useSession` hook to combine live event updates with on-demand session queries and file export through Tauri dialog + fs plugins.

**Tech Stack:** Rust, Tauri 2, `rusqlite`, `tauri-plugin-dialog`, `tauri-plugin-fs`, React 19, TypeScript, Vite

---

## File Map

**Create:**

- `src-tauri/src/session/mod.rs` - session-facing types and re-exports
- `src-tauri/src/session/export.rs` - `export_srt`, `export_txt`, time formatting helpers, export tests
- `src-tauri/src/session/history.rs` - SQLite path/schema helpers, CRUD functions, DB tests
- `src/hooks/useSession.ts` - live session state, history loading, export/delete actions
- `src/windows/main/Timeline.tsx` - searchable timeline UI, export menu, local bookmark placeholder

**Modify:**

- `src-tauri/Cargo.toml` - add `rusqlite`, `tauri-plugin-dialog`, `tauri-plugin-fs`
- `src-tauri/src/lib.rs` - register session module, commands, dialog/fs plugins
- `src-tauri/src/pipeline.rs` - create live session, persist updates, persist translated text before emit
- `src-tauri/capabilities/default.json` - add `dialog:default` and `fs:default`
- `package.json` - add `@tauri-apps/plugin-dialog` and `@tauri-apps/plugin-fs`
- `package-lock.json` - lockfile update for new JS plugins
- `src/lib/tauri.ts` - expose session commands and types
- `src/windows/main/MainApp.tsx` - replace placeholder with `Timeline`

**Environment Note:**

- This workspace is not a git repository, so commit steps are replaced with verification checkpoints.
- Rust commands in this project should continue using `LIBCLANG_PATH` because the existing `whisper-rs` setup depends on it.

### Planned Boundaries

- No `is_bookmarked` column
- No `bookmark_entry` command
- No extra command for “current session id”; the frontend will refresh `list_sessions()` when capture starts and cache the newest session id as the live export target
- Export writes to the user-selected path via Tauri `save()` plus `writeTextFile()`, which requires both dialog and fs plugins

### Official Tauri Requirements Verified

- The dialog plugin provides `save()` and requires the dialog plugin plus `dialog:default` permission.
- The save dialog only returns a path; writing the exported text requires the fs plugin and frontend `writeTextFile()`.
- The fs plugin requires explicit setup and capability permissions.

### Task 1: Session Models And Export Formatters

**Files:**

- Create: `src-tauri/src/session/mod.rs`
- Create: `src-tauri/src/session/export.rs`
- Modify: `src-tauri/src/lib.rs`
- Test: `src-tauri/src/session/export.rs`

- [ ] **Step 1: Write the failing export tests**

```rust
// src-tauri/src/session/export.rs
#[cfg(test)]
mod tests {
    use super::{export_srt, export_txt};
    use crate::events::SubtitleEvent;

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
    fn export_srt_renders_bilingual_blocks_with_next_entry_end_time() {
        let entries = vec![
            entry("a", 1_000, "hello", Some("你好")),
            entry("b", 2_500, "world", None),
        ];

        let srt = export_srt(&entries);

        assert!(srt.contains("1\n00:00:01,000 --> 00:00:02,499\nhello\n你好"));
        assert!(srt.contains("2\n00:00:02,500 --> 00:00:04,500\nworld"));
    }

    #[test]
    fn export_txt_renders_mm_ss_with_optional_translation_line() {
        let entries = vec![
            entry("a", 65_000, "hello", Some("你好")),
            entry("b", 127_000, "bye", None),
        ];

        let txt = export_txt(&entries);

        assert!(txt.contains("[01:05] hello\n        你好"));
        assert!(txt.contains("[02:07] bye"));
        assert!(!txt.contains("bye\n        "));
    }
}
```

- [ ] **Step 2: Run the targeted Rust tests to verify they fail**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::export::tests::export_srt_renders_bilingual_blocks_with_next_entry_end_time --lib"`

Expected: FAIL with missing `session` module, missing `export_srt`, or missing `export_txt`

- [ ] **Step 3: Implement the session type module and export helpers**

```rust
// src-tauri/src/session/mod.rs
use serde::Serialize;

use crate::events::SubtitleEvent;

pub mod export;
pub mod history;

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub started_at: u64,
    pub entries: Vec<SubtitleEvent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionMeta {
    pub id: String,
    pub started_at: u64,
    pub entry_count: usize,
}
```

```rust
// src-tauri/src/session/export.rs
use crate::events::SubtitleEvent;

pub fn export_srt(entries: &[SubtitleEvent]) -> String {
    let mut out = String::new();
    let sorted = sorted_entries(entries);

    for (index, entry) in sorted.iter().enumerate() {
        let start = entry.ts_ms;
        let end = sorted
            .get(index + 1)
            .map(|next| next.ts_ms.saturating_sub(1))
            .unwrap_or(start + 2_000);

        out.push_str(&(index + 1).to_string());
        out.push('\n');
        out.push_str(&format!("{} --> {}\n", fmt_srt_ts(start), fmt_srt_ts(end)));
        out.push_str(&entry.source);
        out.push('\n');
        if let Some(translated) = entry.translated.as_deref() {
            if !translated.trim().is_empty() {
                out.push_str(translated);
                out.push('\n');
            }
        }
        out.push('\n');
    }

    out.trim_end().to_string()
}

pub fn export_txt(entries: &[SubtitleEvent]) -> String {
    let mut out = String::new();

    for entry in sorted_entries(entries) {
        out.push_str(&format!("[{}] {}\n", fmt_mm_ss(entry.ts_ms), entry.source));
        if let Some(translated) = entry.translated.as_deref() {
            if !translated.trim().is_empty() {
                out.push_str("        ");
                out.push_str(translated);
                out.push('\n');
            }
        }
        out.push('\n');
    }

    out.trim_end().to_string()
}

fn sorted_entries(entries: &[SubtitleEvent]) -> Vec<&SubtitleEvent> {
    let mut sorted = entries
        .iter()
        .filter(|entry| !entry.source.trim().is_empty())
        .collect::<Vec<_>>();
    sorted.sort_by_key(|entry| entry.ts_ms);
    sorted
}

fn fmt_srt_ts(ts_ms: u64) -> String {
    let hours = ts_ms / 3_600_000;
    let minutes = (ts_ms / 60_000) % 60;
    let seconds = (ts_ms / 1_000) % 60;
    let millis = ts_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

fn fmt_mm_ss(ts_ms: u64) -> String {
    let total_seconds = ts_ms / 1_000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes:02}:{seconds:02}")
}
```

```rust
// src-tauri/src/lib.rs
mod session;
```

- [ ] **Step 4: Re-run the targeted Rust tests**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::export::tests::export_srt_renders_bilingual_blocks_with_next_entry_end_time session::export::tests::export_txt_renders_mm_ss_with_optional_translation_line --lib"`

Expected: PASS for both export tests

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: crate checks cleanly with the new `session` module stubbed into the library

### Task 2: SQLite History Store

**Files:**

- Modify: `src-tauri/Cargo.toml`
- Create: `src-tauri/src/session/history.rs`
- Test: `src-tauri/src/session/history.rs`

- [ ] **Step 1: Write the failing history tests for upsert, ordering, and entry counts**

```rust
// src-tauri/src/session/history.rs
#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::{
        create_session_at,
        delete_session_at,
        get_session_entries_at,
        list_sessions_at,
        save_entry_at,
    };
    use crate::events::SubtitleEvent;

    fn temp_db_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}.db", Uuid::new_v4()))
    }

    fn entry(id: &str, ts_ms: u64, source: &str, translated: Option<&str>, is_final: bool) -> SubtitleEvent {
        SubtitleEvent {
            id: id.to_string(),
            ts_ms,
            source: source.to_string(),
            translated: translated.map(str::to_string),
            is_final,
        }
    }

    #[test]
    fn save_entry_upserts_same_id_and_keeps_latest_text() {
        let db = temp_db_path("history-upsert");
        create_session_at(&db, "session-1", 100).unwrap();

        save_entry_at(&db, "session-1", &entry("line-1", 1_000, "hel", None, false)).unwrap();
        save_entry_at(&db, "session-1", &entry("line-1", 1_050, "hello", Some("你好"), true)).unwrap();

        let entries = get_session_entries_at(&db, "session-1").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, "hello");
        assert_eq!(entries[0].translated.as_deref(), Some("你好"));

        let _ = std::fs::remove_file(db);
    }

    #[test]
    fn list_sessions_returns_newest_first_with_entry_counts() {
        let db = temp_db_path("history-list");
        create_session_at(&db, "older", 100).unwrap();
        create_session_at(&db, "newer", 200).unwrap();
        save_entry_at(&db, "older", &entry("a", 1_000, "hello", None, true)).unwrap();
        save_entry_at(&db, "newer", &entry("b", 2_000, "world", None, true)).unwrap();
        save_entry_at(&db, "newer", &entry("c", 3_000, "again", None, true)).unwrap();

        let sessions = list_sessions_at(&db).unwrap();
        assert_eq!(sessions[0].id, "newer");
        assert_eq!(sessions[0].entry_count, 2);
        assert_eq!(sessions[1].id, "older");
        assert_eq!(sessions[1].entry_count, 1);

        let _ = std::fs::remove_file(db);
    }

    #[test]
    fn delete_session_removes_session_and_entries() {
        let db = temp_db_path("history-delete");
        create_session_at(&db, "session-1", 100).unwrap();
        save_entry_at(&db, "session-1", &entry("a", 1_000, "hello", None, true)).unwrap();

        delete_session_at(&db, "session-1").unwrap();

        let sessions = list_sessions_at(&db).unwrap();
        let entries = get_session_entries_at(&db, "session-1").unwrap();
        assert!(sessions.is_empty());
        assert!(entries.is_empty());

        let _ = std::fs::remove_file(db);
    }
}
```

- [ ] **Step 2: Run the targeted Rust tests to verify they fail**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::history::tests::save_entry_upserts_same_id_and_keeps_latest_text --lib"`

Expected: FAIL with missing `rusqlite`, missing `create_session_at`, or missing `save_entry_at`

- [ ] **Step 3: Add the SQLite dependency and implement the history store**

```toml
# src-tauri/Cargo.toml
[dependencies]
rusqlite = { version = "0.32", features = ["bundled"] }
```

```rust
// src-tauri/src/session/history.rs
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

use crate::events::SubtitleEvent;
use crate::session::SessionMeta;

pub fn create_session(session_id: &str, started_at: u64) -> Result<()> {
    create_session_at(&history_db_path()?, session_id, started_at)
}

pub fn save_entry(session_id: &str, entry: &SubtitleEvent) -> Result<()> {
    save_entry_at(&history_db_path()?, session_id, entry)
}

pub fn list_sessions() -> Result<Vec<SessionMeta>> {
    list_sessions_at(&history_db_path()?)
}

pub fn get_session_entries(session_id: &str) -> Result<Vec<SubtitleEvent>> {
    get_session_entries_at(&history_db_path()?, session_id)
}

pub fn delete_session(session_id: &str) -> Result<()> {
    delete_session_at(&history_db_path()?, session_id)
}

pub(crate) fn create_session_at(db_path: &Path, session_id: &str, started_at: u64) -> Result<()> {
    let conn = open_db_at(db_path)?;
    conn.execute(
        "INSERT OR IGNORE INTO sessions(id, started_at) VALUES (?1, ?2)",
        params![session_id, started_at],
    )?;
    Ok(())
}

pub(crate) fn save_entry_at(db_path: &Path, session_id: &str, entry: &SubtitleEvent) -> Result<()> {
    let conn = open_db_at(db_path)?;
    conn.execute(
        r#"
        INSERT INTO entries(id, session_id, ts_ms, source, translated)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(id) DO UPDATE SET
            session_id = excluded.session_id,
            ts_ms = excluded.ts_ms,
            source = excluded.source,
            translated = COALESCE(excluded.translated, entries.translated)
        "#,
        params![entry.id, session_id, entry.ts_ms, entry.source, entry.translated],
    )?;
    Ok(())
}

pub(crate) fn list_sessions_at(db_path: &Path) -> Result<Vec<SessionMeta>> {
    let conn = open_db_at(db_path)?;
    let mut stmt = conn.prepare(
        r#"
        SELECT s.id, s.started_at, COUNT(e.id) AS entry_count
        FROM sessions s
        LEFT JOIN entries e ON e.session_id = s.id
        GROUP BY s.id, s.started_at
        ORDER BY s.started_at DESC
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(SessionMeta {
            id: row.get(0)?,
            started_at: row.get(1)?,
            entry_count: row.get::<_, u64>(2)? as usize,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub(crate) fn get_session_entries_at(db_path: &Path, session_id: &str) -> Result<Vec<SubtitleEvent>> {
    let conn = open_db_at(db_path)?;
    let mut stmt = conn.prepare(
        r#"
        SELECT id, ts_ms, source, translated
        FROM entries
        WHERE session_id = ?1
        ORDER BY ts_ms ASC
        "#,
    )?;
    let rows = stmt.query_map([session_id], |row| {
        Ok(SubtitleEvent {
            id: row.get(0)?,
            ts_ms: row.get(1)?,
            source: row.get(2)?,
            translated: row.get(3)?,
            is_final: true,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub(crate) fn delete_session_at(db_path: &Path, session_id: &str) -> Result<()> {
    let conn = open_db_at(db_path)?;
    conn.execute("DELETE FROM sessions WHERE id = ?1", [session_id])?;
    Ok(())
}

fn history_db_path() -> Result<PathBuf> {
    let base = appdata_dir().context("unable to resolve app data directory for history db")?;
    Ok(base.join("SubEcho").join("history.db"))
}

fn appdata_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }

    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
    }
}

fn open_db_at(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create history db directory {}", parent.display()))?;
    }

    let conn = Connection::open(db_path)
        .with_context(|| format!("failed to open history db {}", db_path.display()))?;
    conn.execute_batch(
        r#"
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS sessions (
          id TEXT PRIMARY KEY,
          started_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS entries (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL,
          ts_ms INTEGER NOT NULL,
          source TEXT NOT NULL,
          translated TEXT,
          FOREIGN KEY(session_id) REFERENCES sessions(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_entries_session_ts
          ON entries(session_id, ts_ms);
        "#,
    )?;
    Ok(conn)
}
```

- [ ] **Step 4: Re-run the targeted Rust tests**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::history::tests::save_entry_upserts_same_id_and_keeps_latest_text session::history::tests::list_sessions_returns_newest_first_with_entry_counts session::history::tests::delete_session_removes_session_and_entries --lib"`

Expected: PASS for all three history tests

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: `rusqlite` compiles, the history module is linked, and the app still checks

### Task 3: Tauri Commands, Pipeline Persistence, And Plugin Setup

**Files:**

- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/pipeline.rs`
- Modify: `src-tauri/capabilities/default.json`
- Test: `src-tauri/src/lib.rs`

- [ ] **Step 1: Write the failing test for export format dispatch**

```rust
// src-tauri/src/lib.rs
#[cfg(test)]
mod tests {
    use super::render_export;
    use crate::events::SubtitleEvent;

    #[test]
    fn render_export_rejects_unknown_format() {
        let err = render_export("md", &[]).unwrap_err();
        assert!(err.contains("unsupported export format"));
    }

    #[test]
    fn render_export_routes_srt_and_txt() {
        let entries = vec![SubtitleEvent {
            id: "a".into(),
            ts_ms: 1_000,
            source: "hello".into(),
            translated: Some("你好".into()),
            is_final: true,
        }];

        assert!(render_export("srt", &entries).unwrap().contains("00:00:01,000"));
        assert!(render_export("txt", &entries).unwrap().contains("[00:01] hello"));
    }
}
```

- [ ] **Step 2: Run the targeted Rust tests to verify they fail**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test tests::render_export_rejects_unknown_format --lib"`

Expected: FAIL with missing `render_export`, missing `list_sessions`, or missing plugin dependencies

- [ ] **Step 3: Implement session commands, dialog/fs plugin setup, and pipeline persistence**

```toml
# src-tauri/Cargo.toml
[dependencies]
tauri-plugin-dialog = "2"
tauri-plugin-fs = "2"
```

```json
// src-tauri/capabilities/default.json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Default permissions for main and overlay windows",
  "windows": ["main", "overlay"],
  "permissions": [
    "core:default",
    "core:event:allow-emit",
    "core:event:allow-listen",
    "core:window:allow-show",
    "core:window:allow-hide",
    "core:window:allow-set-focus",
    "core:window:allow-set-ignore-cursor-events",
    "core:window:allow-start-dragging",
    "opener:default",
    "dialog:default",
    "fs:default"
  ]
}
```

```rust
// src-tauri/src/lib.rs
use std::sync::Arc;

use parking_lot::Mutex;
use tauri::{Emitter, Manager};

mod asr;
mod audio;
mod events;
mod pipeline;
mod session;
mod settings;
mod translate;

use pipeline::PipelineHandle;

pub struct AppState {
    pub pipeline: Arc<Mutex<Option<PipelineHandle>>>,
    pub last_backend: Arc<Mutex<Option<String>>>,
    pub settings: Arc<Mutex<settings::AppSettings>>,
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
fn delete_session(id: String) -> Result<(), String> {
    session::history::delete_session(&id).map_err(|e| e.to_string())
}

fn render_export(format: &str, entries: &[events::SubtitleEvent]) -> Result<String, String> {
    match format {
        "srt" => Ok(session::export::export_srt(entries)),
        "txt" => Ok(session::export::export_txt(entries)),
        other => Err(format!("unsupported export format: {other}")),
    }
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
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .manage(AppState {
            pipeline: Arc::new(Mutex::new(None)),
            last_backend: Arc::new(Mutex::new(None)),
            settings: Arc::new(Mutex::new(app_settings)),
        })
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            probe_model,
            start_capture,
            stop_capture,
            set_deepl_key,
            get_pipeline_status,
            list_sessions,
            get_session,
            export_session,
            delete_session,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

```rust
// src-tauri/src/pipeline.rs
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use crossbeam_channel::{bounded, Receiver, Sender};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::asr;
use crate::audio::AudioCapture;
use crate::events::SubtitleEvent;
use crate::session::history;
use crate::settings::AppSettings;
use crate::translate::context::TranslationContext;
use crate::translate::local::LocalTranslator;
use crate::translate::{self, Translator, TranslatorConfig};

pub fn start(
    app: AppHandle,
    device_id: Option<String>,
    settings: Arc<Mutex<AppSettings>>,
) -> Result<PipelineHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let session_id = Uuid::new_v4().to_string();
    let started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    history::create_session(&session_id, started_at)?;

    let (pcm_tx, pcm_rx) = bounded::<Vec<f32>>(128);
    let (evt_tx, evt_rx) = bounded::<SubtitleEvent>(256);
    let (translate_tx, translate_rx) = bounded::<SubtitleEvent>(32);

    let capture = AudioCapture::start(device_id, pcm_tx)?;
    let (engine, backend_label) = asr::build_engine();
    let asr_join = asr::spawn(engine, pcm_rx, evt_tx, stop.clone());
    let translate_join = spawn_translation_worker(
        app.clone(),
        translate_rx,
        settings,
        stop.clone(),
        session_id.clone(),
    );

    let app2 = app.clone();
    let stop2 = stop.clone();
    let emit_session_id = session_id.clone();
    let emit_join = std::thread::Builder::new()
        .name("subecho-emit".into())
        .spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match evt_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(e) => {
                        if let Err(err) = history::save_entry(&emit_session_id, &e) {
                            error!("persist subtitle failed: {err}");
                        }
                        if let Err(err) = app2.emit("subtitle:update", &e) {
                            error!("emit subtitle failed: {err}");
                        }
                        maybe_queue_translation(&translate_tx, &e);
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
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
    })
}

fn spawn_translation_worker(
    app: AppHandle,
    translate_rx: Receiver<SubtitleEvent>,
    settings: Arc<Mutex<AppSettings>>,
    stop: Arc<AtomicBool>,
    session_id: String,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("subecho-translate".into())
        .spawn(move || {
            let local = LocalTranslator;
            let mut context = TranslationContext::default();
            let mut current_config = TranslatorConfig::LocalStub;
            let mut translator = init_translator(&current_config);

            while !stop.load(Ordering::Relaxed) {
                match translate_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(event) => {
                        let next_config =
                            TranslatorConfig::from_key(settings.lock().deepl_api_key.clone());

                        if next_config != current_config {
                            current_config = next_config;
                            translator = init_translator(&current_config);
                        }

                        let used_deepl =
                            matches!(current_config, TranslatorConfig::DeepLFree { .. });

                        let (translated, should_persist) = match translator.translate(&event.source, &context) {
                            Ok(text) => {
                                if used_deepl {
                                    context.push_success(&event.source, &text);
                                }
                                (text, true)
                            }
                            Err(err) => {
                                warn!(
                                    subtitle_id = %event.id,
                                    "translation failed; emitting local fallback: {err}"
                                );
                                match local.translate(&event.source, &context) {
                                    Ok(text) => (text, !used_deepl),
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

                        if should_persist {
                            if let Err(err) = history::save_entry(&session_id, &translated_event) {
                                error!("persist translated subtitle failed: {err}");
                            }
                        }

                        if let Err(err) = app.emit("subtitle:translated", &translated_event) {
                            error!("emit translated subtitle failed: {err}");
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("spawn translation worker")
}
```

- [ ] **Step 4: Re-run the targeted Rust tests and a full Rust check**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test tests::render_export_rejects_unknown_format tests::render_export_routes_srt_and_txt --lib"`

Expected: PASS for export dispatch tests

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: new commands are registered, plugins initialize cleanly, and `pipeline::start()` compiles with `session_id` flowing into both workers

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::export::tests::export_srt_renders_bilingual_blocks_with_next_entry_end_time session::history::tests::save_entry_upserts_same_id_and_keeps_latest_text tests::render_export_rejects_unknown_format --lib"`

Expected: PASS for export, history, and command dispatch coverage in one run

### Task 4: Frontend Tauri Bridge And Session Hook

**Files:**

- Modify: `package.json`
- Modify: `package-lock.json`
- Modify: `src/lib/tauri.ts`
- Create: `src/hooks/useSession.ts`

- [ ] **Step 1: Add the frontend plugin dependencies and write the failing type-level integration**

```json
// package.json
{
  "dependencies": {
    "@tauri-apps/api": "^2",
    "@tauri-apps/plugin-dialog": "^2",
    "@tauri-apps/plugin-fs": "^2",
    "@tauri-apps/plugin-opener": "^2"
  }
}
```

```typescript
// src/hooks/useSession.ts
import { useEffect, useRef, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { writeTextFile } from "@tauri-apps/plugin-fs";
import {
  onStatus,
  onSubtitle,
  onTranslatedSubtitle,
  tauri,
  type PipelineStatusEvent,
  type SessionMeta,
  type SubtitleEvent,
} from "@/lib/tauri";

export function useSession() {
  const [entries, setEntries] = useState<SubtitleEvent[]>([]);
  const [sessions, setSessions] = useState<SessionMeta[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<"live" | string>("live");
  const [search, setSearch] = useState("");
  const liveSessionIdRef = useRef<string | null>(null);

  useEffect(() => {
    tauri.listSessions().then(setSessions);
    const unSubtitle = onSubtitle(() => {});
    const unTranslated = onTranslatedSubtitle(() => {});
    const unStatus = onStatus((_evt: PipelineStatusEvent) => {});

    return () => {
      unSubtitle.then((fn) => fn());
      unTranslated.then((fn) => fn());
      unStatus.then((fn) => fn());
    };
  }, []);

  async function exportSession(format: "srt" | "txt") {
    const sessionId = activeSessionId === "live" ? liveSessionIdRef.current : activeSessionId;
    if (!sessionId) return;
    const content = await tauri.exportSession(sessionId, format);
    const path = await save({
      title: "Export subtitle session",
      defaultPath: `subecho-session.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    await writeTextFile(path, content);
  }

  return {
    entries,
    sessions,
    activeSessionId,
    search,
    setSearch,
    exportSession,
  };
}
```

- [ ] **Step 2: Run the frontend typecheck to verify it fails**

Run: `npm run typecheck`

Expected: FAIL with missing `SessionMeta`, missing `tauri.listSessions`, missing `tauri.exportSession`, or unresolved plugin imports before installation/lockfile update

- [ ] **Step 3: Install the JS plugins, expose the Tauri API, and complete the session hook**

Run: `npm install @tauri-apps/plugin-dialog@^2 @tauri-apps/plugin-fs@^2`

Expected: `package-lock.json` updated with both plugins

```typescript
// src/lib/tauri.ts
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type PipelineStatus = "idle" | "starting" | "running" | "stopping" | "error";

export interface AudioDevice {
  id: string;
  name: string;
  is_default: boolean;
}

export interface SubtitleEvent {
  id: string;
  ts_ms: number;
  source: string;
  translated?: string | null;
  is_final: boolean;
}

export interface SessionMeta {
  id: string;
  started_at: number;
  entry_count: number;
}

export interface PipelineStatusEvent {
  status: PipelineStatus;
  message?: string | null;
  backend?: string | null;
}

export interface ModelProbe {
  installed: boolean;
  label?: string | null;
  path?: string | null;
  searched: string[];
}

export const tauri = {
  listDevices: () => invoke<AudioDevice[]>("list_audio_devices"),
  probeModel: () => invoke<ModelProbe>("probe_model"),
  startCapture: (deviceId?: string) =>
    invoke<PipelineStatusEvent>("start_capture", { deviceId: deviceId ?? null }),
  setDeeplKey: (key: string) => invoke<void>("set_deepl_key", { key }),
  stopCapture: () => invoke<void>("stop_capture"),
  getStatus: () => invoke<PipelineStatusEvent>("get_pipeline_status"),
  listSessions: () => invoke<SessionMeta[]>("list_sessions"),
  getSession: (id: string) => invoke<SubtitleEvent[]>("get_session", { id }),
  exportSession: (id: string, format: "srt" | "txt") =>
    invoke<string>("export_session", { id, format }),
  deleteSession: (id: string) => invoke<void>("delete_session", { id }),
};

export function onSubtitle(cb: (e: SubtitleEvent) => void): Promise<UnlistenFn> {
  return listen<SubtitleEvent>("subtitle:update", (e) => cb(e.payload));
}

export function onTranslatedSubtitle(cb: (e: SubtitleEvent) => void): Promise<UnlistenFn> {
  return listen<SubtitleEvent>("subtitle:translated", (e) => cb(e.payload));
}

export function onStatus(cb: (e: PipelineStatusEvent) => void): Promise<UnlistenFn> {
  return listen<PipelineStatusEvent>("pipeline:status", (e) => cb(e.payload));
}
```

```typescript
// src/hooks/useSession.ts
import { useEffect, useMemo, useRef, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { writeTextFile } from "@tauri-apps/plugin-fs";
import {
  onStatus,
  onSubtitle,
  onTranslatedSubtitle,
  tauri,
  type PipelineStatusEvent,
  type SessionMeta,
  type SubtitleEvent,
} from "@/lib/tauri";

function mergeEntry(entries: SubtitleEvent[], next: SubtitleEvent): SubtitleEvent[] {
  const index = entries.findIndex((entry) => entry.id === next.id);
  if (index === -1) return [...entries, next].sort((a, b) => a.ts_ms - b.ts_ms);
  const updated = entries.slice();
  updated[index] = { ...updated[index], ...next };
  return updated.sort((a, b) => a.ts_ms - b.ts_ms);
}

function matchesSearch(entry: SubtitleEvent, search: string): boolean {
  if (!search.trim()) return true;
  const needle = search.trim().toLowerCase();
  return (
    entry.source.toLowerCase().includes(needle) ||
    (entry.translated ?? "").toLowerCase().includes(needle)
  );
}

export function useSession() {
  const [liveEntries, setLiveEntries] = useState<SubtitleEvent[]>([]);
  const [historyEntries, setHistoryEntries] = useState<SubtitleEvent[]>([]);
  const [sessions, setSessions] = useState<SessionMeta[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<"live" | string>("live");
  const [search, setSearch] = useState("");
  const liveSessionIdRef = useRef<string | null>(null);

  async function refreshSessions() {
    const next = await tauri.listSessions();
    setSessions(next);
    if (!liveSessionIdRef.current && next.length > 0) {
      liveSessionIdRef.current = next[0].id;
    }
    return next;
  }

  async function selectSession(id: "live" | string) {
    setActiveSessionId(id);
    if (id === "live") {
      setHistoryEntries([]);
      return;
    }
    const entries = await tauri.getSession(id);
    setHistoryEntries(entries);
  }

  async function deleteSession(id: string) {
    await tauri.deleteSession(id);
    if (activeSessionId === id) {
      setActiveSessionId("live");
      setHistoryEntries([]);
    }
    await refreshSessions();
  }

  async function exportSession(format: "srt" | "txt") {
    const sessionId = activeSessionId === "live" ? liveSessionIdRef.current : activeSessionId;
    if (!sessionId) return;

    const content = await tauri.exportSession(sessionId, format);
    const path = await save({
      title: "Export subtitle session",
      defaultPath: `subecho-session.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });

    if (!path) return;
    await writeTextFile(path, content);
  }

  useEffect(() => {
    refreshSessions().catch(() => {});

    const subtitleUn = onSubtitle((evt) => {
      setLiveEntries((prev) => mergeEntry(prev, evt));
    });

    const translatedUn = onTranslatedSubtitle((evt) => {
      setLiveEntries((prev) => mergeEntry(prev, evt));
      setHistoryEntries((prev) => mergeEntry(prev, evt));
    });

    const statusUn = onStatus(async (evt: PipelineStatusEvent) => {
      if (evt.status === "starting") {
        setLiveEntries([]);
        setActiveSessionId("live");
      }
      if (evt.status === "running") {
        const next = await refreshSessions();
        liveSessionIdRef.current = next[0]?.id ?? null;
      }
      if (evt.status === "idle") {
        await refreshSessions();
      }
    });

    return () => {
      subtitleUn.then((fn) => fn());
      translatedUn.then((fn) => fn());
      statusUn.then((fn) => fn());
    };
  }, []);

  const displayedEntries = useMemo(() => {
    const source = activeSessionId === "live" ? liveEntries : historyEntries;
    return source.filter((entry) => matchesSearch(entry, search));
  }, [activeSessionId, historyEntries, liveEntries, search]);

  return {
    entries: displayedEntries,
    sessions,
    activeSessionId,
    search,
    setSearch,
    selectSession,
    refreshSessions,
    deleteSession,
    exportSession,
  };
}
```

- [ ] **Step 4: Re-run the frontend typecheck**

Run: `npm run typecheck`

Expected: PASS with the session hook compiling against the new Tauri API and plugin imports

- [ ] **Step 5: Verification checkpoint**

Run: `npm run build`

Expected: build still fails only because `Timeline`/`MainApp` integration is not finished yet, not because of missing plugin or hook symbols

### Task 5: Timeline UI Integration And Full Verification

**Files:**

- Create: `src/windows/main/Timeline.tsx`
- Modify: `src/windows/main/MainApp.tsx`

- [ ] **Step 1: Write the failing UI integration by replacing the placeholder with the desired component usage**

```tsx
// src/windows/main/MainApp.tsx
import { Timeline } from "./Timeline";
import { useSession } from "@/hooks/useSession";

export function MainApp() {
  const session = useSession();
}

// replace the old timeline placeholder block with:
<section className="glass-panel p-5 flex-1 min-h-0">
  <Timeline {...session} />
</section>
```

- [ ] **Step 2: Run the frontend build to verify it fails**

Run: `npm run build`

Expected: FAIL with missing `Timeline` component or prop shape mismatch

- [ ] **Step 3: Implement the timeline component and wire it into the main window**

```tsx
// src/windows/main/Timeline.tsx
import { useEffect, useRef, useState } from "react";
import { Download, Search, Star, Trash2 } from "lucide-react";
import { cn } from "@/lib/utils";
import type { SessionMeta, SubtitleEvent } from "@/lib/tauri";

type TimelineProps = {
  entries: SubtitleEvent[];
  sessions: SessionMeta[];
  activeSessionId: "live" | string;
  search: string;
  setSearch: (value: string) => void;
  selectSession: (id: "live" | string) => void | Promise<void>;
  deleteSession: (id: string) => void | Promise<void>;
  exportSession: (format: "srt" | "txt") => void | Promise<void>;
};

export function Timeline({
  entries,
  sessions,
  activeSessionId,
  search,
  setSearch,
  selectSession,
  deleteSession,
  exportSession,
}: TimelineProps) {
  const [bookmarks, setBookmarks] = useState<Set<string>>(new Set());
  const [exportOpen, setExportOpen] = useState(false);
  const listRef = useRef<HTMLDivElement | null>(null);
  const shouldStickToBottomRef = useRef(true);

  useEffect(() => {
    const node = listRef.current;
    if (!node) return;
    if (activeSessionId !== "live") return;
    if (!shouldStickToBottomRef.current) return;
    node.scrollTop = node.scrollHeight;
  }, [activeSessionId, entries]);

  function onScroll() {
    const node = listRef.current;
    if (!node) return;
    const distance = node.scrollHeight - node.scrollTop - node.clientHeight;
    shouldStickToBottomRef.current = distance < 32;
  }

  function toggleBookmark(id: string) {
    setBookmarks((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  return (
    <div className="h-full min-h-0 grid grid-cols-[260px_minmax(0,1fr)] gap-4">
      <aside className="min-h-0 rounded-xl border border-ink-divider bg-bg-glass/40 p-3 flex flex-col gap-3">
        <button
          className={cn(
            "w-full rounded-lg border px-3 py-2 text-left transition",
            activeSessionId === "live"
              ? "border-accent bg-accent/15 text-ink-primary"
              : "border-ink-divider text-ink-secondary hover:bg-bg-glass"
          )}
          onClick={() => void selectSession("live")}
        >
          <div className="text-sm font-medium">当前会话</div>
          <div className="text-xs text-ink-muted">实时字幕流</div>
        </button>
        <div className="min-h-0 flex-1 overflow-y-auto space-y-2">
          {sessions.map((session) => (
            <div
              key={session.id}
              className={cn(
                "rounded-lg border px-3 py-2 transition",
                activeSessionId === session.id
                  ? "border-accent bg-accent/10"
                  : "border-ink-divider hover:bg-bg-glass/70"
              )}
            >
              <button className="w-full text-left" onClick={() => void selectSession(session.id)}>
                <div className="text-sm text-ink-primary">{formatSessionTime(session.started_at)}</div>
                <div className="text-xs text-ink-muted">{session.entry_count} 条字幕</div>
              </button>
              <button
                className="mt-2 inline-flex items-center gap-1 text-xs text-ink-muted hover:text-red-300"
                onClick={() => void deleteSession(session.id)}
              >
                <Trash2 className="h-3.5 w-3.5" /> 删除
              </button>
            </div>
          ))}
        </div>
      </aside>

      <section className="min-h-0 flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <label className="flex-1 flex items-center gap-2 rounded-lg border border-ink-divider bg-bg-glass/50 px-3 py-2">
            <Search className="h-4 w-4 text-ink-muted" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="搜索原文或译文"
              className="w-full bg-transparent text-sm text-ink-primary outline-none placeholder:text-ink-muted"
            />
          </label>
          <div className="relative">
            <button className="btn-ghost border border-ink-divider" onClick={() => setExportOpen((v) => !v)}>
              <Download className="h-4 w-4" /> 导出
            </button>
            {exportOpen && (
              <div className="absolute right-0 top-full mt-2 w-32 rounded-lg border border-ink-divider bg-[#11151d] p-1 shadow-glass">
                <button
                  className="w-full rounded-md px-3 py-2 text-left text-sm text-ink-primary hover:bg-bg-glass"
                  onClick={() => {
                    setExportOpen(false);
                    void exportSession("srt");
                  }}
                >
                  导出 SRT
                </button>
                <button
                  className="w-full rounded-md px-3 py-2 text-left text-sm text-ink-primary hover:bg-bg-glass"
                  onClick={() => {
                    setExportOpen(false);
                    void exportSession("txt");
                  }}
                >
                  导出 TXT
                </button>
              </div>
            )}
          </div>
        </div>

        <div ref={listRef} onScroll={onScroll} className="min-h-0 flex-1 overflow-y-auto rounded-xl border border-ink-divider bg-bg-glass/20">
          {entries.length === 0 ? (
            <div className="h-full flex items-center justify-center text-sm text-ink-muted">
              暂无字幕记录
            </div>
          ) : (
            <div className="divide-y divide-ink-divider/70">
              {entries.map((entry) => (
                <div key={entry.id} className="group grid grid-cols-[68px_minmax(0,1fr)] gap-4 px-4 py-3">
                  <div className="pt-1 text-xs font-mono text-ink-muted">{formatEntryTime(entry.ts_ms)}</div>
                  <div className="min-w-0">
                    <div className="flex items-start justify-between gap-3">
                      <p className="text-sm leading-6 text-ink-primary break-words">{entry.source}</p>
                      <button
                        className={cn(
                          "opacity-0 transition group-hover:opacity-100",
                          bookmarks.has(entry.id) && "opacity-100 text-amber-300"
                        )}
                        onClick={() => toggleBookmark(entry.id)}
                        title="收藏"
                      >
                        <Star className={cn("h-4 w-4", bookmarks.has(entry.id) && "fill-current")} />
                      </button>
                    </div>
                    {entry.translated && (
                      <p className="mt-1 text-sm leading-6 text-ink-secondary break-words">
                        {entry.translated}
                      </p>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

function formatEntryTime(tsMs: number): string {
  const totalSeconds = Math.floor(tsMs / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

function formatSessionTime(startedAt: number): string {
  return new Date(startedAt).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}
```

```tsx
// src/windows/main/MainApp.tsx
import { useEffect, useState } from "react";
import { useSession } from "@/hooks/useSession";
import { tauri, onStatus, type AudioDevice, type ModelProbe, type PipelineStatus } from "@/lib/tauri";
import { Timeline } from "./Timeline";

export function MainApp() {
  const session = useSession();
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [selected, setSelected] = useState<string | undefined>();
  const [status, setStatus] = useState<PipelineStatus>("idle");
  const [message, setMessage] = useState<string | null>(null);
  const [backend, setBackend] = useState<string | null>(null);
  const [model, setModel] = useState<ModelProbe | null>(null);
  const [deeplKey, setDeeplKey] = useState("");
  const [deeplStatus, setDeeplStatus] = useState<string | null>(null);
  const [savingKey, setSavingKey] = useState(false);

  useEffect(() => {
    tauri.listDevices().then((d) => {
      setDevices(d);
      const def = d.find((x) => x.is_default);
      if (def) setSelected(def.id);
    }).catch((e) => setMessage(String(e)));

    tauri.probeModel().then(setModel).catch((e) => setMessage(String(e)));

    const un = onStatus((s) => {
      setStatus(s.status);
      setMessage(s.message ?? null);
      if (s.backend) setBackend(s.backend);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const running = status === "running" || status === "starting";

  async function toggle() {
    try {
      if (running) {
        await tauri.stopCapture();
      } else {
        const r = await tauri.startCapture(selected);
        if (r.backend) setBackend(r.backend);
      }
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function saveDeeplKey() {
    setSavingKey(true);
    setDeeplStatus(null);
    try {
      await tauri.setDeeplKey(deeplKey);
      setDeeplStatus(deeplKey.trim() ? "DeepL Key 已保存到 settings.json" : "DeepL Key 已清空");
    } catch (e) {
      const msg = String(e);
      setDeeplStatus(msg);
      setMessage(msg);
    } finally {
      setSavingKey(false);
    }
  }
}

// replace the old timeline placeholder block with:
<section className="glass-panel p-5 flex-1 min-h-0">
  <Timeline {...session} />
</section>
```

- [ ] **Step 4: Run full verification**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: PASS with session persistence, commands, plugins, and pipeline changes compiled

Run: `npm run build`

Expected: PASS with the timeline, hook, and export UI compiled

- [ ] **Step 5: Final verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test session::export::tests::export_srt_renders_bilingual_blocks_with_next_entry_end_time session::history::tests::save_entry_upserts_same_id_and_keeps_latest_text tests::render_export_rejects_unknown_format --lib"`

Expected: PASS

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: PASS

Run: `npm run build`

Expected: PASS

## Self-Review

- Spec coverage:
  - session module with `Session` and `SessionMeta`: Task 1
  - SQLite `sessions` and `entries` plus `save_entry`, `list_sessions`, `get_session_entries`, `delete_session`: Task 2
  - Tauri commands `list_sessions`, `get_session`, `export_session`, `delete_session`: Task 3
  - pipeline live session creation and DB writes for update/translated flows: Task 3
  - frontend `useSession` hook with realtime subscription and export method: Task 4
  - timeline UI with search, export dropdown, auto-scroll, bookmark placeholder: Task 5
  - dialog permission from the original request: Task 3
  - actual write-to-path implementation required by save dialog flow: Tasks 3-4
- Placeholder scan:
  - No `TODO`, `TBD`, or “similar to above” placeholders remain
  - Every task includes explicit code and exact commands
- Type consistency:
  - `SessionMeta`, `SubtitleEvent`, `listSessions`, `getSession`, `exportSession`, `deleteSession`, and `activeSessionId` naming is consistent across Rust and TypeScript
  - The live session path uses `"live" | string` consistently in hook and component props
