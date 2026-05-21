use crate::events::SubtitleEvent;

pub fn export_srt(entries: &[SubtitleEvent]) -> String {
    let entries = sorted_exportable_entries(entries);
    let mut blocks = Vec::with_capacity(entries.len());

    for (index, entry) in entries.iter().enumerate() {
        let end_ms = entries
            .get(index + 1)
            .map(|next| next.ts_ms.saturating_sub(1).max(entry.ts_ms))
            .unwrap_or_else(|| entry.ts_ms + 2_000);

        let mut block = vec![
            (index + 1).to_string(),
            format!(
                "{} --> {}",
                format_srt_timestamp(entry.ts_ms),
                format_srt_timestamp(end_ms)
            ),
            entry.source.clone(),
        ];

        if let Some(translated) = normalized_translation(entry) {
            block.push(translated.to_string());
        }

        blocks.push(block.join("\n"));
    }

    blocks.join("\n\n")
}

pub fn export_txt(entries: &[SubtitleEvent]) -> String {
    sorted_exportable_entries(entries)
        .into_iter()
        .map(|entry| {
            let mut lines = vec![format!("[{}] {}", format_mm_ss(entry.ts_ms), entry.source)];
            if let Some(translated) = normalized_translation(entry) {
                lines.push(format!("        {translated}"));
            }
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn sorted_exportable_entries(entries: &[SubtitleEvent]) -> Vec<&SubtitleEvent> {
    let mut sorted = entries
        .iter()
        .filter(|entry| !entry.source.trim().is_empty())
        .collect::<Vec<_>>();
    sorted.sort_by_key(|entry| entry.ts_ms);
    sorted
}

fn normalized_translation(entry: &SubtitleEvent) -> Option<&str> {
    entry
        .translated
        .as_deref()
        .map(str::trim)
        .filter(|translated| !translated.is_empty())
}

fn format_srt_timestamp(ts_ms: u64) -> String {
    let total_seconds = ts_ms / 1_000;
    let hours = total_seconds / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    let millis = ts_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

fn format_mm_ss(ts_ms: u64) -> String {
    let total_seconds = ts_ms / 1_000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes:02}:{seconds:02}")
}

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

        assert_eq!(
            srt,
            "1\n00:00:01,000 --> 00:00:02,499\nhello\n你好\n\n2\n00:00:02,500 --> 00:00:04,500\nworld"
        );
    }

    #[test]
    fn export_txt_renders_mm_ss_with_optional_translation_line() {
        let entries = vec![
            entry("a", 65_000, "hello", Some("你好")),
            entry("b", 127_000, "bye", None),
        ];

        let txt = export_txt(&entries);

        assert_eq!(txt, "[01:05] hello\n        你好\n[02:07] bye");
    }

    #[test]
    fn export_srt_clamps_duplicate_timestamps_to_non_reversed_ranges() {
        let entries = vec![
            entry("a", 1_000, "hello", None),
            entry("b", 1_000, "again", None),
        ];

        let srt = export_srt(&entries);

        assert_eq!(
            srt,
            "1\n00:00:01,000 --> 00:00:01,000\nhello\n\n2\n00:00:01,000 --> 00:00:03,000\nagain"
        );
    }
}
