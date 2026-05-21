use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WordEntry {
    pub word: String,
    pub phonetic: Option<String>,
    pub translation: Option<String>,
    pub tags: Vec<String>,
    pub frequency: i32,
}

pub fn lookup_word(word: &str) -> Result<Option<WordEntry>> {
    let normalized = normalize_lookup_word(word);
    if normalized.is_empty() {
        return Ok(None);
    }

    let Some(db_path) = find_existing_dict_db(dict_db_candidates()) else {
        return Ok(None);
    };

    lookup_word_at(&db_path, &normalized)
}

fn dict_db_candidates() -> Vec<PathBuf> {
    dict_db_candidates_for(
        std::env::var_os("APPDATA").map(PathBuf::from),
        current_exe_dir(),
    )
}

fn dict_db_candidates_for(appdata: Option<PathBuf>, exe_dir: Option<PathBuf>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(appdata) = appdata {
        candidates.push(appdata.join("SubEcho").join("ecdict.db"));
    }
    if let Some(exe_dir) = exe_dir {
        candidates.push(exe_dir.join("dict").join("ecdict.db"));
    }

    candidates
}

fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.to_path_buf()))
}

fn fuzzy_lookup_pattern(word: &str) -> Option<String> {
    let trimmed = normalize_lookup_word(word);
    if trimmed.len() <= 2 {
        return None;
    }

    let stem = if trimmed.ends_with("ied") && trimmed.len() > 4 {
        format!("{}y", &trimmed[..trimmed.len() - 3])
    } else if trimmed.ends_with("ies") && trimmed.len() > 4 {
        format!("{}y", &trimmed[..trimmed.len() - 3])
    } else if trimmed.ends_with("ing") && trimmed.len() > 5 {
        reduce_doubled_consonant(trimmed[..trimmed.len() - 3].to_string())
    } else if trimmed.ends_with("ed") && trimmed.len() > 4 {
        let stem = reduce_doubled_consonant(trimmed[..trimmed.len() - 2].to_string());
        if stem.ends_with('i') {
            format!("{}y", &stem[..stem.len() - 1])
        } else {
            stem
        }
    } else if trimmed.ends_with("es") && trimmed.len() > 4 {
        trimmed[..trimmed.len() - 2].to_string()
    } else if trimmed.ends_with('s') && trimmed.len() > 3 {
        trimmed[..trimmed.len() - 1].to_string()
    } else {
        return None;
    };

    (stem.len() >= 3 && stem != trimmed).then(|| format!("{stem}%"))
}

fn normalize_lookup_word(word: &str) -> String {
    word.trim().to_ascii_lowercase()
}

fn reduce_doubled_consonant(mut stem: String) -> String {
    let mut chars = stem.chars().rev();
    let last = chars.next();
    let prev = chars.next();

    if let (Some(last), Some(prev)) = (last, prev) {
        if last == prev && !matches!(last, 'a' | 'e' | 'i' | 'o' | 'u') {
            stem.pop();
        }
    }

    stem
}

fn find_existing_dict_db(candidates: Vec<PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|candidate| candidate.exists())
}

fn lookup_word_at(db_path: &std::path::Path, word: &str) -> Result<Option<WordEntry>> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open dictionary at {}", db_path.display()))?;

    if let Some(entry) = lookup_exact(&conn, word)? {
        return Ok(Some(entry));
    }

    let Some(pattern) = fuzzy_lookup_pattern(word) else {
        return Ok(None);
    };

    lookup_fuzzy(&conn, &pattern)
}

fn lookup_exact(conn: &Connection, word: &str) -> Result<Option<WordEntry>> {
    conn.query_row(
        "SELECT word, phonetic, translation, tag, frq
         FROM stardict
         WHERE word = ?1 COLLATE NOCASE
         LIMIT 1",
        [word],
        map_entry,
    )
    .optional()
    .map_err(Into::into)
}

fn lookup_fuzzy(conn: &Connection, pattern: &str) -> Result<Option<WordEntry>> {
    conn.query_row(
        "SELECT word, phonetic, translation, tag, frq
         FROM stardict
         WHERE word LIKE ?1 COLLATE NOCASE
         LIMIT 1",
        [pattern],
        map_entry,
    )
    .optional()
    .map_err(Into::into)
}

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<WordEntry> {
    let frequency = row.get::<_, Option<i64>>(4)?.unwrap_or_default();

    Ok(WordEntry {
        word: row.get(0)?,
        phonetic: row.get(1)?,
        translation: row.get(2)?,
        tags: row
            .get::<_, Option<String>>(3)?
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        frequency: frequency.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use rusqlite::Connection;
    use uuid::Uuid;

    use super::{dict_db_candidates_for, fuzzy_lookup_pattern, lookup_word_at};

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}", Uuid::new_v4()))
    }

    fn write_test_db(path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE stardict (
                word TEXT,
                phonetic TEXT,
                definition TEXT,
                translation TEXT,
                tag TEXT,
                frq INTEGER
            );
            INSERT INTO stardict (word, phonetic, definition, translation, tag, frq) VALUES
                ('run', '[run]', 'to move fast', 'run fast\noperate', 'ielts toefl', 60001),
                ('study', '[study]', 'to learn', 'study\nresearch', 'cet4 gre', 12000),
                ('cat', '[cat]', 'an animal', 'cat', 'cet4', 4800);",
        )
        .unwrap();
    }

    #[test]
    fn uses_appdata_then_exe_dict_search_order() {
        let appdata = PathBuf::from(r"C:\Users\alice\AppData\Roaming");
        let exe_dir = PathBuf::from(r"D:\Apps\SubEcho");

        let candidates = dict_db_candidates_for(Some(appdata.clone()), Some(exe_dir.clone()));

        assert_eq!(
            candidates,
            vec![
                appdata.join("SubEcho").join("ecdict.db"),
                exe_dir.join("dict").join("ecdict.db"),
            ]
        );
    }

    #[test]
    fn fuzzy_lookup_pattern_reduces_common_suffixes_to_prefix_match() {
        assert_eq!(fuzzy_lookup_pattern("Running"), Some("run%".to_string()));
        assert_eq!(fuzzy_lookup_pattern("studied"), Some("study%".to_string()));
        assert_eq!(fuzzy_lookup_pattern("cats"), Some("cat%".to_string()));
        assert_eq!(fuzzy_lookup_pattern("go"), None);
    }

    #[test]
    fn lookup_word_at_matches_case_insensitive_exact_rows() {
        let root = temp_path("dict-exact");
        let db_path = root.join("ecdict.db");
        write_test_db(&db_path);

        let entry = lookup_word_at(&db_path, "RUN").unwrap().unwrap();

        assert_eq!(entry.word, "run");
        assert_eq!(entry.phonetic.as_deref(), Some("[run]"));
        assert_eq!(entry.translation.as_deref(), Some("run fast\noperate"));
        assert_eq!(entry.tags, vec!["ielts", "toefl"]);
        assert_eq!(entry.frequency, 60001);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn lookup_word_at_falls_back_to_stemmed_like_query() {
        let root = temp_path("dict-fuzzy");
        let db_path = root.join("ecdict.db");
        write_test_db(&db_path);

        let entry = lookup_word_at(&db_path, "studied").unwrap().unwrap();

        assert_eq!(entry.word, "study");
        assert_eq!(entry.translation.as_deref(), Some("study\nresearch"));

        let _ = fs::remove_dir_all(root);
    }
}
