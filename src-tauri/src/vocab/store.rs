use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::session::history::{appdata_dir, i64_to_u64, u64_to_i64};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VocabEntry {
    pub word: String,
    pub phonetic: Option<String>,
    pub translation: Option<String>,
    pub added_at: u64,
    pub example_source: Option<String>,
    pub example_translated: Option<String>,
}

pub fn add_to_vocab(entry: &VocabEntry) -> Result<()> {
    add_to_vocab_at(&vocab_db_path()?, entry)
}

pub fn list_vocab() -> Result<Vec<VocabEntry>> {
    list_vocab_at(&vocab_db_path()?)
}

pub fn remove_from_vocab(word: &str) -> Result<()> {
    remove_from_vocab_at(&vocab_db_path()?, word)
}

pub fn export_anki(entries: &[VocabEntry]) -> String {
    let mut rows = Vec::with_capacity(entries.len() + 1);
    rows.push("#separator:tab".to_string());
    rows.extend(entries.iter().map(|entry| {
        [
            entry.word.clone(),
            entry.phonetic.clone().unwrap_or_default(),
            entry
                .translation
                .clone()
                .unwrap_or_default()
                .replace('\n', "<br>"),
            entry.example_source.clone().unwrap_or_default(),
            entry.example_translated.clone().unwrap_or_default(),
        ]
        .join("\t")
    }));
    rows.join("\n")
}

fn vocab_db_path() -> Result<PathBuf> {
    let dir = appdata_dir().context("unable to resolve vocab base directory")?;
    Ok(vocab_db_path_from_dir(dir))
}

fn open_vocab_db(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create vocab directory at {}", parent.display()))?;
    }

    let conn = Connection::open(db_path)
        .with_context(|| format!("failed to open vocab database at {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS vocab (
            word TEXT PRIMARY KEY,
            phonetic TEXT,
            translation TEXT,
            added_at INTEGER NOT NULL,
            example_source TEXT,
            example_translated TEXT
         );",
    )?;
    Ok(conn)
}

fn vocab_db_path_from_dir(dir: PathBuf) -> PathBuf {
    dir.join("history.db")
}

fn add_to_vocab_at(db_path: &Path, entry: &VocabEntry) -> Result<()> {
    let added_at = u64_to_i64(entry.added_at, "added_at")?;
    let conn = open_vocab_db(db_path)?;
    conn.execute(
        "INSERT OR REPLACE INTO vocab (
            word, phonetic, translation, added_at, example_source, example_translated
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            entry.word,
            entry.phonetic,
            entry.translation,
            added_at,
            entry.example_source,
            entry.example_translated,
        ],
    )?;
    Ok(())
}

fn list_vocab_at(db_path: &Path) -> Result<Vec<VocabEntry>> {
    let conn = open_vocab_db(db_path)?;
    let mut stmt = conn.prepare(
        "SELECT word, phonetic, translation, added_at, example_source, example_translated
         FROM vocab
         ORDER BY added_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(VocabEntry {
            word: row.get(0)?,
            phonetic: row.get(1)?,
            translation: row.get(2)?,
            added_at: i64_to_u64(row.get(3)?, "added_at")?,
            example_source: row.get(4)?,
            example_translated: row.get(5)?,
        })
    })?;

    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

fn remove_from_vocab_at(db_path: &Path, word: &str) -> Result<()> {
    let conn = open_vocab_db(db_path)?;
    conn.execute("DELETE FROM vocab WHERE word = ?1 COLLATE NOCASE", [word])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::{
        add_to_vocab_at, export_anki, list_vocab_at, remove_from_vocab_at, vocab_db_path_from_dir,
        VocabEntry,
    };

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}", Uuid::new_v4()))
    }

    fn sample_entry(word: &str, added_at: u64) -> VocabEntry {
        VocabEntry {
            word: word.to_string(),
            phonetic: Some(format!("/{word}/")),
            translation: Some("line 1\nline 2".to_string()),
            added_at,
            example_source: Some(format!("source for {word}")),
            example_translated: Some(format!("translated for {word}")),
        }
    }

    #[test]
    fn vocab_db_path_uses_shared_history_db_file() {
        let dir = PathBuf::from(r"C:\Users\alice\AppData\Roaming\SubEcho");

        assert_eq!(vocab_db_path_from_dir(dir.clone()), dir.join("history.db"));
    }

    #[test]
    fn add_and_list_vocab_returns_newest_first() {
        let root = temp_path("vocab-list");
        let db_path = root.join("SubEcho").join("history.db");

        add_to_vocab_at(&db_path, &sample_entry("older", 10)).unwrap();
        add_to_vocab_at(&db_path, &sample_entry("newer", 20)).unwrap();

        let entries = list_vocab_at(&db_path).unwrap();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].word, "newer");
        assert_eq!(entries[1].word, "older");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn add_to_vocab_replaces_existing_word_payload() {
        let root = temp_path("vocab-replace");
        let db_path = root.join("SubEcho").join("history.db");

        add_to_vocab_at(&db_path, &sample_entry("echo", 10)).unwrap();

        let mut replacement = sample_entry("echo", 99);
        replacement.translation = Some("updated".to_string());
        replacement.example_source = Some("latest source".to_string());
        replacement.example_translated = None;
        add_to_vocab_at(&db_path, &replacement).unwrap();

        let entries = list_vocab_at(&db_path).unwrap();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].word, "echo");
        assert_eq!(entries[0].translation.as_deref(), Some("updated"));
        assert_eq!(entries[0].added_at, 99);
        assert_eq!(entries[0].example_source.as_deref(), Some("latest source"));
        assert_eq!(entries[0].example_translated, None);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn remove_vocab_word_is_case_insensitive() {
        let root = temp_path("vocab-remove");
        let db_path = root.join("SubEcho").join("history.db");

        add_to_vocab_at(&db_path, &sample_entry("Shadowing", 10)).unwrap();

        remove_from_vocab_at(&db_path, "shadowing").unwrap();

        assert!(list_vocab_at(&db_path).unwrap().is_empty());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn export_anki_emits_tab_separated_rows_with_html_breaks() {
        let mut entry = sample_entry("trace", 1);
        entry.phonetic = None;
        entry.example_translated = None;

        let exported = export_anki(&[entry]);

        assert_eq!(
            exported,
            "#separator:tab\ntrace\t\tline 1<br>line 2\tsource for trace\t"
        );
    }
}
