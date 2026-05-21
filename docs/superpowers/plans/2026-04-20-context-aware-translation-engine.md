# Context-Aware Translation Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a non-blocking, context-aware translation pipeline that fills `SubtitleEvent.translated` with Chinese text via DeepL Free, falls back safely, and lets users save their DeepL API key from the main window.

**Architecture:** Keep the existing `crossbeam_channel + std::thread` pipeline intact. ASR continues to emit original subtitles immediately; a new single-threaded translation worker consumes only `is_final` events, maintains rolling translation context, and emits translated updates by the same subtitle `id`. App settings are persisted separately in `%APPDATA%\SubEcho\settings.json` and injected into the pipeline as shared state.

**Tech Stack:** Rust, Tauri 2, `crossbeam-channel`, `reqwest` blocking client, `serde`, React, TypeScript, Vite

---

### File Map

**Create:**

- `src-tauri/src/settings.rs` — app settings persistence and `%APPDATA%\SubEcho\settings.json` helpers
- `src-tauri/src/translate/mod.rs` — `Translator`, `TranslatorConfig`, translator selection
- `src-tauri/src/translate/context.rs` — `SentencePair`, `TranslationContext`, prompt truncation
- `src-tauri/src/translate/deepl.rs` — DeepL Free blocking client and response parsing
- `src-tauri/src/translate/local.rs` — stub fallback translator

**Modify:**

- `src-tauri/Cargo.toml:15-40` — add `reqwest` dependency
- `src-tauri/src/lib.rs:1-150` — load settings, expose `set_deepl_key`, pass settings into pipeline, register command
- `src-tauri/src/pipeline.rs:1-77` — add translation queue, worker thread, translated event emission
- `src/lib/tauri.ts:1-48` — add `setDeeplKey` and `onTranslatedSubtitle`
- `src/windows/main/MainApp.tsx:1-230` — add DeepL key input + save button
- `src/windows/overlay/OverlayApp.tsx:1-98` — subscribe to translated updates and merge by `id`

**Test In:**

- `src-tauri/src/settings.rs`
- `src-tauri/src/translate/context.rs`
- `src-tauri/src/translate/mod.rs`
- `src-tauri/src/pipeline.rs`

**Environment Note:**

- This workspace is not a git repository, so commit steps are not executable here. Replace commit checkpoints with verification checkpoints.

### Task 1: Settings Persistence and Translation Context

**Files:**

- Create: `src-tauri/src/settings.rs`
- Create: `src-tauri/src/translate/context.rs`
- Modify: `src-tauri/src/lib.rs:1-16`
- Test: `src-tauri/src/settings.rs`
- Test: `src-tauri/src/translate/context.rs`

- [ ] **Step 1: Write the failing tests for settings path, empty-key clearing, context retention, and prompt truncation**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_settings_path_uses_appdata_subecho_settings_json() {
        let base = std::path::PathBuf::from(r"C:\Users\alice\AppData\Roaming");
        assert_eq!(
            settings_path_from_base(base.clone()),
            base.join("SubEcho").join("settings.json")
        );
    }

    #[test]
    fn normalize_key_turns_blank_input_into_none() {
        assert_eq!(normalize_deepl_key("   "), None);
        assert_eq!(normalize_deepl_key(" key "), Some("key".to_string()));
    }

    #[test]
    fn context_keeps_only_last_three_pairs() {
        let mut ctx = TranslationContext::default();
        ctx.push_success("one", "一");
        ctx.push_success("two", "二");
        ctx.push_success("three", "三");
        ctx.push_success("four", "四");

        let items = ctx.history_snapshot();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].source, "two");
        assert_eq!(items[2].translated, "四");
    }

    #[test]
    fn context_prompt_is_capped_at_1000_chars() {
        let mut ctx = TranslationContext::default();
        let long = "a".repeat(700);
        ctx.push_success(&long, &long);
        ctx.push_success(&long, &long);

        let prompt = ctx.build_context_prompt();
        assert!(prompt.len() <= 1000);
    }
}
```

- [ ] **Step 2: Run the targeted Rust tests to verify they fail for the expected missing symbols**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test settings::tests::windows_settings_path_uses_appdata_subecho_settings_json translate::context::tests::context_keeps_only_last_three_pairs --lib"`

Expected: FAIL with missing `settings_path_from_base`, `normalize_deepl_key`, or `TranslationContext`

- [ ] **Step 3: Implement minimal settings persistence and translation context**

