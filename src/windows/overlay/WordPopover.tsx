import { useEffect, useState } from "react";
import { emitVocabChanged, tauri, type WordEntry } from "@/lib/tauri";

interface WordPopoverProps {
  entry: WordEntry;
  loading: boolean;
  onClose: () => void;
  exampleSource?: string;
  exampleTranslated?: string | null;
}

const EXAM_TAGS = ["ielts", "toefl", "gre", "cet4", "cet6"] as const;

export function WordPopover({
  entry,
  loading,
  onClose,
  exampleSource,
  exampleTranslated,
}: WordPopoverProps) {
  const [favorited, setFavorited] = useState(false);
  const [saving, setSaving] = useState(false);
  const translationLines = (entry.translation ?? "")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, 4);
  const examTags = entry.tags.filter((tag) =>
    EXAM_TAGS.includes(tag.toLowerCase() as (typeof EXAM_TAGS)[number]),
  );
  const levelBadge =
    entry.frequency > 50000
      ? {
          label: "\u5e38\u7528",
          className: "border-emerald-400/40 bg-emerald-400/15 text-emerald-200",
        }
      : entry.frequency > 5000
        ? {
            label: "\u4e2d\u7ea7",
            className: "border-amber-400/40 bg-amber-400/15 text-amber-100",
          }
        : {
            label: "\u9ad8\u7ea7",
            className: "border-rose-400/40 bg-rose-400/15 text-rose-200",
          };

  useEffect(() => {
    setFavorited(false);
    setSaving(false);
  }, [entry.word]);

  async function toggleFavorite() {
    if (saving) {
      return;
    }

    setSaving(true);
    try {
      if (favorited) {
        await tauri.removeFromVocab(entry.word);
        setFavorited(false);
      } else {
        await tauri.addToVocab({
          word: entry.word,
          phonetic: entry.phonetic,
          translation: entry.translation,
          added_at: Date.now(),
          example_source: exampleSource ?? null,
          example_translated: exampleTranslated ?? null,
        });
        setFavorited(true);
      }
      await emitVocabChanged();
    } catch (error) {
      console.error("Failed to update vocab entry", error);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="glass-panel w-[min(28rem,calc(100vw-2rem))] border-white/10 bg-bg-panel/90 px-4 py-3 shadow-[0_20px_40px_rgba(0,0,0,0.4)]">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="text-xl font-semibold text-ink-primary">{entry.word}</h3>
            {entry.phonetic && (
              <span className="text-sm text-ink-muted">{entry.phonetic}</span>
            )}
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <span
              className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${levelBadge.className}`}
            >
              {levelBadge.label}
            </span>
            {examTags.map((tag) => (
              <span
                key={tag}
                className="rounded-full border border-accent/30 bg-accent/10 px-2 py-0.5 text-[11px] uppercase tracking-wide text-accent"
              >
                {tag}
              </span>
            ))}
            <span className="text-[11px] text-ink-muted">frq {entry.frequency}</span>
            {loading && (
              <span className="text-[11px] text-ink-muted">{"\u67e5\u8be2\u4e2d..."}</span>
            )}
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close dictionary popover"
          className="rounded-md px-2 py-1 text-sm text-ink-muted transition hover:bg-bg-glass hover:text-ink-primary"
        >
          {"\u2715"}
        </button>
      </div>

      <div className="mt-3 space-y-1 text-sm leading-6 text-ink-secondary">
        {translationLines.length > 0 ? (
          translationLines.map((line, index) => <p key={`${entry.word}-${index}`}>{line}</p>)
        ) : (
          <p className="text-ink-muted">{"\u672a\u627e\u5230\u4e2d\u6587\u91ca\u4e49"}</p>
        )}
      </div>

      <div className="mt-4 flex justify-end border-t border-white/10 pt-3">
        <button
          type="button"
          onClick={() => void toggleFavorite()}
          disabled={saving}
          className={`rounded-lg px-3 py-1.5 text-sm transition ${
            favorited
              ? "bg-amber-400/15 text-amber-200 hover:bg-amber-400/25"
              : "bg-bg-glass text-ink-secondary hover:text-ink-primary"
          } disabled:cursor-not-allowed disabled:opacity-60`}
        >
          <span className={favorited ? "text-amber-300" : ""}>
            {favorited ? "★" : "⭐"}
          </span>
          <span className="ml-2">{favorited ? "已收藏" : "收藏到生词本"}</span>
        </button>
      </div>
    </div>
  );
}
