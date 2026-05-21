# Session Timeline And Storage Design

## Goal

为 SubEcho 主窗口补齐可实时查看、搜索、导出、回看和删除的字幕时间线，并把会话历史持久化到本地 SQLite。P1-B 只交付“历史回看 + 导出”；收藏按钮只做前端本地占位，不进入数据库。

## Scope

### In Scope

- Rust 新增 `session` 模块，负责 SQLite 初始化、写入、查询、删除、导出格式化
- pipeline 启动时创建当前会话，并在每次字幕事件发出时同步写库
- Tauri commands 暴露会话列表、单会话详情、会话导出、会话删除
- React 主窗口新增 `Timeline` 组件和 `useSession` hook
- 时间线支持实时追加、自动滚动、搜索过滤、导出为 `SRT` 或 `TXT`
- 收藏按钮只维护前端 `Set<string>`，刷新后丢失
- 导出时通过 Tauri save dialog 选择路径并保存内容

### Out Of Scope

- 收藏状态持久化
- 收藏筛选、收藏列表、生词本
- 会话重命名、标签、分页
- 把 overlay 窗口改成历史浏览器

## Current Context

- 前端主窗口的时间线区域仍是占位 `div`
- `subtitle:update` 会推送 `SubtitleEvent { id, ts_ms, source, translated, is_final }`
- `subtitle:translated` 已存在，用于同一 `id` 的译文补写
- pipeline 当前只负责 emit，不持久化会话
- Tauri command 目前只覆盖音频、模型、状态和 DeepL key

## Design Summary

采用“后端为事实来源，前端维护当前视图”的方案。

- Rust 在 pipeline `start()` 时生成一个新的 `session_id`
- 每个 `subtitle:update` 先写入当前会话，再发给前端
- 翻译 worker 成功生成译文后，先补写数据库中的 `translated`，再向前端发出 `subtitle:translated`
- 前端 `useSession` 同时订阅实时事件，并提供按需拉取历史会话、导出、删除的方法
- `Timeline` 只关心展示、搜索、自动滚动和收藏占位

这样即使主窗口刷新或关闭，已生成字幕仍能保留在 SQLite 中；同时不需要把“当前会话真实状态”放进 React。

## Backend Design

### Module Layout

- `src-tauri/src/session/mod.rs`
  - 定义 `Session`、`SessionMeta`
  - 统一 re-export `history` 和 `export`
- `src-tauri/src/session/history.rs`
  - 负责数据库路径、建表、增删查改
- `src-tauri/src/session/export.rs`
  - 负责 `SRT` 和 `TXT` 文本生成

`src-tauri/src/lib.rs` 负责注入状态和注册命令。`src-tauri/src/pipeline.rs` 负责把运行中的字幕写入当前会话。

### Data Model

继续复用现有 `SubtitleEvent` 作为前后端字幕条目结构。新增：

```rust
pub struct Session {
    pub id: String,
    pub started_at: u64,
    pub entries: Vec<SubtitleEvent>,
}

pub struct SessionMeta {
    pub id: String,
    pub started_at: u64,
    pub entry_count: usize,
}
```

SQLite 表结构：

```sql
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY,
  started_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS entries (
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  ts_ms INTEGER NOT NULL,
  source TEXT NOT NULL,
  translated TEXT,
  FOREIGN KEY(session_id) REFERENCES sessions(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_entries_session_ts
  ON entries(session_id, ts_ms);
```

`entries.id` 直接复用 `SubtitleEvent.id`，这样后续收到同一条字幕的更新时可做 upsert。

### Persistence Rules

- pipeline 启动时创建 session 行，`started_at` 使用 Unix milliseconds
- 收到 `subtitle:update` 时执行 `INSERT ... ON CONFLICT(id) DO UPDATE`
- 更新规则：
  - `ts_ms` 取最新值
  - `source` 覆盖为最新文本
  - `translated` 保留已有值或新值
- 翻译 worker 翻译成功后，先对同一 `id` 执行 upsert，只补写 `translated`，再 emit `subtitle:translated`
- 翻译失败时允许继续 emit stub 结果，但不要求把失败路径单独持久化为额外状态
- pipeline 停止时不需要额外 flush，数据库始终增量同步

这个策略允许 partial/final 共用同一行，不需要单独的版本表。

### Database Access

`history.rs` 提供以下接口：

- `create_session(session_id: &str, started_at: u64) -> Result<()>`
- `save_entry(session_id: &str, entry: &SubtitleEvent) -> Result<()>`
- `list_sessions() -> Result<Vec<SessionMeta>>`
- `get_session_entries(session_id: &str) -> Result<Vec<SubtitleEvent>>`
- `delete_session(session_id: &str) -> Result<()>`

实现上每次操作都打开同一个应用数据目录下的 SQLite 文件并确保 schema 存在。P1-B 不引入连接池，先保持简单。

数据库文件放在应用数据目录下，例如 `%APPDATA%/SubEcho/history.db`。

### Tauri Commands

新增命令：

- `list_sessions() -> Vec<SessionMeta>`
- `get_session(id: String) -> Vec<SubtitleEvent>`
- `export_session(id: String, format: String) -> String`
- `delete_session(id: String)`

行为约定：

- `list_sessions` 按 `started_at DESC` 返回
- `get_session` 按 `ts_ms ASC` 返回
- `export_session`
  - `format == "srt"` 时输出标准 SRT
  - `format == "txt"` 时输出双语纯文本
  - 其他格式返回错误
- `delete_session` 删除 session 和其 entries

