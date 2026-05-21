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
    let started_at = u64_to_i64(started_at, "started_at")?;
    let conn = open_history_db(db_path)?;
    conn.execute(
        "INSERT INTO sessions (id, started_at) VALUES (?1, ?2)
         ON CONFLICT(id) DO NOTHING",
        params![session_id, started_at],
    )?;
    Ok(())
}

pub(crate) fn save_entry_at(db_path: &Path, session_id: &str, entry: &SubtitleEvent) -> Result<()> {
    let ts_ms = u64_to_i64(entry.ts_ms, "ts_ms")?;
    let conn = open_history_db(db_path)?;
    conn.execute(
        "INSERT INTO entries (id, session_id, ts_ms, source, translated)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
           session_id = excluded.session_id,
           ts_ms = excluded.ts_ms,
           source = excluded.source,
           translated = COALESCE(excluded.translated, entries.translated)",
        params![entry.id, session_id, ts_ms, entry.source, entry.translated],
    )?;
    Ok(())
}

pub(crate) fn list_sessions_at(db_path: &Path) -> Result<Vec<SessionMeta>> {
    let conn = open_history_db(db_path)?;
    let mut stmt = conn.prepare(
        "SELECT s.id, s.started_at, COUNT(e.id) AS entry_count
         FROM sessions s
         LEFT JOIN entries e ON e.session_id = s.id
         GROUP BY s.id, s.started_at
         ORDER BY s.started_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(SessionMeta {
            id: row.get(0)?,
            started_at: i64_to_u64(row.get(1)?, "started_at")?,
            entry_count: i64_to_usize(row.get(2)?, "entry_count")?,
        })
    })?;

    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub(crate) fn get_session_entries_at(
    db_path: &Path,
    session_id: &str,
) -> Result<Vec<SubtitleEvent>> {
    let conn = open_history_db(db_path)?;
    let mut stmt = conn.prepare(
        "SELECT id, ts_ms, source, translated
         FROM entries
         WHERE session_id = ?1
         ORDER BY ts_ms ASC",
    )?;
    let rows = stmt.query_map([session_id], |row| {
        Ok(SubtitleEvent {
            id: row.get(0)?,
            ts_ms: i64_to_u64(row.get(1)?, "ts_ms")?,
            source: row.get(2)?,
            translated: row.get(3)?,
            is_final: true,
        })
    })?;

    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub(crate) fn delete_session_at(db_path: &Path, session_id: &str) -> Result<()> {
    let conn = open_history_db(db_path)?;
    conn.execute("DELETE FROM sessions WHERE id = ?1", [session_id])?;
    Ok(())
}

fn history_db_path() -> Result<PathBuf> {
    let base = appdata_dir().context("unable to resolve history base directory")?;
    Ok(history_db_path_from_base(base))
}

pub(crate) fn appdata_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|base| base.join("SubEcho"))
    }

    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("SubEcho")
        })
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .map(|base| base.join("SubEcho"))
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        None
    }
}

fn history_db_path_from_base(base: PathBuf) -> PathBuf {
    base.join("history.db")
}

fn open_history_db(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("failed to create history directory at {}", parent.display())
        })?;
    }

    let conn = Connection::open(db_path)
        .with_context(|| format!("failed to open history database at {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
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
           ON entries(session_id, ts_ms);",
    )?;
    Ok(conn)
}

pub(crate) fn u64_to_i64(value: u64, field: &str) -> Result<i64> {
    i64::try_from(value).with_context(|| format!("{field} value {value} exceeds SQLite INTEGER"))
}

pub(crate) fn i64_to_u64(value: i64, field: &str) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{field} value {value} is out of range: {err}"),
            )),
        )
    })
}

