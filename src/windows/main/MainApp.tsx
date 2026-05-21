import { useEffect, useState } from "react";
import {
  BookOpen,
  ChevronDown,
  Cpu,
  Mic,
  Play,
  Settings as SettingsIcon,
  Square,
  Waves,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { Timeline } from "./Timeline";
import { TitleBarButtons } from "./TitleBarButtons";
import { WordBook } from "./WordBook";
import {
  tauri,
  onStatus,
  type AudioDevice,
  type ModelProbe,
  type PipelineStatus,
} from "@/lib/tauri";

const MODEL_INSTALL_COMMAND =
  'powershell -ExecutionPolicy Bypass -File ".\\scripts\\download-model.ps1"';

export function MainApp() {
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [selected, setSelected] = useState<string | undefined>();
  const [status, setStatus] = useState<PipelineStatus>("idle");
  const [message, setMessage] = useState<string | null>(null);
  const [backend, setBackend] = useState<string | null>(null);
  const [model, setModel] = useState<ModelProbe | null>(null);
  const [deeplKey, setDeeplKey] = useState("");
  const [deeplStatus, setDeeplStatus] = useState<string | null>(null);
  const [savingKey, setSavingKey] = useState(false);
  const [wordBookOpen, setWordBookOpen] = useState(false);
  const [vocabCount, setVocabCount] = useState(0);

  useEffect(() => {
    tauri
      .listDevices()
      .then((nextDevices) => {
        setDevices(nextDevices);
        const defaultDevice = nextDevices.find((device) => device.is_default);
        if (defaultDevice) {
          setSelected(defaultDevice.id);
        }
      })
      .catch((cause) => setMessage(String(cause)));

    tauri.probeModel().then(setModel).catch((cause) => setMessage(String(cause)));
    tauri
      .getSettings()
      .then((settings) => setDeeplKey(settings.deepl_api_key ?? ""))
      .catch((cause) => setMessage(String(cause)));

    const unsubscribe = onStatus((event) => {
      setStatus(event.status);
      setMessage(event.message ?? null);
      if (event.backend) {
        setBackend(event.backend);
      }
    });

    return () => {
      unsubscribe.then((cleanup) => cleanup());
    };
  }, []);

  const running = status === "running" || status === "starting";

  async function toggle() {
    try {
      if (running) {
        await tauri.stopCapture();
      } else {
        const result = await tauri.startCapture(selected);
        if (result.backend) {
          setBackend(result.backend);
        }
      }
    } catch (cause) {
      setMessage(String(cause));
    }
  }

  async function saveDeeplKey() {
    setSavingKey(true);
    setDeeplStatus(null);

    try {
      await tauri.setDeeplKey(deeplKey);
      setDeeplStatus(
        deeplKey.trim()
          ? "DeepL key saved to %APPDATA%\\SubEcho\\settings.json"
          : "DeepL key cleared",
      );
    } catch (cause) {
      const nextMessage = String(cause);
      setDeeplStatus(nextMessage);
      setMessage(nextMessage);
    } finally {
      setSavingKey(false);
    }
  }

  return (
    <div className="flex h-full w-full flex-col">
      <div
        data-tauri-drag-region
        className="flex h-9 items-center justify-between border-b border-ink-divider/50 px-4 select-none"
      >
        <span className="text-sm font-medium text-ink-secondary">SubEcho</span>
        <div className="flex items-center gap-1">
          <TitleBarButtons />
        </div>
      </div>

      <div className="flex flex-1 flex-col gap-6 overflow-auto p-6">
        <header className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-accent/90 shadow-accent">
              <Waves className="h-5 w-5 text-white" />
            </div>
            <div>
              <h1 className="text-lg font-semibold tracking-tight">SubEcho</h1>
              <p className="text-xs text-ink-muted">
                Real-time captions and translation workspace
              </p>
            </div>
          </div>
          <button className="btn-ghost" title="Settings" aria-label="Settings">
            <SettingsIcon className="h-4 w-4" />
          </button>
        </header>

        <section className="glass-panel flex flex-col gap-4 p-5">
        <div className="flex items-center gap-2 text-sm text-ink-secondary">
          <Mic className="h-4 w-4" />
          System Audio Source
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <select
            value={selected ?? ""}
            onChange={(event) => setSelected(event.target.value || undefined)}
            disabled={running}
            className={cn(
              "min-w-[260px] flex-1 rounded-lg border border-ink-divider bg-bg-glass px-3 py-2 text-sm text-ink-primary",
              "focus:outline-none focus:ring-2 focus:ring-accent/60",
              "disabled:opacity-60",
            )}
          >
            {devices.length === 0 && <option value="">(No output devices detected)</option>}
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
                {device.is_default ? "  - Default" : ""}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={toggle}
            className={cn(
              "btn-primary min-w-[120px] justify-center",
              running && "bg-red-500 hover:bg-red-400",
            )}
          >
            {running ? (
              <>
                <Square className="h-4 w-4" />
                Stop
              </>
            ) : (
              <>
                <Play className="h-4 w-4" />
                Start
              </>
            )}
          </button>
        </div>
        <div className="flex flex-wrap items-center gap-3 text-xs">
          <StatusPill status={status} message={message} />
          <BackendBadge backend={backend} model={model} />
        </div>
        </section>

        {!model?.installed && <ModelNotice model={model} />}

        <section className="glass-panel flex flex-col gap-4 p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-medium text-ink-primary">Translation Settings</h2>
            <p className="mt-1 text-xs text-ink-secondary">
              Add a DeepL Free API key for real translation. If left empty, the app will
              keep using the local stub translation.
            </p>
          </div>
          <span className="text-[11px] font-mono text-ink-muted">
            %APPDATA%\SubEcho\settings.json
          </span>
        </div>
        <div className="flex flex-col gap-3">
          <input
            type="password"
            value={deeplKey}
            onChange={(event) => setDeeplKey(event.target.value)}
            placeholder="Enter DeepL Free API key"
            autoComplete="off"
            className={cn(
              "w-full rounded-lg border border-ink-divider bg-bg-glass px-3 py-2 text-sm text-ink-primary",
              "focus:outline-none focus:ring-2 focus:ring-accent/60",
            )}
          />
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={saveDeeplKey}
              disabled={savingKey}
              className="btn-primary min-w-[120px] justify-center"
            >
              {savingKey ? "Saving..." : "Save Key"}
            </button>
            <span className="text-xs text-ink-muted">
              {deeplStatus ?? "Saved keys apply to newly emitted subtitles."}
            </span>
          </div>
        </div>
        </section>

        <Timeline />

        <section className="glass-panel overflow-hidden">
        <button
          type="button"
          onClick={() => setWordBookOpen((prev) => !prev)}
          className="flex w-full items-center justify-between gap-3 px-5 py-4 text-left transition hover:bg-bg-glass/30"
        >
          <span className="flex items-center gap-2 text-sm font-medium text-ink-primary">
            <BookOpen className="h-4 w-4 text-accent" />
            生词本 ({vocabCount})
          </span>
          <ChevronDown
            className={cn(
              "h-4 w-4 text-ink-muted transition-transform",
              wordBookOpen && "rotate-180",
            )}
          />
        </button>

        <div className={cn(!wordBookOpen && "hidden")}>
          <WordBook onCountChange={setVocabCount} />
        </div>
        </section>
      </div>
    </div>
  );
}

function StatusPill({
  status,
  message,
}: {
  status: PipelineStatus;
  message: string | null;
}) {
  const config: Record<PipelineStatus, { color: string; label: string }> = {
    idle: { color: "bg-ink-muted", label: "Idle" },
    starting: { color: "bg-amber-400", label: "Starting" },
    running: { color: "bg-emerald-400", label: "Running" },
    stopping: { color: "bg-amber-400", label: "Stopping" },
    error: { color: "bg-red-500", label: "Error" },
  };
  const current = config[status];

  return (
    <div className="flex items-center gap-2 text-ink-secondary">
      <span className={cn("h-2 w-2 rounded-full", current.color)} />
      <span>{current.label}</span>
      {message && <span className="text-ink-muted">- {message}</span>}
    </div>
  );
}

function BackendBadge({
  backend,
  model,
}: {
  backend: string | null;
  model: ModelProbe | null;
}) {
  const label = backend ?? (model?.installed ? `Local - ${model.label}` : "Stub");

  return (
    <div className="flex items-center gap-1.5 text-ink-muted">
      <Cpu className="h-3 w-3" />
      ASR: {label}
    </div>
  );
}

function ModelNotice({ model }: { model: ModelProbe | null }) {
  const [copyState, setCopyState] = useState<"idle" | "copied" | "error">("idle");

  async function copyCommand() {
    try {
      await navigator.clipboard.writeText(MODEL_INSTALL_COMMAND);
      setCopyState("copied");
      window.setTimeout(() => setCopyState("idle"), 2000);
    } catch {
      setCopyState("error");
    }
  }

  return (
    <section className="glass-panel border-amber-400/30 p-5">
      <h2 className="mb-2 text-sm font-medium text-amber-300">Whisper model not found</h2>
      <p className="text-xs leading-relaxed text-ink-secondary">
        The app is currently using stub mode, which only shows placeholder subtitle
        activity. Run the PowerShell command below from the project root to download
        <code className="font-mono text-ink-primary"> ggml-base.en.bin </code>
        into
        <code className="font-mono text-ink-primary"> %APPDATA%\\SubEcho\\models\\ </code>.
      </p>
      <div className="mt-3 overflow-hidden rounded-xl border border-ink-divider bg-bg-glass/80">
        <div className="flex items-center justify-between gap-3 border-b border-ink-divider px-3 py-2">
          <span className="text-[11px] uppercase tracking-[0.18em] text-ink-muted">
            PowerShell
          </span>
          <button type="button" onClick={copyCommand} className="btn-ghost px-2 py-1 text-[11px]">
            {copyState === "copied"
              ? "Copied"
              : copyState === "error"
                ? "Copy failed"
                : "Copy command"}
          </button>
        </div>
        <code className="block break-all px-3 py-3 font-mono text-[11px] leading-relaxed text-ink-primary">
          {MODEL_INSTALL_COMMAND}
        </code>
      </div>
      <p className="mt-3 text-xs text-ink-secondary">
        You can also place any
        <code className="font-mono text-ink-primary"> ggml-*.bin </code>
        file into one of the search paths below:
      </p>
      <ul className="mt-2 space-y-0.5 text-[11px] font-mono text-ink-muted">
        {(model?.searched ?? []).slice(0, 4).map((path) => (
          <li key={path} className="truncate">
            - {path}
          </li>
        ))}
      </ul>
      <p className="mt-3 text-xs text-ink-secondary">
        Manual download is also available from:
        <span className="ml-1 break-all text-accent">
          https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin
        </span>
      </p>
    </section>
  );
}