```rust
// src-tauri/src/settings.rs
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppSettings {
    pub deepl_api_key: Option<String>,
}

pub fn normalize_deepl_key(input: &str) -> Option<String> {
    let trimmed = input.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn settings_path_from_base(base: PathBuf) -> PathBuf {
    base.join("SubEcho").join("settings.json")
}
```

```rust
// src-tauri/src/translate/context.rs
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentencePair {
    pub source: String,
    pub translated: String,
}

#[derive(Debug, Clone, Default)]
pub struct TranslationContext {
    history: VecDeque<SentencePair>,
}

impl TranslationContext {
    pub fn push_success(&mut self, source: &str, translated: &str) {
        self.history.push_back(SentencePair {
            source: source.to_string(),
            translated: translated.to_string(),
        });
        while self.history.len() > 3 {
            self.history.pop_front();
        }
    }
}
```

- [ ] **Step 4: Re-run the targeted Rust tests to verify they pass**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test settings::tests::windows_settings_path_uses_appdata_subecho_settings_json translate::context::tests::context_keeps_only_last_three_pairs --lib"`

Expected: PASS for the new tests

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: `Finished 'dev' profile` with no compile errors from `settings` or `translate::context`

### Task 2: Translator Abstractions and DeepL Client

**Files:**

- Modify: `src-tauri/Cargo.toml:15-40`
- Create: `src-tauri/src/translate/mod.rs`
- Create: `src-tauri/src/translate/deepl.rs`
- Create: `src-tauri/src/translate/local.rs`
- Test: `src-tauri/src/translate/mod.rs`

- [ ] **Step 1: Write the failing tests for translator selection and fallback**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translator_config_uses_stub_when_key_is_missing() {
        let cfg = TranslatorConfig::from_key(None);
        assert!(matches!(cfg, TranslatorConfig::LocalStub));
    }

    #[test]
    fn translator_config_uses_deepl_when_key_exists() {
        let cfg = TranslatorConfig::from_key(Some("key".into()));
        assert!(matches!(cfg, TranslatorConfig::DeepLFree { .. }));
    }
}
```

- [ ] **Step 2: Run the targeted translator tests to verify they fail**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test translate::tests::translator_config_uses_stub_when_key_is_missing --lib"`

Expected: FAIL with missing `TranslatorConfig::from_key` or missing `translate` module exports

- [ ] **Step 3: Implement the translator trait, DeepL client, and local fallback**

```rust
pub enum TranslatorConfig {
    DeepLFree { api_key: String },
    LocalStub,
}

pub trait Translator: Send {
    fn translate(&self, source: &str, context: &TranslationContext) -> anyhow::Result<String>;
}

impl TranslatorConfig {
    pub fn from_key(key: Option<String>) -> Self {
        match key {
            Some(api_key) => Self::DeepLFree { api_key },
            None => Self::LocalStub,
        }
    }
}
```

```rust
pub struct LocalTranslator;

impl Translator for LocalTranslator {
    fn translate(&self, _source: &str, _context: &TranslationContext) -> anyhow::Result<String> {
        Ok("[翻译中...]".to_string())
    }
}
```

```rust
pub struct DeepLTranslator {
    client: reqwest::blocking::Client,
    api_key: String,
}
```

- [ ] **Step 4: Re-run the targeted translator tests**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test translate::tests::translator_config_uses_stub_when_key_is_missing translate::tests::translator_config_uses_deepl_when_key_exists --lib"`

Expected: PASS for the translator selection tests

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: `reqwest` compiles cleanly and the crate still checks

### Task 3: Pipeline Translation Worker and Tauri Commands

**Files:**

- Modify: `src-tauri/src/lib.rs:1-150`
- Modify: `src-tauri/src/pipeline.rs:1-77`
- Modify: `src-tauri/src/events.rs:1-25`
- Test: `src-tauri/src/pipeline.rs`

- [ ] **Step 1: Write the failing tests for final-only queueing and non-blocking drop behavior**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::SubtitleEvent;

    #[test]
    fn only_final_events_are_queued_for_translation() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let final_evt = SubtitleEvent {
            id: "1".into(),
            ts_ms: 1,
            source: "hello".into(),
            translated: None,
            is_final: true,
        };
        let partial_evt = SubtitleEvent { is_final: false, ..final_evt.clone() };

        maybe_queue_translation(&tx, &final_evt);
        maybe_queue_translation(&tx, &partial_evt);

        assert_eq!(rx.recv().unwrap().id, "1");
        assert!(rx.try_recv().is_err());
    }
}
```

- [ ] **Step 2: Run the targeted pipeline tests to verify they fail**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test pipeline::tests::only_final_events_are_queued_for_translation --lib"`

