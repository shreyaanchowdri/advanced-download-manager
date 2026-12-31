use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Connecting,
    Downloading,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Connecting => "connecting",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadPriority {
    Low = 0,
    #[default]
    Normal = 1,
    High = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadCategory {
    Video,
    Audio,
    Documents,
    Archives,
    Other,
}

pub fn infer_category(filename: &str) -> DownloadCategory {
    let lower = filename.to_lowercase();
    if [".mp4", ".mkv", ".webm", ".mov", ".avi", ".flv", ".m4v"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        DownloadCategory::Video
    } else if [".mp3", ".aac", ".m4a", ".flac", ".wav", ".ogg", ".opus"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        DownloadCategory::Audio
    } else if [
        ".pdf", ".doc", ".docx", ".txt", ".md", ".csv", ".xlsx", ".pptx",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
    {
        DownloadCategory::Documents
    } else if [
        ".zip", ".rar", ".7z", ".tar", ".gz", ".xz", ".iso", ".exe", ".msi", ".apk",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
    {
        DownloadCategory::Archives
    } else {
        DownloadCategory::Other
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub url: String,
    pub filename: Option<String>,
    pub destination: Option<String>,
    pub connections: Option<u8>,
    pub priority: Option<DownloadPriority>,
    pub headers: Option<HashMap<String, String>>,
    #[serde(default)]
    pub wifi_only: bool,
    #[serde(default)]
    pub source_page: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub destination: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_second: u64,
    pub eta_seconds: Option<u64>,
    pub percentage: Option<f64>,
    pub connections: u8,
    pub priority: DownloadPriority,
    pub category: DownloadCategory,
    pub status: DownloadStatus,
    pub error: Option<String>,
    #[serde(default)]
    pub media_type: Option<String>,
    #[serde(default)]
    pub parts_done: Option<usize>,
    #[serde(default)]
    pub parts_total: Option<usize>,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub source_page: Option<String>,
    #[serde(default)]
    pub date_added: Option<String>,
    #[serde(default)]
    pub wifi_only: bool,
    #[serde(default)]
    pub can_resume: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentProgress {
    pub id: usize,
    pub name: String,
    pub info_hash: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_second: u64,
    #[serde(default)]
    pub upload_speed_bytes_per_second: u64,
    #[serde(default)]
    pub peers_connected: usize,
    #[serde(default)]
    pub peers_seen: usize,
    #[serde(default)]
    pub peers_live: usize,
    #[serde(default)]
    pub seeders: usize,
    pub percentage: f64,
    pub status: String,
    pub error: Option<String>,
    #[serde(default)]
    pub elapsed_seconds: u64,
    #[serde(default)]
    pub metadata_bytes_received: u64,
    #[serde(default)]
    pub metadata_bytes_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFileInfo {
    pub index: usize,
    pub name: String,
    pub length: u64,
    #[serde(default)]
    pub downloaded_bytes: u64,
    pub included: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentDetails {
    pub id: usize,
    pub name: String,
    pub info_hash: String,
    pub source: Option<String>,
    pub output_folder: String,
    pub status: String,
    pub error: Option<String>,
    pub finished: bool,
    pub percentage: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub speed_bytes_per_second: u64,
    pub upload_speed_bytes_per_second: u64,
    pub peers_live: usize,
    pub peers_seen: usize,
    pub peers_queued: usize,
    pub peers_connecting: usize,
    #[serde(default)]
    pub seeders: usize,
    pub file_count: usize,
    pub files: Vec<TorrentFileInfo>,
    pub trackers: Vec<String>,
    #[serde(default)]
    pub elapsed_seconds: u64,
    #[serde(default)]
    pub metadata_bytes_received: u64,
    #[serde(default)]
    pub metadata_bytes_total: u64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_destination: String,
    pub max_concurrent_downloads: u8,
    pub default_connections: u8,
    pub global_speed_limit_bps: u64,
    pub proxy_url: Option<String>,
    #[serde(default = "default_true")]
    pub background_downloads_enabled: bool,
    #[serde(default = "default_true")]
    pub live_progress_notifications: bool,
    #[serde(default = "default_true")]
    pub completion_notifications: bool,
    #[serde(default)]
    pub wifi_only: bool,
    #[serde(default)]
    pub speed_preset: Option<String>,
    /// Separate destination for Device Transfer receives (empty = use default_destination).
    #[serde(default)]
    pub transfer_destination: String,
}
