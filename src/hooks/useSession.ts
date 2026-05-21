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

function mergeEntry(entries: SubtitleEvent[], next: SubtitleEvent): SubtitleEvent[] {
  const index = entries.findIndex((entry) => entry.id === next.id);

  if (index === -1) {
    return [...entries, next].sort((a, b) => a.ts_ms - b.ts_ms);
  }

  const updated = entries.slice();
  updated[index] = { ...updated[index], ...next };
  return updated.sort((a, b) => a.ts_ms - b.ts_ms);
}

function matchesSearch(entry: SubtitleEvent, search: string): boolean {
  const needle = search.trim().toLowerCase();
  if (!needle) return true;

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
  const [pipelineStatus, setPipelineStatus] = useState<PipelineStatusEvent["status"]>("idle");
  const [search, setSearch] = useState("");
  const [error, setError] = useState<string | null>(null);
  const liveSessionIdRef = useRef<string | null>(null);
  const historyRequestRef = useRef(0);

  function captureError(cause: unknown): string {
    const message = String(cause);
    setError(message);
    return message;
  }

  async function refreshSessions() {
    try {
      const next = await tauri.listSessions();
      setSessions(next);
      setError(null);
      return next;
    } catch (cause) {
      captureError(cause);
      throw cause;
    }
  }

  async function refreshLiveSessionTarget() {
    const next = await refreshSessions();
    liveSessionIdRef.current = next[0]?.id ?? null;
    return liveSessionIdRef.current;
  }

  async function hydrateStatus() {
    try {
      const status = await tauri.getStatus();
      setPipelineStatus(status.status);
      setError(null);

      if (status.status === "running") {
        await refreshLiveSessionTarget();
      } else if (status.status === "starting") {
        liveSessionIdRef.current = null;
        setLiveEntries([]);
        setActiveSessionId("live");
      } else {
        await refreshSessions();
      }
    } catch (cause) {
      captureError(cause);
    }
  }

  async function selectSession(id: "live" | string) {
    historyRequestRef.current += 1;
    const requestId = historyRequestRef.current;
    setActiveSessionId(id);

    if (id === "live") {
      setHistoryEntries([]);
      return;
    }

    setHistoryEntries([]);

    try {
      const entries = await tauri.getSession(id);

      if (historyRequestRef.current !== requestId) {
        return;
      }

      setHistoryEntries(entries);
      setError(null);
    } catch (cause) {
      if (historyRequestRef.current === requestId) {
        captureError(cause);
      }
    }
  }

  async function deleteSession(id: string) {
    if (pipelineStatus === "running" && liveSessionIdRef.current === id) {
      captureError("Cannot delete the active live session while capture is running.");
      return;
    }

    try {
      await tauri.deleteSession(id);
      setError(null);

      if (liveSessionIdRef.current === id) {
        liveSessionIdRef.current = null;
      }

      historyRequestRef.current += 1;

      if (activeSessionId === id) {
        setActiveSessionId("live");
        setHistoryEntries([]);
      }

      await refreshSessions();
    } catch (cause) {
      captureError(cause);
    }
  }

  async function exportSession(format: "srt" | "txt") {
    try {
      const sessionId = activeSessionId === "live"
        ? (liveSessionIdRef.current ?? (pipelineStatus === "running"
            ? await refreshLiveSessionTarget()
            : null))
        : activeSessionId;
      if (!sessionId) return;

      const content = await tauri.exportSession(sessionId, format);
      const path = await save({
        title: "Export subtitle session",
        defaultPath: `subecho-session.${format}`,
        filters: [{ name: format.toUpperCase(), extensions: [format] }],
      });
      if (!path) return;

      await writeTextFile(path, content);
      setError(null);
    } catch (cause) {
      captureError(cause);
    }
  }

  useEffect(() => {
    void hydrateStatus();

    const subtitleUn = onSubtitle((event) => {
      setLiveEntries((prev) => mergeEntry(prev, event));
    });

    const translatedUn = onTranslatedSubtitle((event) => {
      setLiveEntries((prev) => mergeEntry(prev, event));
    });

    const statusUn = onStatus((event: PipelineStatusEvent) => {
      setPipelineStatus(event.status);

      if (event.status === "starting") {
        liveSessionIdRef.current = null;
        setLiveEntries([]);
        setActiveSessionId("live");
        return;
      }

      if (event.status === "running") {
        void refreshLiveSessionTarget().catch((cause) => {
          captureError(cause);
        });
        return;
      }

      if (event.status === "idle" || event.status === "error") {
        void refreshSessions().catch((cause) => {
          captureError(cause);
        });
      }
    });

    return () => {
      subtitleUn.then((fn) => fn());
      translatedUn.then((fn) => fn());
      statusUn.then((fn) => fn());
    };
  }, []);

  const displayedEntries = (activeSessionId === "live" ? liveEntries : historyEntries).filter((entry) =>
    matchesSearch(entry, search),
  );

  return {
    entries: displayedEntries,
    liveEntries,
    historyEntries,
    sessions,
    activeSessionId,
    pipelineStatus,
    search,
    error,
    setSearch,
    selectSession,
    refreshSessions,
    deleteSession,
    exportSession,
  };
}