Expected: FAIL with missing `maybe_queue_translation` or translation queue helpers

- [ ] **Step 3: Implement command registration, settings injection, and translation worker**

```rust
// src-tauri/src/lib.rs
mod settings;
mod translate;

pub struct AppState {
    pub pipeline: Arc<Mutex<Option<PipelineHandle>>>,
    pub last_backend: Arc<Mutex<Option<String>>>,
    pub settings: Arc<Mutex<settings::AppSettings>>,
}
```

```rust
#[tauri::command]
fn set_deepl_key(key: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut next = state.settings.lock().clone();
    next.deepl_api_key = settings::normalize_deepl_key(&key);
    settings::save(&next).map_err(|e| e.to_string())?;
    *state.settings.lock() = next;
    Ok(())
}
```

```rust
// src-tauri/src/pipeline.rs
pub fn start(
    app: AppHandle,
    device_id: Option<String>,
    settings: Arc<parking_lot::Mutex<crate::settings::AppSettings>>,
) -> Result<PipelineHandle> { /* ... */ }
```

- [ ] **Step 4: Re-run the targeted pipeline tests**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd test pipeline::tests::only_final_events_are_queued_for_translation --lib"`

Expected: PASS and compile success for `set_deepl_key` registration path

- [ ] **Step 5: Verification checkpoint**

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`

Expected: Tauri command list compiles, `pipeline::start` accepts shared settings, and translation worker joins cleanly

### Task 4: Frontend Save UI and Overlay Translation Merge

**Files:**

- Modify: `src/lib/tauri.ts:1-48`
- Modify: `src/windows/main/MainApp.tsx:1-230`
- Modify: `src/windows/overlay/OverlayApp.tsx:1-98`

- [ ] **Step 1: Write the failing frontend behavior by wiring missing APIs first**

```typescript
// Expected usage to make compile fail until implemented
tauri.setDeeplKey(inputValue);
onTranslatedSubtitle((evt) => {
  // merge evt.translated by id
});
```

- [ ] **Step 2: Run the frontend build to verify the missing APIs fail**

Run: `npx vite build`

Expected: FAIL with missing `setDeeplKey` or `onTranslatedSubtitle`

- [ ] **Step 3: Implement the frontend API wrappers, settings form, and overlay merge**

```typescript
export const tauri = {
  // ...
  setDeeplKey: (key: string) => invoke<void>("set_deepl_key", { key }),
};

export function onTranslatedSubtitle(cb: (e: SubtitleEvent) => void): Promise<UnlistenFn> {
  return listen<SubtitleEvent>("subtitle:translated", (e) => cb(e.payload));
}
```

```tsx
const [deeplKey, setDeeplKey] = useState("");

async function saveDeeplKey() {
  await tauri.setDeeplKey(deeplKey);
}
```

```tsx
onTranslatedSubtitle((evt) => {
  setCurrent((prev) => (prev?.id === evt.id ? { ...prev, translated: evt.translated } : prev));
  setPrevious((prev) => (prev?.id === evt.id ? { ...prev, translated: evt.translated } : prev));
});
```

- [ ] **Step 4: Re-run the frontend build**

Run: `npx vite build`

Expected: PASS with the save UI and translated event subscription compiling cleanly

- [ ] **Step 5: Final verification checkpoint**

Run: `npx vite build`
Expected: `✓ built`

Run: `powershell -Command "$env:LIBCLANG_PATH='C:/Program Files/LLVM/bin'; cargo.cmd check"`
Expected: `Finished 'dev' profile`

## Self-Review

- Spec coverage:
  - translation module layout: Tasks 1-2
  - context-aware prompt and truncation: Task 1
  - DeepL blocking client: Task 2
  - independent worker thread and bounded queue drop policy: Task 3
  - `set_deepl_key` persistence and command registration: Task 3
  - frontend key save UI and overlay translated merge: Task 4
- Placeholder scan:
  - No `TODO`, `TBD`, or implied steps remain
- Type consistency:
  - `AppSettings`, `TranslationContext`, `TranslatorConfig`, `set_deepl_key`, and `subtitle:translated` naming is consistent across tasks
