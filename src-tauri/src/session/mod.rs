use serde::Serialize;

use crate::events::SubtitleEvent;

pub mod export;
pub mod history;

#[derive(Debug, Clone, Serialize)]
#[allow(dead_code)]
pub struct Session {
    pub id: String,
    pub started_at: u64,
    pub entries: Vec<SubtitleEvent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionMeta {
    pub id: String,
    pub started_at: u64,
    pub entry_count: usize,
}
