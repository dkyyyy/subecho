import { useEffect, useEffectEvent, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { writeTextFile } from "@tauri-apps/plugin-fs";
import { Download, Search, Trash2 } from "lucide-react";
import { cn } from "@/lib/utils";
import { emitVocabChanged, onVocabChanged, tauri, type VocabEntry } from "@/lib/tauri";

interface WordBookProps {
  onCountChange?: (count: number) => void;
}

export function WordBook({ onCountChange }: WordBookProps) {
  const [entries, setEntries] = useState<VocabEntry[]>([]);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(true);
  const [exporting, setExporting] = useState(false);
  const [busyWord, setBusyWord] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useEffectEvent(async () => {
    setLoading(true);
    try {
      const nextEntries = await tauri.listVocab();
      setEntries(nextEntries);
      setError(null);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setLoading(false);
    }
  });

  useEffect(() => {
    void refresh();

    const unlisten = onVocabChanged(() => {
      void refresh();
    });

    return () => {
      unlisten.then((cleanup) => cleanup());
    };
  }, []);

  useEffect(() => {
    onCountChange?.(entries.length);
  }, [entries.length, onCountChange]);

  async function handleDelete(word: string) {
    setBusyWord(word);
    try {
      await tauri.removeFromVocab(word);
      await emitVocabChanged();
      await refresh();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusyWord(null);
    }
  }

  async function handleExport() {
    setExporting(true);
    try {
      const content = await tauri.exportAnkiVocab();
      const path = await save({
        title: "Export Anki TSV",
        defaultPath: "subecho-vocab.txt",
        filters: [{ name: "Anki TSV", extensions: ["txt"] }],
      });
      if (!path) {
        return;
      }

      await writeTextFile(path, content);
      setError(null);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setExporting(false);
    }
  }

  const filteredEntries = entries.filter((entry) => {
    const needle = search.trim().toLowerCase();
    if (!needle) {
      return true;
    }

    return [
      entry.word,
      entry.phonetic ?? "",
      entry.translation ?? "",
      entry.example_source ?? "",
      entry.example_translated ?? "",
    ].some((value) => value.toLowerCase().includes(needle));
  });

  return (
    <div className="border-t border-ink-divider/80 px-5 py-4">
      <div className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
        <label className="relative block flex-1">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-ink-muted" />
          <input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="Search words, meanings, or examples"
            className={cn(
              "w-full rounded-lg border border-ink-divider bg-bg-glass py-2 pl-9 pr-3 text-sm text-ink-primary",
              "focus:outline-none focus:ring-2 focus:ring-accent/60",
            )}
          />
        </label>

        <button
          type="button"
          onClick={() => void handleExport()}
          disabled={exporting || entries.length === 0}
          className="btn-ghost border border-ink-divider bg-bg-glass px-3 py-2 text-sm text-ink-primary disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Download className="h-4 w-4" />
          {exporting ? "Exporting..." : "导出 Anki"}
        </button>
      </div>

      {error && (
        <div className="mt-3 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-200">
          {error}
        </div>
      )}

      <div className="mt-4">
        {loading ? (
          <div className="rounded-xl border border-dashed border-ink-divider bg-bg-glass/30 px-4 py-8 text-center text-sm text-ink-muted">
            Loading vocab...
          </div>
        ) : filteredEntries.length === 0 ? (
          <div className="rounded-xl border border-dashed border-ink-divider bg-bg-glass/30 px-4 py-8 text-center text-sm text-ink-muted">
            暂无生词
          </div>
        ) : (
          <div className="space-y-2">
            {filteredEntries.map((entry) => (
              <article
                key={entry.word}
                className="group rounded-xl border border-ink-divider bg-bg-glass/25 px-4 py-3 transition hover:bg-bg-glass/45"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="text-sm font-semibold text-ink-primary">{entry.word}</h3>
                      {entry.phonetic && (
                        <span className="text-xs text-ink-muted">{entry.phonetic}</span>
                      )}
                    </div>
                    <p className="mt-1 line-clamp-1 text-sm text-ink-secondary">
                      {(entry.translation ?? "No translation").split("\n")[0]}
                    </p>
                    {entry.example_source && (
                      <p className="mt-2 line-clamp-2 text-xs leading-5 text-ink-muted">
                        {entry.example_source}
                      </p>
                    )}
                  </div>

                  <button
                    type="button"
                    onClick={() => void handleDelete(entry.word)}
                    disabled={busyWord === entry.word}
                    className="btn-ghost px-2 py-1 text-xs text-ink-muted opacity-0 transition group-hover:opacity-100 hover:text-red-200 disabled:cursor-not-allowed disabled:opacity-60"
                    title="Delete word"
                    aria-label={`Delete ${entry.word}`}
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
              </article>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
