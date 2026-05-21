# Context-Aware Translation Engine Design

## Goal

Fill `SubtitleEvent.translated` with Chinese text using a context-aware DeepL Free translation pipeline that improves quality over sentence-by-sentence translation while keeping ASR and original subtitle display non-blocking.

## Scope

This phase adds:

- A new backend translation module under `src-tauri/src/translate/`
- DeepL Free API integration using a blocking HTTP client on a dedicated worker thread
- Context tracking for the last three translated sentence pairs
- DeepL API key persistence at `%APPDATA%\SubEcho\settings.json`
- A Tauri command to save the DeepL key
- Main window settings UI for entering and saving the DeepL key
- Overlay subscription logic to merge translated updates by subtitle `id`

This phase does not add:

- Partial-subtitle translation
- Async runtime integration
- Multiple external translation providers
- Rich settings management beyond the DeepL key

## Confirmed Behavioral Boundaries

- Only `SubtitleEvent { is_final: true }` enters the translation pipeline.
- The ASR pipeline continues emitting the original subtitle immediately with `translated = None`.
- Translation runs on a separate thread and never blocks ASR or original subtitle emission.
- If the translation queue is full, the event is dropped for translation instead of blocking the emit thread.
- If DeepL is unavailable or misconfigured, the app falls back to a local stub result and continues showing subtitles.
- Only successful DeepL translations are added to the rolling context history. Stub fallback text must not pollute context.

## Current System Constraints

The existing backend is built around `crossbeam_channel` and `std::thread`:

- ASR emits `SubtitleEvent`
- `pipeline.rs` forwards those events to the frontend through `subtitle:update`
- There is no application-owned Tokio runtime in the pipeline

The frontend overlay already renders `translated` when present, but currently only subscribes to `subtitle:update`.

## Architecture

### High-Level Flow

```text
ASR worker
  -> SubtitleEvent { id, source, translated: None, is_final: true }
  -> emit worker
       -> emit "subtitle:update" immediately
       -> try_send(event.clone()) into translation queue when is_final == true
  -> translation worker
       -> build context from last 3 successful sentence pairs
       -> translate with DeepL Free when key exists
       -> fallback to local stub when key is missing or translation fails
       -> emit "subtitle:translated" with the same id and translated text
```

### Why This Shape

- Original subtitles remain low-latency.
- Translation latency is isolated to its own worker.
- The translation context is naturally serialized by a single consumer thread.
- Failure handling stays local to translation and never back-propagates into ASR.

## Backend Module Layout

### `src-tauri/src/translate/mod.rs`

Responsibility:

- Define `TranslatorConfig`
- Define the `Translator` trait
- Expose translator construction helpers

Planned API:

- `enum TranslatorConfig`
  - `DeepLFree { api_key: String }`
  - `LocalStub`
- `trait Translator`
  - `fn translate(&self, source: &str, context: &TranslationContext) -> anyhow::Result<String>`

This module remains small and acts as the entry point for `translate`.

### `src-tauri/src/translate/context.rs`

Responsibility:

- Store the last three successful source/translation pairs
- Build the `context` string sent to DeepL

Planned types:

- `struct SentencePair { source: String, translated: String }`
- `struct TranslationContext { history: VecDeque<SentencePair> }`

Rules:

- Maximum history length: 3
- Oldest pair is evicted first
- Only successful DeepL results are pushed into history
- Context formatting uses the product requirement:
  - previous English source
  - previous Chinese translation
  - repeated for up to three sentence pairs in order

This formatting logic is isolated here so it can be changed later without touching the worker or client.

### `src-tauri/src/translate/deepl.rs`

Responsibility:

- Implement a blocking DeepL Free client using `reqwest::blocking::Client`
- Serialize requests and parse responses

Request shape:

- Endpoint: `https://api-free.deepl.com/v2/translate`
- Authorization header: `DeepL-Auth-Key <key>`
- JSON body fields:
  - `text: [source]`
  - `source_lang: "EN"`
  - `target_lang: "ZH"`
  - `context: <context string>`

Response handling:

- On success, return the translated text
- On any HTTP or parse failure, return an error to the caller

### `src-tauri/src/translate/local.rs`

Responsibility:

- Provide a non-blocking local fallback translator

Behavior:

- Returns the fixed string `"[翻译中...]"` immediately
- Never mutates translation history

## Settings Persistence

### New File: `src-tauri/src/settings.rs`

This file is required even though it is outside `translate/`, because translation configuration persistence is application state, not translator logic.

Responsibility:

- Read and write `%APPDATA%\SubEcho\settings.json`
- Provide a small in-memory settings model

Planned type:

- `struct AppSettings { deepl_api_key: Option<String> }`

Rules:

- Missing file returns default settings
- Empty or whitespace-only key is persisted as `None`
- Parent directory `%APPDATA%\SubEcho\` is created automatically
- The file format stays minimal and forward-compatible

Example persisted JSON:

```json
{
  "deepl_api_key": "your-key"
}
```

## Tauri Commands and App State

### `AppState`

Add:

- `settings: Arc<Mutex<AppSettings>>`

Startup behavior:

- Load settings once during app startup
- Keep the latest value in memory

### New Command

- `set_deepl_key(key: String) -> Result<(), String>`

Behavior:

- `trim()` incoming value
- Empty string clears the saved key
- Persist to `%APPDATA%\SubEcho\settings.json`
- Update `AppState.settings` immediately

No additional settings command is required for P1-A. The main window may keep the password input empty after startup and only use it as a write path.

## Pipeline Integration

### `pipeline.rs`

Add:

- `translate_tx/translate_rx = bounded::<SubtitleEvent>(32)`
- `translate_join: Option<JoinHandle<()>>` on `PipelineHandle`

### Emit Worker Behavior

For each incoming subtitle event:

1. Always emit `subtitle:update` immediately
2. If `event.is_final`:
   - call `translate_tx.try_send(event.clone())`
   - on failure, log `warn` and continue
3. If `event.is_final == false`:
   - do not enqueue for translation

This preserves the user-confirmed boundary:

```rust
if event.is_final {
    // send to translation queue
} else {
    // emit only
}
```

### Translation Worker Behavior

Single-threaded worker loop:

1. Receive a final subtitle event from `translate_rx`
2. Read the latest `deepl_api_key` from shared settings
3. Choose translator:
   - key present -> `DeepLFree`
   - key missing -> `LocalStub`
4. Translate using current `TranslationContext`
5. If DeepL succeeds:
   - push `(source, translated)` into context history
   - emit `subtitle:translated`
6. If DeepL fails:
   - log `warn`
   - fall back to `LocalStub`
   - emit `subtitle:translated`
   - do not update context history

The worker uses `recv_timeout` plus the existing stop flag to match the current thread model.

### Shutdown

`PipelineHandle::stop()` joins:

- capture
- ASR worker
- emit worker
- translation worker

No extra async shutdown protocol is introduced.

## Event Protocol

### `subtitle:update`

Existing payload type remains `SubtitleEvent`.

For final subtitles emitted from ASR:

- `id`: stable event id
- `source`: original English subtitle
- `translated`: `None`
- `is_final`: `true`

### `subtitle:translated`

Payload also uses `SubtitleEvent` to avoid adding a second event DTO.

Fields:

- `id`: same as the original subtitle
- `source`: same original English text
- `translated`: translated Chinese text
- `is_final`: `true`

Reusing `SubtitleEvent` keeps the frontend type surface small and compatible.

## Frontend Changes

### `src/lib/tauri.ts`

Add:

- `tauri.setDeeplKey(key: string)`
- `onTranslatedSubtitle(cb)`

Existing `SubtitleEvent` type remains sufficient.

### `src/windows/main/MainApp.tsx`

Add a settings section containing:

- DeepL API key password input
- Save button
- Lightweight save status message

Behavior:

- User enters key manually
- Clicking save calls `set_deepl_key`
- Success and failure are surfaced in the current message area or a local status label

No preloading of the saved key is required for P1-A.

### `src/windows/overlay/OverlayApp.tsx`

Minimal logic change only:

- Keep current `subtitle:update` subscription
- Add `subtitle:translated` subscription
- Merge translated updates into `current` and `previous` by matching `id`

Rendering logic remains unchanged because `SubtitleBlock` already conditionally displays `translated`.

## Error Handling

- Missing API key:
  - no crash
  - emit stub translation result
- DeepL timeout/network/server error:
  - log warning
  - emit stub translation result
- Queue full:
  - log warning
  - drop translation request
  - original subtitle still shows normally
- Settings file read failure on startup:
  - log warning
  - continue with empty settings
- Settings file write failure on save:
  - return Tauri command error
  - keep previous in-memory value unchanged

## Test Strategy

### `translate/context.rs`

- keeps only the latest three sentence pairs
- preserves order from oldest to newest
- builds context string in the required source+translation format

### `settings.rs`

- default settings when file is missing
- empty input clears `deepl_api_key`
- Windows settings path resolves to `%APPDATA%\SubEcho\settings.json`

### `translate/mod.rs` or translator selection tests

- chooses DeepL when key exists
- chooses local stub when key is absent
- falls back to local stub when DeepL returns an error

### `pipeline.rs`

- final events are offered to the translation queue
- non-final events are not queued
- queue-full path does not block emission

### Frontend

If a frontend test harness is added later, cover:

- save button command invocation
- overlay merge behavior for `subtitle:translated`

## Implementation Notes

- Add `reqwest = { version = "0.12", features = ["blocking", "json"] }` to `src-tauri/Cargo.toml`
- Keep the current `crossbeam_channel + std::thread` model
- Avoid introducing Tokio worker infrastructure for this phase
- Keep translation worker logic serial to preserve context order and avoid locks inside `TranslationContext`

## Risks and Accepted Tradeoffs

- Stub fallback text is user-visible when translation fails, but this is preferred over dropping the translated line silently
- The translation queue may drop items under sustained load, but this is preferred over blocking subtitle emission
- The first translated lines will have limited context, which is acceptable because the history warms up naturally
- The required source+translation context format may not be optimal for DeepL in every case, but it is isolated and easy to revise later

## Spec Self-Review

- No placeholders remain
- Module responsibilities are explicit
- The event flow matches the approved “emit immediately, translate asynchronously” design
- Non-final subtitle behavior is explicitly constrained
- Required additions outside `translate/` are called out instead of being hidden inside unrelated files