fn i64_to_usize(value: i64, field: &str) -> rusqlite::Result<usize> {
    usize::try_from(value).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{field} value {value} is out of range: {err}"),
            )),
        )
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::{
        create_session_at, delete_session_at, get_session_entries_at, history_db_path_from_base,
        list_sessions_at, save_entry_at,
    };
    use crate::events::SubtitleEvent;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}", Uuid::new_v4()))
    }

    fn sample_entry(
        id: &str,
        ts_ms: u64,
        source: &str,
        translated: Option<&str>,
        is_final: bool,
    ) -> SubtitleEvent {
        SubtitleEvent {
            id: id.to_string(),
            ts_ms,
            source: source.to_string(),
            translated: translated.map(str::to_string),
            is_final,
        }
    }

    #[test]
    fn windows_history_db_path_uses_appdata_subecho_history_db() {
        let base = PathBuf::from(r"C:\Users\alice\AppData\Roaming\SubEcho");
        assert_eq!(
            history_db_path_from_base(base.clone()),
            base.join("history.db")
        );
    }

    #[test]
    fn save_entry_upserts_same_id_and_keeps_latest_text() {
        let root = temp_path("history-upsert");
        let db_path = root.join("SubEcho").join("history.db");
        let session_id = "session-a";

        create_session_at(&db_path, session_id, 100).unwrap();

        let first = sample_entry("entry-1", 500, "hello", Some("ni hao"), false);
        save_entry_at(&db_path, session_id, &first).unwrap();

        let updated = sample_entry("entry-1", 500, "hello again", None, true);
        save_entry_at(&db_path, session_id, &updated).unwrap();

        let entries = get_session_entries_at(&db_path, session_id).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "entry-1");
        assert_eq!(entries[0].source, "hello again");
        assert_eq!(entries[0].translated.as_deref(), Some("ni hao"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn list_sessions_returns_newest_first_with_entry_counts() {
        let root = temp_path("history-list");
        let db_path = root.join("SubEcho").join("history.db");

        create_session_at(&db_path, "older", 100).unwrap();
        create_session_at(&db_path, "newer", 200).unwrap();

        save_entry_at(
            &db_path,
            "older",
            &sample_entry("older-1", 10, "first", None, true),
        )
        .unwrap();
        save_entry_at(
            &db_path,
            "older",
            &sample_entry("older-2", 20, "second", None, true),
        )
        .unwrap();
        save_entry_at(
            &db_path,
            "newer",
            &sample_entry("newer-1", 15, "latest", None, true),
        )
        .unwrap();

        let sessions = list_sessions_at(&db_path).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].id, "newer");
        assert_eq!(sessions[0].started_at, 200);
        assert_eq!(sessions[0].entry_count, 1);
        assert_eq!(sessions[1].id, "older");
        assert_eq!(sessions[1].started_at, 100);
        assert_eq!(sessions[1].entry_count, 2);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delete_session_removes_session_and_entries() {
        let root = temp_path("history-delete");
        let db_path = root.join("SubEcho").join("history.db");
        let session_id = "session-delete";

        create_session_at(&db_path, session_id, 300).unwrap();
        save_entry_at(
            &db_path,
            session_id,
            &sample_entry("entry-delete", 42, "bye", Some("zai jian"), true),
        )
        .unwrap();

        delete_session_at(&db_path, session_id).unwrap();

        assert!(get_session_entries_at(&db_path, session_id)
            .unwrap()
            .is_empty());
        assert!(list_sessions_at(&db_path)
            .unwrap()
            .into_iter()
            .all(|session| session.id != session_id));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_entry_rejects_missing_parent_session() {
        let root = temp_path("history-missing-session");
        let db_path = root.join("SubEcho").join("history.db");

        let error = save_entry_at(
            &db_path,
            "missing-session",
            &sample_entry("entry-orphan", 10, "orphan", None, true),
        )
        .unwrap_err();

        assert!(
            error.to_string().contains("FOREIGN KEY") || error.to_string().contains("foreign key"),
            "unexpected error: {error:#}"
        );

        let _ = fs::remove_dir_all(root);
    }
}
