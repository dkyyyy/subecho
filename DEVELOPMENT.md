# SubEcho — 开发文档

> 实时字幕 + 翻译桌面应用，面向外语视频/影视学习场景。
> Windows 优先，Tauri 2.0 + Rust 后端 + React 前端。

---

## 项目结构

```
subecho/
├── src-tauri/src/
│   ├── main.rs          # 入口
│   ├── lib.rs           # Tauri commands + AppState
│   ├── events.rs        # 事件类型 (SubtitleEvent, StatusEvent, ModelProbe)
│   ├── pipeline.rs      # 管线编排：audio → ASR → emit
│   ├── audio.rs         # WASAPI loopback 音频捕获（专用线程）
│   └── asr/
│       ├── mod.rs       # AsrEngine trait + build_engine() + spawn()
│       ├── stub.rs      # 桩引擎（无模型时的占位）
│       ├── whisper.rs   # 真实 ASR：whisper-rs 滑动窗口
│       └── model.rs     # 模型路径解析（%APPDATA%\SubEcho\models\）
├── src/
│   ├── windows/
│   │   ├── main/        # 主控制窗口
│   │   │   ├── entry.tsx
│   │   │   └── MainApp.tsx
│   │   └── overlay/     # 透明置顶字幕悬浮窗
│   │       ├── entry.tsx
│   │       └── OverlayApp.tsx
│   ├── lib/
│   │   ├── tauri.ts     # Tauri invoke/event 封装
│   │   └── utils.ts     # cn(), formatTimestamp()
│   └── styles/globals.css
├── scripts/
│   └── download-model.ps1   # 下载 ggml-base.en.bin 到 %APPDATA%\SubEcho\models\
├── vendor/
│   └── whisper.cpp/         # whisper.cpp 源码（本地，绕过网络下载）
└── dict/                    # 待放 ecdict.db（P2 阶段）
```

---

## 环境与编译

### 必要环境变量（每次 cargo 命令都要带）

```powershell
$env:LIBCLANG_PATH = "C:/Program Files/LLVM/bin"
```

### 常用命令

```powershell
# 前端构建
cd D:\Coding\Agent\subecho
npx vite build

# Rust 类型检查
cd src-tauri
$env:LIBCLANG_PATH="C:/Program Files/LLVM/bin"; cargo.cmd check

# 开发模式（前后端同时启动）
cd D:\Coding\Agent\subecho
$env:LIBCLANG_PATH="C:/Program Files/LLVM/bin"; npx tauri dev

# 下载 Whisper 模型（首次运行前执行）
powershell -ExecutionPolicy Bypass -File ".\scripts\download-model.ps1"
```

### 模型搜索路径（优先级从高到低）

1. 环境变量 `SUBECHO_MODEL_PATH`（完整文件路径）
2. `%APPDATA%\SubEcho\models\ggml-*.bin`（推荐）
3. `<exe目录>\models\ggml-*.bin`
4. `<cwd>\models\ggml-*.bin`

---

## 当前完成状态（Phase 1 ✅）

| 模块 | 状态 | 文件 |
|------|------|------|
| Tauri 2 + React 双窗口脚手架 | ✅ | `tauri.conf.json`, `vite.config.ts` |
| Tailwind 3 + 毛玻璃设计系统 | ✅ | `globals.css`, `tailwind.config.js` |
| WASAPI Loopback 音频捕获 | ✅ | `audio.rs` |
| ASR 桩引擎（无模型时占位） | ✅ | `asr/stub.rs` |
| whisper-rs 真实 ASR 引擎 | ✅ | `asr/whisper.rs` |
| 模型路径解析 + 测试 | ✅ | `asr/model.rs` |
| 管线编排（audio→ASR→event） | ✅ | `pipeline.rs` |
| 主控制面板 UI | ✅ | `MainApp.tsx` |
| 字幕悬浮窗 UI（毛玻璃+动画） | ✅ | `OverlayApp.tsx` |
| 模型下载脚本 | ✅ | `scripts/download-model.ps1` |

---

## 待开发任务（按优先级）

---

### P0 — 端到端验收（立即可做）

