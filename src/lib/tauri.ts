import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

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

export interface AppSettings {
  deepl_api_key?: string | null;
  subtitle_font_size?: number | null;
  overlay_opacity?: number | null;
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

export interface WordEntry {
  word: string;
  phonetic: string | null;
  translation: string | null;
  tags: string[];
  frequency: number;
}

export interface VocabEntry {
  word: string;
  phonetic: string | null;
  translation: string | null;
  added_at: number;
  example_source: string | null;
  example_translated: string | null;
}

const VOCAB_CHANGED_EVENT = "vocab:changed";

export const tauri = {
  listDevices: () => invoke<AudioDevice[]>("list_audio_devices"),
  probeModel: () => invoke<ModelProbe>("probe_model"),
  lookupWord: (word: string) => invoke<WordEntry | null>("lookup_word", { word }),
  startCapture: (deviceId?: string) =>
    invoke<PipelineStatusEvent>("start_capture", { deviceId: deviceId ?? null }),
  getSettings: () => invoke<AppSettings>("get_settings"),
  setDeeplKey: (key: string) => invoke<void>("set_deepl_key", { key }),
  setSubtitleFontSize: (size: number) =>
    invoke<void>("set_subtitle_font_size", { size }),
  setOverlayOpacity: (opacity: number) =>
    invoke<void>("set_overlay_opacity", { opacity }),
  stopCapture: () => invoke<void>("stop_capture"),
  getStatus: () => invoke<PipelineStatusEvent>("get_pipeline_status"),
  listSessions: () => invoke<SessionMeta[]>("list_sessions"),
  getSession: (id: string) => invoke<SubtitleEvent[]>("get_session", { id }),
  exportSession: (id: string, format: "srt" | "txt") =>
    invoke<string>("export_session", { id, format }),
  deleteSession: (id: string) => invoke<void>("delete_session", { id }),
  addToVocab: (entry: VocabEntry) => invoke<void>("add_to_vocab", { entry }),
  listVocab: () => invoke<VocabEntry[]>("list_vocab"),
  removeFromVocab: (word: string) => invoke<void>("remove_from_vocab", { word }),
  exportAnkiVocab: () => invoke<string>("export_anki_vocab"),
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

export function emitVocabChanged(): Promise<void> {
  return emit(VOCAB_CHANGED_EVENT);
}

export function onVocabChanged(cb: () => void): Promise<UnlistenFn> {
  return listen(VOCAB_CHANGED_EVENT, () => cb());
}
