import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onSubtitle, onTranslatedSubtitle, tauri, type SubtitleEvent } from "@/lib/tauri";
import { useDictLookup } from "@/hooks/useDictLookup";
import { WordPopover } from "./WordPopover";

interface LiveLine extends SubtitleEvent {}

const overlayWindow = getCurrentWindow();
const FONT_SIZE_STEPS = [20, 24, 28, 32] as const;
const OPACITY_STEPS = [50, 75, 90] as const;

type OverlayFontSize = (typeof FONT_SIZE_STEPS)[number];
type OverlayOpacity = (typeof OPACITY_STEPS)[number];

export function OverlayApp() {
  const [current, setCurrent] = useState<LiveLine | null>(null);
  const [previous, setPrevious] = useState<LiveLine | null>(null);
  const [popoverExample, setPopoverExample] = useState<{
    source?: string;
    translated?: string | null;
  } | null>(null);
  const [showControls, setShowControls] = useState(false);
  const [hovering, setHovering] = useState(false);
  const [fontSize, setFontSize] = useState<OverlayFontSize>(24);
  const [overlayOpacity, setOverlayOpacity] = useState<OverlayOpacity>(90);
  const fadeTimer = useRef<number | null>(null);
  const currentRef = useRef<LiveLine | null>(null);
  const { entry: dictEntry, loading, anchorWord, lookup, clear } = useDictLookup();

  useEffect(() => {
    tauri
      .getSettings()
      .then((settings) => {
        setFontSize(normalizeFontSize(settings.subtitle_font_size));
        setOverlayOpacity(normalizeOpacity(settings.overlay_opacity));
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    const subtitleUn = onSubtitle((evt) => {
      if (evt.is_final) {
        setPrevious(currentRef.current);
        currentRef.current = evt;
        setCurrent(evt);
        if (fadeTimer.current) {
          window.clearTimeout(fadeTimer.current);
        }
        fadeTimer.current = window.setTimeout(() => {
          setPrevious(null);
        }, clampStay(evt.source.length));
      } else {
        setCurrent((prev) => {
          const next =
            prev && prev.id === evt.id
              ? { ...prev, source: evt.source, translated: evt.translated }
              : evt;
          currentRef.current = next;
          return next;
        });
      }
    });
    const translatedUn = onTranslatedSubtitle((evt) => {
      setCurrent((prev) => {
        const next =
          prev && prev.id === evt.id
            ? { ...prev, translated: evt.translated }
            : prev;
        currentRef.current = next;
        return next;
      });
      setPrevious((prev) =>
        prev && prev.id === evt.id
          ? { ...prev, translated: evt.translated }
          : prev,
      );
    });

    return () => {
      subtitleUn.then((fn) => fn());
      translatedUn.then((fn) => fn());
      if (fadeTimer.current) {
        window.clearTimeout(fadeTimer.current);
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (dictEntry) {
      setShowControls(true);
      overlayWindow.setIgnoreCursorEvents(false).catch(() => {});
      return;
    }

    if (!hovering) {
      setShowControls(false);
      overlayWindow.setIgnoreCursorEvents(true).catch(() => {});
    }
  }, [dictEntry, hovering]);

  function handleMouseEnter() {
    setHovering(true);
    setShowControls(true);
    overlayWindow.setIgnoreCursorEvents(false).catch(() => {});
  }

  function handleMouseLeave() {
    setHovering(false);
    if (!dictEntry) {
      setShowControls(false);
      overlayWindow.setIgnoreCursorEvents(true).catch(() => {});
    }
  }

  function closePopover() {
    setPopoverExample(null);
    clear();
  }

  function handleWordClick(word: string, line: LiveLine) {
    setPopoverExample({
      source: line.source,
      translated: line.translated ?? null,
    });
    lookup(word);
  }

  function adjustFontSize(direction: -1 | 1) {
    const currentIndex = FONT_SIZE_STEPS.indexOf(fontSize);
    const nextIndex = Math.max(
      0,
      Math.min(FONT_SIZE_STEPS.length - 1, currentIndex + direction),
    );
    const nextSize = FONT_SIZE_STEPS[nextIndex];

    if (nextSize === fontSize) {
      return;
    }

    setFontSize(nextSize);
    tauri.setSubtitleFontSize(nextSize).catch(() => {});
  }

  function cycleOpacity() {
    const currentIndex = OPACITY_STEPS.indexOf(overlayOpacity);
    const nextOpacity = OPACITY_STEPS[(currentIndex + 1) % OPACITY_STEPS.length];

    setOverlayOpacity(nextOpacity);
    tauri.setOverlayOpacity(nextOpacity).catch(() => {});
  }

  return (
    <div
      className="relative flex h-full w-full items-end justify-center p-4"
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onMouseDown={(event) => {
        if (event.button === 0 && event.target === event.currentTarget) {
          void overlayWindow.startDragging();
        }
      }}
    >
      <div className="relative w-full max-w-4xl">
        {dictEntry && (
          <div className="pointer-events-auto absolute bottom-[calc(100%+8px)] left-1/2 z-20 -translate-x-1/2">
            <WordPopover
              entry={dictEntry}
              loading={loading}
              onClose={closePopover}
              exampleSource={popoverExample?.source}
              exampleTranslated={popoverExample?.translated}
            />
          </div>
        )}

        <div
          className="absolute top-2 right-3 z-10 flex items-center gap-1 pointer-events-auto opacity-0 transition-opacity duration-200"
          style={{ opacity: showControls ? 1 : 0 }}
        >
          <button
            type="button"
            onClick={() => adjustFontSize(-1)}
            className="btn-ghost p-1 text-xs"
          >
            A-
          </button>
          <button
            type="button"
            onClick={() => adjustFontSize(1)}
            className="btn-ghost p-1 text-xs"
          >
            A+
          </button>
          <button type="button" onClick={cycleOpacity} className="btn-ghost p-1 text-xs">
            {"\u25d1"}
          </button>
          <button
            type="button"
            onClick={() => {
              void overlayWindow.hide();
            }}
            className="btn-ghost p-1 text-xs"
          >
            {"\u2715"}
          </button>
        </div>

        <div
          className="glass-panel flex w-full flex-col gap-3 px-6 py-5"
          style={{ opacity: opacityToCss(overlayOpacity) }}
        >
          <AnimatePresence mode="popLayout">
            {previous && (
              <motion.div
                key={`prev-${previous.id}`}
                initial={{ opacity: 1 }}
                animate={{ opacity: 0.45 }}
                exit={{ opacity: 0, y: -6 }}
                transition={{ duration: 0.3 }}
              >
                <SubtitleBlock
                  line={previous}
                  dim
                  fontSize={fontSize}
                  anchorWord={anchorWord}
                  onWordClick={handleWordClick}
                />
              </motion.div>
            )}
            {current && (
              <motion.div
                key={`cur-${current.id}`}
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.24, ease: [0.2, 0.7, 0.2, 1] }}
              >
                <SubtitleBlock
                  line={current}
                  fontSize={fontSize}
                  anchorWord={anchorWord}
                  onWordClick={handleWordClick}
                />
              </motion.div>
            )}
            {!current && !previous && (
              <motion.div
                key="empty"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                className="py-6 text-center text-sm text-ink-muted"
              >
                {"\u7b49\u5f85\u97f3\u9891\u4e2d..."}
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </div>
    </div>
  );
}

function SubtitleBlock({
  line,
  dim,
  fontSize,
  anchorWord,
  onWordClick,
}: {
  line: LiveLine;
  dim?: boolean;
  fontSize: OverlayFontSize;
  anchorWord: string | null;
  onWordClick: (word: string, line: LiveLine) => void;
}) {
  return (
    <div className={dim ? "opacity-60" : ""}>
      <p
        className={`${fontSizeToClass(fontSize)} font-medium leading-snug tracking-tight text-ink-primary`}
      >
        {tokenizeSubtitle(line.source).map((token, index) => {
          if (!isClickableWord(token)) {
            return <span key={`${line.id}-${index}`}>{token}</span>;
          }

          const normalized = token.toLowerCase();
          const isActive = anchorWord === normalized;

          return (
            <span
              key={`${line.id}-${index}`}
              role="button"
              tabIndex={0}
              className={
                isActive
                  ? "cursor-pointer text-accent underline"
                  : "cursor-pointer hover:text-accent hover:underline"
              }
              onClick={() => onWordClick(normalized, line)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  onWordClick(normalized, line);
                }
              }}
            >
              {token}
            </span>
          );
        })}
      </p>
      {line.translated && (
        <p className="mt-1 text-base leading-relaxed text-ink-secondary">{line.translated}</p>
      )}
    </div>
  );
}

function tokenizeSubtitle(source: string): string[] {
  return source
    .split(/(\s+|[,.!?;:"'()\[\]\u2014\u2013])/)
    .filter((token) => token.length > 0);
}

function isClickableWord(token: string): boolean {
  return /^[a-zA-Z]+$/.test(token);
}

function clampStay(len: number): number {
  const base = 2500;
  const perChar = 55;
  return Math.max(2500, Math.min(8000, base + len * perChar));
}

function normalizeFontSize(value: number | null | undefined): OverlayFontSize {
  return FONT_SIZE_STEPS.includes(value as OverlayFontSize)
    ? (value as OverlayFontSize)
    : 24;
}

function normalizeOpacity(value: number | null | undefined): OverlayOpacity {
  return OPACITY_STEPS.includes(value as OverlayOpacity)
    ? (value as OverlayOpacity)
    : 90;
}

function fontSizeToClass(fontSize: OverlayFontSize): string {
  switch (fontSize) {
    case 20:
      return "text-xl";
    case 24:
      return "text-2xl";
    case 28:
      return "text-3xl";
    case 32:
      return "text-4xl";
    default:
      return "text-2xl";
  }
}

function opacityToCss(opacity: OverlayOpacity): number {
  switch (opacity) {
    case 50:
      return 0.5;
    case 75:
      return 0.75;
    case 90:
      return 0.9;
    default:
      return 0.9;
  }
}