**目标**：下载模型，`npx tauri dev` 跑起来，播放英文视频看到真实字幕。

步骤：
1. 执行 `scripts/download-model.ps1` 下载 `ggml-base.en.bin`
2. 运行 `npx tauri dev`（需带 `LIBCLANG_PATH`）
3. 主窗口选择音频设备 → 点"开始" → 播放英文视频 → 悬浮窗出现字幕
4. 验收标准：字幕延迟 < 3s，无崩溃

---

### P1-A — 上下文感知翻译引擎（核心差异化）

**目标**：字幕 `translated` 字段填充中文，翻译质量优于逐句翻译。

需要新建：`src-tauri/src/translate/`

```
translate/
├── mod.rs        # TranslatorConfig enum + Translator trait
├── context.rs    # TranslationContext：维护前3句历史，构造上下文 prompt
├── deepl.rs      # DeepL Free API 客户端（reqwest blocking）
└── local.rs      # 占位 stub，返回 "[翻译中...]"
```

关键设计：
- `TranslationContext` 维护 `VecDeque<SentencePair>`（最多 3 句）
- DeepL 请求带 `context` 字段（前文原文+译文拼接）
- 翻译在独立线程，不阻塞 ASR
- 失败时 fallback 到 stub，不影响字幕显示

Tauri command 新增：
- `set_deepl_key(key: String)` — 持久化到 `%APPDATA%\SubEcho\settings.json`

前端改动：
- `MainApp.tsx` 设置区加 DeepL API Key 输入框（password 类型）+ 保存按钮
- `OverlayApp.tsx` 的 `SubtitleBlock` 已有 `translated` 字段，无需改动

Cargo.toml 新增：
```toml
reqwest = { version = "0.12", features = ["blocking", "json"] }
```

---

### P1-B — 时间线面板 + 会话持久化

**目标**：主窗口实时显示双语时间线，支持导出 SRT/TXT。

需要新建：`src-tauri/src/session/`

```
session/
├── mod.rs       # Session, SessionMeta 类型
├── history.rs   # SQLite 存储（rusqlite）
└── export.rs    # export_srt(), export_txt()
```

数据库表结构：
```sql
CREATE TABLE sessions (id TEXT PRIMARY KEY, started_at INTEGER);
CREATE TABLE entries (
  id TEXT PRIMARY KEY,
  session_id TEXT,
  ts_ms INTEGER,
  source TEXT,
  translated TEXT
);
```

Tauri commands 新增：
- `list_sessions() -> Vec<SessionMeta>`
- `get_session(id) -> Vec<SubtitleEvent>`
- `export_session(id, format) -> String`  // "srt" | "txt"
- `delete_session(id)`

前端新建：`src/windows/main/Timeline.tsx`
- 实时追加字幕条目，自动滚动到底部
- 每条：左侧 `mm:ss` 时间戳 + 右侧原文/译文两行
- 悬停显示 ⭐ 收藏按钮
- 顶部工具栏：搜索框 + 导出下拉（SRT / TXT）

前端新建：`src/hooks/useSession.ts`
- 订阅 `subtitle:update` 追加到本地 state
- 提供 `exportSession(format)` 方法

`capabilities/default.json` 需加：`"dialog:default"`

Cargo.toml 新增：
```toml
rusqlite = { version = "0.32", features = ["bundled"] }
```

---

### P2-A — 点击查词（ECDICT 离线词典）

**目标**：点击 overlay 字幕中任意单词，弹出音标 + 中文释义 + 词频等级。

数据准备：
- 下载 ECDICT SQLite：`https://github.com/skywind3000/ECDICT/releases/download/1.0.28/ecdict-sqlite-28.zip`
- 解压到 `%APPDATA%\SubEcho\ecdict.db`（或 `<exe目录>\dict\ecdict.db`）
- 写 `scripts/download-dict.ps1` 自动化这一步

需要新建：`src-tauri/src/dict/`

```
dict/
├── mod.rs
└── ecdict.rs   # rusqlite 查询 stardict 表
```

查询字段：`word, phonetic, definition, translation, tag, frq`

