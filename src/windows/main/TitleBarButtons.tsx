import { getCurrentWindow } from "@tauri-apps/api/window";

const appWindow = getCurrentWindow();

export function TitleBarButtons() {
  return (
    <>
      <TitleBarButton
        label="Minimize"
        text={"\u2212"}
        onClick={() => {
          void appWindow.minimize();
        }}
      />
      <TitleBarButton
        label="Maximize"
        text={"\u25a1"}
        onClick={() => {
          void appWindow.toggleMaximize();
        }}
      />
      <TitleBarButton
        label="Close"
        text={"\u2715"}
        danger
        onClick={() => {
          void appWindow.close();
        }}
      />
    </>
  );
}

function TitleBarButton({
  label,
  text,
  danger,
  onClick,
}: {
  label: string;
  text: string;
  danger?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={`flex h-7 w-7 items-center justify-center rounded text-sm transition ${
        danger ? "hover:bg-red-500/70 hover:text-white" : "hover:bg-bg-glass"
      }`}
    >
      {text}
    </button>
  );
}
