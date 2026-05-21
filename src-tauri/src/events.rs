use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleEvent {
    pub id: String,
    pub ts_ms: u64,
    pub source: String,
    pub translated: Option<String>,
    pub is_final: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusEvent {
    pub status: String,
    pub message: Option<String>,
    pub backend: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelProbe {
    pub installed: bool,
    pub label: Option<String>,
    pub path: Option<String>,
    pub searched: Vec<String>,
}
