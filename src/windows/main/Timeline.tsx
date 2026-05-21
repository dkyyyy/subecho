import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Download,
  FileText,
  History,
  Search,
  Star,
  Trash2,
} from "lucide-react";
import { useSession } from "@/hooks/useSession";
import { cn } from "@/lib/utils";

const LIVE_SESSION_ID = "live";
const AUTO_SCROLL_THRESHOLD = 72;

export function Timeline() {
  const {
    entries,
    sessions,
    activeSessionId,
    pipelineStatus,
    search,
    error,
    setSearch,
    selectSession,
    deleteSession,
    exportSession,
  } = useSession();
  const [bookmarks, setBookmarks] = useState<Set<string>>(() => new Set());
  const [exportOpen, setExportOpen] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const exportRef = useRef<HTMLDivElement | null>(null);
  const shouldStickToBottomRef = useRef(true);
  const viewingLive = activeSessionId === LIVE_SESSION_ID;

  useEffect(() => {
    const node = scrollRef.current;
    if (!node || !viewingLive || !shouldStickToBottomRef.current) {
      return;
    }

    node.scrollTop = node.scrollHeight;
  }, [entries, viewingLive]);

  useEffect(() => {
    if (!exportOpen) {
      return;
    }

    function handlePointerDown(event: MouseEvent) {
      if (!exportRef.current?.contains(event.target as Node)) {
        setExportOpen(false);
      }
    }

    window.addEventListener("mousedown", handlePointerDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
    };
  }, [exportOpen]);

  function handleTimelineScroll() {
    const node = scrollRef.current;
    if (!node) {
      return;
    }

    const distanceFromBottom = node.scrollHeight - node.scrollTop - node.clientHeight;
    shouldStickToBottomRef.current = distanceFromBottom <= AUTO_SCROLL_THRESHOLD;
  }

  function toggleBookmark(id: string) {
    setBookmarks((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  async function handleExport(format: "srt" | "txt") {
    setExportOpen(false);
    await exportSession(format);
  }

  return (
    <section className="glass-panel min-h-0 flex-1 overflow-hidden">
      <div className="flex h-full min-h-0 flex-col lg:flex-row">
        <aside className="flex w-full shrink-0 flex-col gap-4 border-b border-ink-divider p-5 lg:w-[320px] lg:border-b-0 lg:border-r">
          <div>
            <h2 className="text-sm font-medium text-ink-primary">Timeline</h2>
            <p className="mt-1 text-xs text-ink-secondary">
              Review the live session and saved history in one place.
            </p>
          </div>

          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-200">
              {error}
            </div>
          )}

          <div className="min-h-0 flex-1 overflow-y-auto pr-1">
            <div className="space-y-2">
              <SessionItem
                label="Current Session"
                detail={liveStatusLabel(pipelineStatus)}
                active={viewingLive}
                live
                onClick={() => void selectSession(LIVE_SESSION_ID)}
              />
              {sessions.length === 0 ? (
                <div className="rounded-xl border border-dashed border-ink-divider bg-bg-glass/20 px-3 py-4 text-xs text-ink-muted">
                  No saved sessions yet.
                </div>
              ) : (
                sessions.map((session) => (
                  <SessionItem
                    key={session.id}
                    label={formatSessionTime(session.started_at)}
                    detail={entryCountLabel(session.entry_count)}
                    active={activeSessionId === session.id}
                    onClick={() => void selectSession(session.id)}
                    onDelete={() => void deleteSession(session.id)}
                  />
                ))
              )}
            </div>
          </div>
        </aside>

        <div className="flex min-h-0 flex-1 flex-col">
          <div className="flex flex-col gap-3 border-b border-ink-divider px-5 py-4 lg:flex-row lg:items-center lg:justify-between">
            <label className="relative block flex-1">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-ink-muted" />
              <input
                type="search"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder="Search source or translation"
                className={cn(
                  "w-full rounded-lg border border-ink-divider bg-bg-glass py-2 pl-9 pr-3 text-sm text-ink-primary",
                  "focus:outline-none focus:ring-2 focus:ring-accent/60",
                )}
              />
            </label>

            <div className="flex items-center justify-between gap-3">
              <div>
                <p className="text-sm font-medium text-ink-primary">
                  {viewingLive ? "Live Feed" : "Session Replay"}
                </p>
                <p className="mt-1 text-xs text-ink-secondary">
                  {entries.length === 0 ? "No entries" : entryCountLabel(entries.length)}
                </p>
              </div>

              <div ref={exportRef} className="relative">
                <button
                  type="button"
                  onClick={() => setExportOpen((prev) => !prev)}
                  className="btn-ghost border border-ink-divider bg-bg-glass px-3 py-2 text-sm text-ink-primary"
                >
                  <Download className="h-4 w-4" />
                  Export
                  <ChevronDown className="h-4 w-4" />
                </button>

                {exportOpen && (
                  <div className="absolute right-0 top-full z-10 mt-2 w-36 rounded-lg border border-ink-divider bg-[#11151d] p-1 shadow-glass">
                    <button
                      type="button"
                      onClick={() => void handleExport("srt")}
                      className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm text-ink-primary hover:bg-bg-glass"
                    >
                      <Download className="h-4 w-4" />
                      Export SRT
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleExport("txt")}
                      className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm text-ink-primary hover:bg-bg-glass"
                    >
                      <FileText className="h-4 w-4" />
                      Export TXT
                    </button>
                  </div>
                )}
              </div>
            </div>
          </div>

          <div
            ref={scrollRef}
            onScroll={handleTimelineScroll}
            className="min-h-0 flex-1 overflow-y-auto px-5 py-4"
          >
            {entries.length === 0 ? (
              <div className="flex h-full min-h-[220px] items-center justify-center rounded-xl border border-dashed border-ink-divider bg-bg-glass/40 px-6 text-center text-sm text-ink-muted">
                {viewingLive
                  ? "Start capture to populate the live timeline."
                  : "This session does not have any subtitle entries."}
              </div>
            ) : (
              <div className="space-y-3">
                {entries.map((entry) => {
                  const bookmarked = bookmarks.has(entry.id);

                  return (
                    <article
                      key={entry.id}
                      className="group grid grid-cols-[56px_minmax(0,1fr)] gap-4 rounded-xl border border-transparent bg-bg-glass/30 px-3 py-3 transition hover:border-ink-divider hover:bg-bg-glass/60"
                    >
                      <div className="pt-1 text-xs font-mono text-ink-muted">
                        {formatElapsed(entry.ts_ms)}
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-start justify-between gap-3">
                          <p className="min-w-0 flex-1 break-words text-sm leading-6 text-ink-primary">
                            {entry.source}
                          </p>
                          <button
                            type="button"
                            onClick={() => toggleBookmark(entry.id)}
                            className={cn(
                              "rounded-md px-2 py-1 text-sm transition",
                              "opacity-0 group-hover:opacity-100",
                              bookmarked
                                ? "text-amber-300 opacity-100"
                                : "text-ink-muted hover:text-amber-200",
                            )}
                            title={bookmarked ? "Remove bookmark" : "Add bookmark"}
                            aria-label={bookmarked ? "Remove bookmark" : "Add bookmark"}
                          >
                            <Star
                              className="h-4 w-4"
                              fill={bookmarked ? "currentColor" : "none"}
                            />
                          </button>
                        </div>
                        <p className="mt-1 break-words text-sm leading-6 text-ink-secondary">
                          {entry.translated?.trim() || "Translation pending"}
                        </p>
                      </div>
                    </article>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

function SessionItem({
  label,
  detail,
  active,
  live,
  onClick,
  onDelete,
}: {
  label: string;
  detail: string;
  active: boolean;
  live?: boolean;
  onClick: () => void;
  onDelete?: () => void;
}) {
  return (
    <div
      className={cn(
        "group rounded-xl border p-3 transition",
        active
          ? "border-accent/40 bg-accent/10"
          : "border-ink-divider bg-bg-glass/30 hover:bg-bg-glass/60",
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <button
          type="button"
          onClick={onClick}
          className="min-w-0 flex-1 text-left"
        >
          <div className="flex items-center gap-2 text-sm font-medium text-ink-primary">
            {live ? <History className="h-4 w-4 text-accent" /> : null}
            <span className="truncate">{label}</span>
          </div>
          <p className="mt-1 truncate text-xs text-ink-secondary">{detail}</p>
        </button>

        {onDelete && (
          <button
            type="button"
            onClick={onDelete}
            className="btn-ghost px-2 py-1 text-xs opacity-70 hover:opacity-100"
            title="Delete session"
            aria-label="Delete session"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
    </div>
  );
}

function formatElapsed(tsMs: number): string {
  const totalSeconds = Math.max(0, Math.floor(tsMs / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

function formatSessionTime(startedAt: number): string {
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  }).format(startedAt);
}

function liveStatusLabel(status: string): string {
  switch (status) {
    case "running":
      return "Capturing";
    case "starting":
      return "Starting";
    case "stopping":
      return "Stopping";
    case "error":
      return "Error";
    default:
      return "Idle";
  }
}

function entryCountLabel(count: number): string {
  return `${count} ${count === 1 ? "entry" : "entries"}`;
}