返回类型：
```rust
pub struct WordEntry {
    pub word: String,
    pub phonetic: Option<String>,
    pub translation: Option<String>,   // 中文释义，\n 分隔
    pub tags: Vec<String>,             // ielts/toefl/gre/cet4/cet6
    pub frequency: i32,                // BNC 词频
}
```

Tauri command：`lookup_word(word: String) -> Option<WordEntry>`

前端改动：
- `OverlayApp.tsx` 的 `SubtitleBlock`：原文按空格+标点分词，每词用 `<span>` 包裹，点击触发查词
- 新建 `src/windows/overlay/WordPopover.tsx`：毛玻璃弹窗，显示音标/释义/词频徽章/考试标签/收藏按钮
- 新建 `src/hooks/useDictLookup.ts`：封装 `lookup_word` + loading 状态

注意：overlay 默认鼠标穿透，WordPopover 出现时需调用：
```ts
getCurrentWindow().setIgnoreCursorEvents(false)
// 关闭弹窗时
getCurrentWindow().setIgnoreCursorEvents(true)
```

---

### P2-B — 生词本 + Anki 导出

**目标**：收藏单词，会话结束后可导出为 Anki 卡片。

数据库新增表：
```sql
CREATE TABLE vocab (
  word TEXT PRIMARY KEY,
  phonetic TEXT,
  translation TEXT,
  added_at INTEGER,
  example_source TEXT,   -- 收藏时的原文句子
  example_translated TEXT
);
```

Tauri commands：
- `add_to_vocab(word, example_source, example_translated)`
- `list_vocab() -> Vec<VocabEntry>`
- `remove_from_vocab(word)`
- `export_anki() -> String`  // 生成 Anki TSV 格式

Anki 导出格式（TSV，可直接导入 Anki）：
```
单词\t音标\t中文释义\t例句原文\t例句译文
```

前端新建：`src/windows/main/WordBook.tsx`
- 生词列表，支持搜索/删除
- 导出 Anki 按钮

---

### P3 — UI 精打细磨

**目标**：达到商业级 UI 品质。

- [ ] 字幕自适应停留时长（当前 `clampStay()` 已有基础实现，需调优）
- [ ] 鼠标接近 overlay 时提高不透明度，显示操作按钮（设置/固定/关闭）
- [ ] overlay 可拖拽调整位置和大小（Tauri `startDragging()`）
- [ ] 首次运行引导流程（检测无模型 → 引导下载 → 完成）
- [ ] 暗色/亮色主题切换
- [ ] 字幕字号/透明度设置持久化
- [ ] 音频电平可视化（主窗口控制栏）

---

### P4 — 打包发布

- [ ] Windows 安装包（MSI via Tauri bundler）
- [ ] 自动更新（Tauri updater plugin）
- [ ] 错误上报（可选，sentry-rust）
- [ ] 性能 profiling（CPU/内存，特别是 ASR 线程）
- [ ] 产品官网 / README

---

## 关键技术决策记录

| 决策 | 选择 | 原因 |
|------|------|------|
| ASR 绑定 | `whisper-rs 0.16` | `whisper-cpp-plus` 的 bindgen 与 LLVM 22 不兼容 |
| 音频捕获 | `cpal` WASAPI loopback，专用线程 | `cpal::Stream` 是 `!Send`，不能跨线程移动 |
| 应用框架 | Tauri 2.0 | 包体小，Rust 原生后端，支持透明置顶窗口 |
| 翻译 | DeepL API（主）+ stub fallback | DeepL 质量最高，stub 保证无 key 时不崩溃 |
| 词典 | ECDICT SQLite | 200万词条，离线，rusqlite 直接查询 |
| 前端 | React 19 + Tailwind 3 + shadcn 风格 | 组件生态最成熟，AI 辅助开发效果最好 |

## 已知问题

| 问题 | 影响 | 状态 |
|------|------|------|
| `cargo test --lib` 失败（whisper-rs-sys CMake install 阶段） | 不影响运行，仅影响测试 | 待查 |
| overlay 点击穿透与查词交互冲突 | P2-A 实现时需处理 | 待解决 |
| WASAPI loopback 无声时不触发回调 | 静音时 ASR 线程空转 | 已有 200ms timeout 兜底 |