### Export Formats

`export_srt(entries)`：

- 只导出有内容的条目，按 `ts_ms` 升序
- index 从 `1` 开始
- 每条使用固定时长窗口，起点为当前 `ts_ms`
- 终点优先取下一条 `ts_ms - 1ms`，否则取 `start + 2000ms`
- 文本内容优先输出两行：
  - 第一行原文
  - 第二行译文
- 若无译文则只输出原文

`export_txt(entries)`：

- 头部包含会话开始时间
- 每条格式为：

```text
[mm:ss] source
        translated
```

- 没有译文时省略第二行
- 条目之间空一行，便于阅读

### Error Handling

- DB 初始化失败：Tauri command 返回错误字符串；pipeline 写库失败时记录日志但不阻塞字幕 emit
- 导出格式非法：command 返回错误
- 删除不存在的 session：视为成功
- 历史为空：前端展示 empty state，不视为错误

## Frontend Design

### Hook Boundary

新增 `src/hooks/useSession.ts`，负责：

- 订阅 `subtitle:update`，把当前会话条目合并到本地 state
- 订阅 `subtitle:translated`，按 `id` 补写译文
- 首次加载时调用 `list_sessions()` 获取历史会话列表
- 暴露：
  - `entries`
  - `sessions`
  - `activeSessionId`
  - `search`
  - `setSearch`
  - `selectSession`
  - `refreshSessions`
  - `deleteSession`
  - `exportSession`

“当前运行中的会话”由 hook 视为特殊会话：

- 实时状态下显示内存中的 `entries`
- 若用户切换到历史会话，则展示从 command 拉回的静态 entries
- 若当前 pipeline 仍在运行，可随时切回当前会话

### Timeline Component

新增 `src/windows/main/Timeline.tsx`，结构分为：

- 顶部工具栏
  - 搜索框
  - 导出按钮，下拉 `SRT` / `TXT`
- 左侧会话列表
  - “当前会话”
  - 历史会话列表，显示开始时间和条目数
  - 删除按钮
- 右侧条目列表
  - 左侧时间戳 `mm:ss`
  - 右侧原文 + 译文两行
  - hover 显示 `⭐`

滚动策略：

- 仅当前视图是“当前会话”且用户未主动离开底部时自动滚动到底部
- 浏览历史会话时不自动跳动

搜索策略：

- 前端本地过滤
- 命中原文或译文即保留
- 不发起后端搜索命令

### Bookmark Placeholder

本次只做本地 UI 占位：

```ts
const [bookmarks, setBookmarks] = useState<Set<string>>(new Set());
```

- 点击 `⭐` 只切换 `id` 是否存在于 `Set`
- 不调用 Tauri command
- 不写入数据库
- 会话切换和页面刷新后丢失

这保留了 P2-B 接入口径，但不扩大 P1-B 范围。

### Save Dialog Flow

前端 `exportSession(format)` 流程：

1. `invoke("export_session", { id, format })` 取得导出文本
2. 调用 Tauri `save()` 打开保存对话框
3. 用户取消则直接返回
4. 用户确认路径后写入文件

因此 `capabilities/default.json` 需要加入 `dialog:default`。

要让 save dialog 可用，还需要同时接入 dialog 插件：

- `src-tauri/Cargo.toml` 增加 `tauri-plugin-dialog = "2"`
- `src-tauri/src/lib.rs` 的 `tauri::Builder` 增加 `.plugin(tauri_plugin_dialog::init())`
- `package.json` 增加 `@tauri-apps/plugin-dialog`
- 前端从 `@tauri-apps/plugin-dialog` 导入 `save`

## Files To Modify

### Rust

- `src-tauri/Cargo.toml`
- `src-tauri/src/lib.rs`
- `src-tauri/src/pipeline.rs`
- `src-tauri/src/events.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/src/session/mod.rs`
- `src-tauri/src/session/history.rs`
- `src-tauri/src/session/export.rs`

### Frontend

- `package.json`
- `src/lib/tauri.ts`
- `src/windows/main/MainApp.tsx`
- `src/windows/main/Timeline.tsx`
- `src/hooks/useSession.ts`

## Testing Strategy

Rust：

- `export_srt` 时间格式和双语输出单元测试
- `export_txt` 文本格式单元测试
- `save_entry` 对相同 `id` 的 upsert 行为测试
- `list_sessions` 排序和计数测试

Frontend：

- 至少保证 `vite build` 通过
- 重点做编译级验证，不在 P1-B 内新增前端测试框架

End-to-end verification：

- `cargo check`
- `vite build`

## Risks And Mitigations

### Risk: Partial 和 translated 更新顺序交错

用 `entries.id` 做主键并执行 upsert，保证最终行可以被多次覆盖，不依赖固定到达顺序。

### Risk: 写库阻塞字幕流

写库失败只记日志，不影响 emit；P1-B 先接受同步 SQLite 写入的轻量成本。

### Risk: 当前会话与历史会话状态混淆

在 `useSession` 里显式区分“live session”与“persisted session”，避免在组件内散落条件分支。

## Non-Goals Confirmed

- 不新增 `is_bookmarked` 列
- 不新增 `bookmark_entry` command
- 不做收藏回填
- 不做跨会话搜索

## Implementation Readiness

该设计可以直接转成单次实现计划，按以下顺序落地：

1. Rust session 持久化和导出
2. Tauri commands 和 pipeline 集成
3. 前端 `useSession`
4. `Timeline` 替换占位区域
5. 编译验证
