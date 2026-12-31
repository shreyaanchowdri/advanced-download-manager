use download_engine::DownloadEngine;
#[cfg(not(target_os = "android"))]
use media_engine::download_and_mux_with_ffmpeg_with_headers;
#[cfg(not(target_os = "android"))]
use media_engine::download_hls_to_file_with_headers;
use media_engine::{
    analyze_media_url_with_headers, download_dash_to_file_resumable_with_concurrency,
    download_hls_to_file_resumable_with_concurrency, extract_browse_result, scan_page_links,
    BrowsePageResult, MediaAnalysis, MediaKind, ProtectionStatus, ScannedLink,
};
use security::{safe_destination_path, validate_download_url};
use shared_types::{
    infer_category, AppSettings, DownloadPriority, DownloadProgress, DownloadRequest,
    DownloadStatus, TorrentProgress,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use storage::{SavedTorrent, StorageRepository};
use tauri::{AppHandle, Emitter, Listener, Manager, State};
use tokio::sync::mpsc;
use torrent_engine::TorrentEngine;

const PENDING_TORRENT_ID_START: usize = (u32::MAX as usize) - 10_000;

const DEFAULT_AD_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "googletagservices.com",
    "analytics.google.com",
    "adnxs.com",
    "criteo.com",
    "taboola.com",
    "outbrain.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "amazon-adsystem.com",
    "scorecardresearch.com",
    "moatads.com",
    "adform.net",
    "adtechus.com",
    "advertising.com",
    "appnexus.com",
    "atdmt.com",
    "bidswitch.net",
    "buysellads.com",
    "casalemedia.com",
    "contextweb.com",
    "doubleverify.com",
    "emxdgt.com",
    "exoclick.com",
    "eyeota.com",
    "gumgum.com",
    "imrworldwide.com",
    "juicyads.com",
    "liveramp.com",
    "lotame.com",
    "media.net",
    "medianet.com",
    "mookie1.com",
    "nr-data.net",
    "omnitagjs.com",
    "openx.com",
    "pubmatic.com",
    "quantserve.com",
    "rubiconproject.com",
    "smartadserver.com",
    "sovrn.com",
    "statcounter.com",
    "tapad.com",
    "turn.com",
    "yieldbot.com",
    "yieldmo.com",
    "zedo.com",
    "adition.com",
    "adsafeprotected.com",
    "adtelligent.com",
    "advertserve.com",
    "applovin.com",
    "appnext.com",
    "appsflyer.com",
    "chartbeat.com",
    "clickcease.com",
    "flashtalking.com",
    "heapanalytics.com",
    "hotjar.com",
    "hs-analytics.net",
    "improvedigital.com",
    "integralads.com",
    "kissmetrics.com",
    "liverail.com",
    "mediaplex.com",
    "mopub.com",
    "nielsen.com",
    "omniture.com",
    "openadstream.com",
    "pangle.com",
    "permutive.com",
    "pixel.adsafeprotected.com",
    "pixel.quantserve.com",
    "popin.cc",
    "pubmine.com",
    "revcontent.com",
    "rtbidder.com",
    "samsungads.com",
    "sharethis.com",
    "smaato.com",
    "stackadapt.com",
    "steelhousemedia.com",
    "teads.tv",
    "tealiumiq.com",
    "track.adform.net",
    "track.criteo.com",
    "trafficjunky.com",
    "trafficfactory.com",
    "xaxis.com",
    "zeotap.com",
    "adsterra.com",
    "a-ads.com",
    "adcolony.com",
    "adroll.com",
    "adthrive.com",
    "mediavine.com",
    "mgid.com",
    "monetag.com",
    "onclasrv.com",
    "onclickalgo.com",
    "popmyads.com",
    "pushground.com",
    "richpush.co",
    "hilltopads.net",
    "realsrv.com",
    "tsyndicate.com",
    "exosrv.com",
    "vungle.com",
    "unityads.unity3d.com",
    "inmobi.com",
];

/// Small set of well-known popup / popunder ad networks merged into the compact
/// JS-side shield list only (the native engine additionally enforces the full
/// cached filter-list HashSet). Kept short so the per-page injected script stays small.
const POPUP_AD_HOSTS: &[&str] = &[
    "clickadu.com",
    "adcash.com",
    "clickaine.com",
    "popunder.net",
    "popunder.ru",
    "poponclick.com",
    "popmyads.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "onclickads.net",
    "acint.net",
    "ad-maven.com",
    "admaven.com",
    "galaksion.com",
    "kadam.net",
    "evadav.com",
    "adskeeper.com",
    "zeropark.com",
    "pushnami.com",
    "trafficstars.com",
    "adsterra.com",
    "hilltopads.net",
    "realsrv.com",
    "exoclick.com",
    "juicyads.com",
    "trafficjunky.com",
];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CapturedMediaItem {
    url: String,
    kind: MediaKind,
    filename: String,
    content_type: Option<String>,
    size_bytes: Option<u64>,
    quality: Option<String>,
    host: String,
    headers: HashMap<String, String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdblockConfig {
    shields_enabled: bool,
    custom_domains: Vec<String>,
    allowlisted_sites: Vec<String>,
    blocked_count: u64,
}

impl Default for AdblockConfig {
    fn default() -> Self {
        Self {
            shields_enabled: true,
            custom_domains: Vec::new(),
            allowlisted_sites: Vec::new(),
            blocked_count: 0,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadMeta {
    media_type: Option<String>,
    parts_done: Option<usize>,
    parts_total: Option<usize>,
    duration_secs: Option<f64>,
    resolution: Option<String>,
    source_page: Option<String>,
    date_added: Option<String>,
    #[serde(default)]
    wifi_only: bool,
    can_resume: Option<bool>,
    #[serde(default)]
    headers: HashMap<String, String>,
}

fn load_download_meta(data_dir: &Path) -> HashMap<String, DownloadMeta> {
    let path = data_dir.join("download_meta.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_download_meta(data_dir: &Path, map: &HashMap<String, DownloadMeta>) {
    let path = data_dir.join("download_meta.json");
    let tmp = data_dir.join("download_meta.json.tmp");
    if let Ok(json) = serde_json::to_string(map) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn infer_media_type_badge(url: &str, filename: &str) -> String {
    let low_u = url.to_lowercase();
    let low_f = filename.to_lowercase();
    // Route to HLS/DASH engine if URL contains /m3/, /hls/, or master.txt
    if low_u.contains("/m3/") || low_u.contains("/hls/") || low_u.contains("master.txt") {
        return "HLS".into();
    }
    if low_u.contains(".m3u8") {
        return "HLS".into();
    }
    if low_u.contains(".mpd") {
        return "DASH".into();
    }
    if [".vtt", ".srt", ".ass", ".ssa", ".sub"]
        .iter()
        .any(|e| low_f.ends_with(e))
    {
        return "SUB".into();
    }
    match infer_category(filename) {
        shared_types::DownloadCategory::Video => "VIDEO".into(),
        shared_types::DownloadCategory::Audio => "AUDIO".into(),
        shared_types::DownloadCategory::Documents => "DOC".into(),
        shared_types::DownloadCategory::Archives => "ARCHIVE".into(),
        shared_types::DownloadCategory::Other => "FILE".into(),
    }
}

/// True if the URL refers to an HLS/DASH stream (contains /m3/, /hls/, master.txt, .m3u8, or .mpd)
fn is_hls_or_dash_url(url: &str) -> bool {
    let low = url.to_lowercase();
    low.contains("/m3/")
        || low.contains("/hls/")
        || low.contains("master.txt")
        || low.contains(".m3u8")
        || low.contains(".mpd")
}

fn enrich_download(mut d: DownloadProgress, meta: Option<&DownloadMeta>) -> DownloadProgress {
    if let Some(m) = meta {
        d.media_type = m
            .media_type
            .clone()
            .or_else(|| Some(infer_media_type_badge(&d.url, &d.filename)));
        d.parts_done = m.parts_done;
        d.parts_total = m.parts_total;
        d.duration_secs = m.duration_secs;
        d.resolution = m.resolution.clone();
        d.source_page = m.source_page.clone();
        d.date_added = m.date_added.clone();
        d.wifi_only = m.wifi_only;
        d.can_resume = m.can_resume;
    } else if d.media_type.is_none() {
        d.media_type = Some(infer_media_type_badge(&d.url, &d.filename));
    }
    if !matches!(
        d.status,
        DownloadStatus::Downloading | DownloadStatus::Connecting
    ) {
        d.speed_bytes_per_second = 0;
        d.eta_seconds = None;
    }
    d
}

fn is_on_wifi(data_dir: &Path) -> bool {
    if cfg!(target_os = "android") {
        // Tauri's Android app_data_dir resolves to Context.getDataDir(); Kotlin
        // writes the network state there. Also accept the legacy filesDir path.
        let candidates = [
            data_dir.join("adm_wifi_state.txt"),
            data_dir.join("files").join("adm_wifi_state.txt"),
        ];
        for p in candidates {
            if let Ok(raw) = std::fs::read_to_string(p) {
                let state = raw.trim().to_ascii_lowercase();
                return state != "metered" && state != "cellular";
            }
        }
    }
    true
}

fn read_network_online(data_dir: &Path) -> bool {
    for p in [
        data_dir.join("adm_network_online.txt"),
        data_dir.join("files").join("adm_network_online.txt"),
    ] {
        if let Ok(raw) = std::fs::read_to_string(p) {
            return raw.trim() != "offline";
        }
    }
    true
}

type LiveProgressMap = Arc<std::sync::Mutex<HashMap<String, DownloadProgress>>>;

/// In-memory latest DownloadProgress per job, updated from the same
/// `download-progress` events the UI receives. Background loops must read this
/// instead of polling SQLite, whose rows lag behind the live ticker.
fn live_progress_map() -> &'static LiveProgressMap {
    static MAP: std::sync::OnceLock<LiveProgressMap> = std::sync::OnceLock::new();
    MAP.get_or_init(|| Arc::new(std::sync::Mutex::new(HashMap::new())))
}

fn live_downloads_snapshot() -> Vec<DownloadProgress> {
    live_progress_map()
        .lock()
        .map(|g| g.values().cloned().collect())
        .unwrap_or_default()
}

fn now_iso_lite() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DataUsageStats {
    wifi_bytes_today: u64,
    cellular_bytes_today: u64,
    wifi_bytes_month: u64,
    cellular_bytes_month: u64,
    day_key: String,
    month_key: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandoffStatus {
    enabled: bool,
    port: u16,
    token: String,
    local_ips: Vec<String>,
    device_name: String,
    transfer_destination: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandoffPayload {
    url: String,
    filename: Option<String>,
    headers: Option<HashMap<String, String>>,
    is_torrent: Option<bool>,
}

fn head_is_file_transfer_hint(buf: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&buf[..buf.len().min(2048)]);
    head.to_ascii_lowercase().contains("x-adm-kind: files")
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutgoingLocalFile {
    relative_path: String,
    data_base64: String,
}

#[tauri::command]
async fn send_files_to_pc(
    target_host: String,
    token: String,
    files: Vec<OutgoingLocalFile>,
) -> Result<usize, String> {
    if files.is_empty() {
        return Err("No files selected".into());
    }
    let clean = target_host.trim().trim_end_matches('/');
    let endpoint = if clean.starts_with("http://") || clean.starts_with("https://") {
        if clean.ends_with("/handoff") {
            clean.to_string()
        } else {
            format!("{clean}/handoff")
        }
    } else if clean.contains(':') {
        format!("http://{clean}/handoff")
    } else {
        format!("http://{clean}:47832/handoff")
    };
    let body_json = serde_json::to_string(&serde_json::json!({
        "kind": "files",
        "files": files,
    }))
    .map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(&endpoint)
        .header("X-ADM-Token", token.trim())
        .header("X-ADM-Kind", "files")
        .header("Content-Type", "application/json")
        .body(body_json)
        .send()
        .await
        .map_err(|e| format!("PC transfer failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("PC rejected transfer (HTTP {})", resp.status()));
    }
    let n = resp.text().await.ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    Ok(n)
}

// Device Transfer protocol types
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferFileInfo {
    relative_path: String,
    size_bytes: u64,
    #[serde(default)]
    is_empty_dir: bool,
}

fn default_transfer_mode() -> String {
    "multiple".to_string()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferOffer {
    session_id: String,
    sender_name: String,
    files: Vec<TransferFileInfo>,
    #[serde(default)]
    empty_dirs: Vec<String>,
    #[serde(default)]
    total_bytes: u64,
    #[serde(default = "default_transfer_mode")]
    mode: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferResponse {
    session_id: String,
    accepted: bool,
    destination_path: Option<String>,
    #[serde(default)]
    receiver_name: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferProgressUpdate {
    session_id: String,
    bytes_transferred: u64,
    speed_bps: u64,
    status: String,
    error: Option<String>,
}

#[derive(Clone)]
struct TransferDecision {
    accepted: bool,
    destination_path: Option<String>,
    error: Option<String>,
}

struct TransferActiveGuard(&'static std::sync::atomic::AtomicUsize);

impl TransferActiveGuard {
    fn new(counter: &'static std::sync::atomic::AtomicUsize) -> Self {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(counter)
    }
}

impl Drop for TransferActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

// Pending transfer session on receiver side (waiting for Accept / Decline).
struct PendingTransferSession {
    session_id: String,
    sender_name: String,
    mode: String,
    files: Vec<TransferFileInfo>,
    empty_dirs: Vec<String>,
    total_bytes: u64,
    started_at: std::time::Instant,
    decision: Option<tokio::sync::oneshot::Sender<TransferDecision>>,
}

// Accepted, active receive session on this device.
struct ActiveReceiveSession {
    session_id: String,
    sender_name: String,
    mode: String,
    dest_display: String,
    stage_root: PathBuf,
    export_tree_uri: Option<String>,
    files: Vec<TransferFileInfo>,
    folders_total: usize,
    total_bytes: u64,
    file_sizes: HashMap<String, u64>,
    targets: std::sync::Mutex<HashMap<String, PathBuf>>,
    created_files: std::sync::Mutex<Vec<PathBuf>>,
    bytes_by_file: std::sync::Mutex<HashMap<String, u64>>,
    uploaded_files: std::sync::Mutex<std::collections::HashSet<String>>,
    // Final receive summary tracking: verified file count, total file count,
    // total bytes received, and the list of files that failed verification.
    received_count: std::sync::atomic::AtomicUsize,
    total_count: usize,
    total_bytes_received: std::sync::atomic::AtomicU64,
    failed: std::sync::Mutex<Vec<String>>,
    started_at: std::time::Instant,
    last_emit: std::sync::Mutex<std::time::Instant>,
    speed_state: std::sync::Mutex<(std::time::Instant, u64, u64)>,
    completed: std::sync::atomic::AtomicBool,
    saf_import: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<Result<usize, String>>>>,
    _guard: TransferActiveGuard,
}

// Sender session metadata shared between JS-driven commands.
struct SendSessionMeta {
    offer: TransferOffer,
    target_host: String,
    token: String,
    folders_total: usize,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

struct SendPartSlot {
    sender: Option<tokio::sync::mpsc::Sender<Result<bytes::Bytes, std::io::Error>>>,
    task: Option<tauri::async_runtime::JoinHandle<Result<(), String>>>,
    producer: Option<tauri::async_runtime::JoinHandle<Result<(), String>>>,
}

struct ActiveSendUpload {
    parts: Vec<SendPartSlot>,
    source: String, // "js" | "local"
    file_index: usize,
    relative_path: String,
    file_size: u64,
    base_bytes_done: u64,
    bytes_sent: Arc<std::sync::atomic::AtomicU64>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferUiProgress {
    direction: String,
    session_id: String,
    peer_name: String,
    mode: String,
    status: String,
    error: Option<String>,
    destination: Option<String>,
    files_total: usize,
    folders_total: usize,
    total_bytes: u64,
    bytes_done: u64,
    file_index: usize,
    file_count: usize,
    file_name: String,
    file_bytes_done: u64,
    file_size: u64,
    speed_bps: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferPingResult {
    online: bool,
    authorized: bool,
    device_name: Option<String>,
    error: Option<String>,
    port: u16,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferOfferReply {
    session_id: Option<String>,
    accepted: bool,
    destination_path: Option<String>,
    receiver_name: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferPartInfo {
    part: usize,
    offset: u64,
    length: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferUploadBegin {
    source: String, // "js" | "local"
    parts: Vec<TransferPartInfo>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferFinishInfo {
    destination_path: Option<String>,
    saved_files: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeSendEntry {
    relative_path: String,
    size_bytes: u64,
    local_path: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativePickManifest {
    mode: String,
    root_name: String,
    files: Vec<NativeSendEntry>,
    empty_dirs: Vec<String>,
    total_bytes: u64,
}

static ACTIVE_SEND_TRANSFERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ACTIVE_RECEIVE_TRANSFERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
const TRANSFER_PARALLEL_THRESHOLD: u64 = 32 * 1024 * 1024;
const TRANSFER_PARALLEL_PARTS: usize = 4;
const TRANSFER_MAX_OFFER_FILES: usize = 50_000;

#[derive(Clone)]
struct PendingTorrent {
    id: usize,
    name: String,
    source: String,
    destination: String,
    started_at: std::time::Instant,
}

struct AppState {
    engine: Arc<DownloadEngine>,
    torrents: Arc<TorrentEngine>,
    default_dest: String,
    data_dir: PathBuf,
    capture_port: u16,
    capture_token: String,
    adm_home_url: std::sync::Mutex<Option<String>>,
    mobile_shields: std::sync::atomic::AtomicBool,
    mobile_incognito: std::sync::atomic::AtomicBool,
    adblock_config: Arc<tokio::sync::RwLock<AdblockConfig>>,
    captured_items: Arc<tokio::sync::Mutex<Vec<CapturedMediaItem>>>,
    pending_torrents: Arc<tokio::sync::Mutex<Vec<PendingTorrent>>>,
    pending_next_id: std::sync::atomic::AtomicUsize,
    download_meta: Arc<tokio::sync::RwLock<HashMap<String, DownloadMeta>>>,
    media_pause_flags: Arc<tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>>,
    handoff_enabled: Arc<std::sync::atomic::AtomicBool>,
    handoff_token: std::sync::Mutex<String>,
    handoff_port: u16,
    handoff_task: Arc<tokio::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>>,
    pending_transfer_sessions: Arc<tokio::sync::Mutex<HashMap<String, PendingTransferSession>>>,
    active_transfer_sessions: Arc<tokio::sync::Mutex<HashMap<String, Arc<ActiveReceiveSession>>>>,
    send_sessions: Arc<tokio::sync::Mutex<HashMap<String, SendSessionMeta>>>,
    send_uploads: Arc<tokio::sync::Mutex<HashMap<String, ActiveSendUpload>>>,
    data_usage: Arc<tokio::sync::RwLock<DataUsageStats>>,
}

fn media_cancel_set() -> &'static tokio::sync::Mutex<std::collections::HashSet<String>> {
    static SET: std::sync::OnceLock<tokio::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    SET.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashSet::new()))
}

fn pump_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn spawn_hls_dash_task(
    app: AppHandle,
    engine: Arc<DownloadEngine>,
    data_dir: PathBuf,
    default_dest: String,
    download_meta: Arc<tokio::sync::RwLock<HashMap<String, DownloadMeta>>>,
    media_pause_flags: Arc<tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>>,
    mut job: DownloadProgress,
    headers: Option<HashMap<String, String>>,
) {
    tauri::async_runtime::spawn(async move {
        let pause_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let mut flags = media_pause_flags.lock().await;
            flags.insert(job.id.clone(), Arc::clone(&pause_flag));
        }
        job.status = DownloadStatus::Downloading;
        job.error = None;
        let _ = engine.storage.upsert_download(&job).await;
        let meta_snap = { download_meta.read().await.get(&job.id).cloned() };
        job = enrich_download(job, meta_snap.as_ref());
        let _ = app.emit("download-progress", job.clone());

        let client = engine.network_client().await;
        let dest = PathBuf::from(&job.destination);
        let url_dl = job.url.clone();
        let is_dash = url_dl.to_lowercase().contains(".mpd");
        let mut last_emit = std::time::Instant::now();
        let start_time = std::time::Instant::now();
        let app_prog = app.clone();
        let meta_prog = Arc::clone(&download_meta);
        let job_id_prog = job.id.clone();
        let seg_concurrency = engine
            .storage
            .get_settings(&default_dest)
            .await
            .ok()
            .and_then(|s| s.speed_preset)
            .map(|p| match p.as_str() {
                "turbo" => 16usize,
                "saver" => 4usize,
                _ => 10usize,
            })
            .unwrap_or(10usize);
        let job_state = Arc::new(std::sync::Mutex::new(job));
        let job_prog = Arc::clone(&job_state);
        let job_stat = Arc::clone(&job_state);
        let res = if is_dash {
            download_dash_to_file_resumable_with_concurrency(
                &client,
                &url_dl,
                &dest,
                headers.as_ref(),
                Some(pause_flag.as_ref()),
                seg_concurrency,
                |bytes, done, total| {
                    if last_emit.elapsed().as_millis() >= 400 || done == total {
                        last_emit = std::time::Instant::now();
                        let secs = start_time.elapsed().as_secs_f64().max(0.2);
                        let mut out_job = {
                            let mut j = job_prog.lock().unwrap();
                            j.downloaded_bytes = bytes;
                            j.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                            j.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            j.parts_done = Some(done);
                            j.parts_total = Some(total);
                            j.clone()
                        };
                        if let Ok(mut g) = meta_prog.try_write() {
                            if let Some(m) = g.get_mut(&job_id_prog) {
                                m.parts_done = Some(done);
                                m.parts_total = Some(total);
                                out_job = enrich_download(out_job, Some(m));
                            }
                        } else {
                            let meta_async = Arc::clone(&meta_prog);
                            let jid = job_id_prog.clone();
                            tauri::async_runtime::spawn(async move {
                                let mut g = meta_async.write().await;
                                if let Some(m) = g.get_mut(&jid) {
                                    m.parts_done = Some(done);
                                    m.parts_total = Some(total);
                                }
                            });
                        }
                        let _ = app_prog.emit("download-progress", out_job);
                    }
                },
                |status_msg| {
                    let out_job = {
                        let mut j = job_stat.lock().unwrap();
                        j.error = Some(status_msg.to_string());
                        j.clone()
                    };
                    let _ = app_prog.emit("download-progress", out_job);
                },
            )
            .await
        } else {
            download_hls_to_file_resumable_with_concurrency(
                &client,
                &url_dl,
                &dest,
                headers.as_ref(),
                Some(pause_flag.as_ref()),
                seg_concurrency,
                |bytes, done, total| {
                    if last_emit.elapsed().as_millis() >= 400 || done == total {
                        last_emit = std::time::Instant::now();
                        let secs = start_time.elapsed().as_secs_f64().max(0.2);
                        let mut out_job = {
                            let mut j = job_prog.lock().unwrap();
                            j.downloaded_bytes = bytes;
                            j.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                            j.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            j.parts_done = Some(done);
                            j.parts_total = Some(total);
                            j.clone()
                        };
                        if let Ok(mut g) = meta_prog.try_write() {
                            if let Some(m) = g.get_mut(&job_id_prog) {
                                m.parts_done = Some(done);
                                m.parts_total = Some(total);
                                out_job = enrich_download(out_job, Some(m));
                            }
                        } else {
                            let meta_async = Arc::clone(&meta_prog);
                            let jid = job_id_prog.clone();
                            tauri::async_runtime::spawn(async move {
                                let mut g = meta_async.write().await;
                                if let Some(m) = g.get_mut(&jid) {
                                    m.parts_done = Some(done);
                                    m.parts_total = Some(total);
                                }
                            });
                        }
                        let _ = app_prog.emit("download-progress", out_job);
                    }
                },
                |status_msg| {
                    let out_job = {
                        let mut j = job_stat.lock().unwrap();
                        j.error = Some(status_msg.to_string());
                        j.clone()
                    };
                    let _ = app_prog.emit("download-progress", out_job);
                },
            )
            .await
        };
        let mut job = job_state.lock().unwrap().clone();

        {
            let mut flags = media_pause_flags.lock().await;
            if flags
                .get(&job.id)
                .is_some_and(|existing| Arc::ptr_eq(existing, &pause_flag))
            {
                flags.remove(&job.id);
            }
        }
        let was_cancelled = media_cancel_set().lock().await.remove(&job.id);

        match res {
            Ok(total_bytes) => {
                if !dest.exists() {
                    let ts_alt = dest.with_extension("ts");
                    if ts_alt.exists() {
                        job.destination = ts_alt.to_string_lossy().to_string();
                        if let Some(fname) = ts_alt.file_name().and_then(|s| s.to_str()) {
                            job.filename = fname.to_string();
                        }
                    }
                }
                job.total_bytes = Some(total_bytes);
                job.downloaded_bytes = total_bytes;
                job.percentage = Some(100.0);
                job.speed_bytes_per_second = 0;
                job.eta_seconds = None;
                job.status = DownloadStatus::Completed;
                job.error = None;
            }
            Err(media_engine::MediaError::Paused) => {
                job.speed_bytes_per_second = 0;
                job.eta_seconds = None;
                job.status = if was_cancelled {
                    DownloadStatus::Cancelled
                } else {
                    DownloadStatus::Paused
                };
                job.error = None;
            }
            Err(e) => {
                job.speed_bytes_per_second = 0;
                job.eta_seconds = None;
                job.status = if was_cancelled {
                    DownloadStatus::Cancelled
                } else {
                    DownloadStatus::Failed
                };
                job.error = if was_cancelled {
                    None
                } else {
                    Some(e.to_string())
                };
            }
        }
        if engine
            .storage
            .get_download(&job.id)
            .await
            .ok()
            .flatten()
            .is_some()
        {
            let _ = engine.storage.upsert_download(&job).await;
        }
        let final_meta = {
            let mut g = download_meta.write().await;
            let snap = if let Some(m) = g.get_mut(&job.id) {
                if job.status == DownloadStatus::Completed {
                    m.parts_done = m.parts_total;
                }
                Some(m.clone())
            } else {
                None
            };
            if snap.is_some() {
                save_download_meta(&data_dir, &g);
            }
            snap
        };
        let _ = app.emit(
            "download-progress",
            enrich_download(job, final_meta.as_ref()),
        );
        pump_download_queue(
            app,
            engine,
            data_dir,
            default_dest,
            download_meta,
            media_pause_flags,
        )
        .await;
    });
}

fn spawn_download_task_with_queue(
    app: AppHandle,
    engine: Arc<DownloadEngine>,
    data_dir: PathBuf,
    default_dest: String,
    download_meta: Arc<tokio::sync::RwLock<HashMap<String, DownloadMeta>>>,
    media_pause_flags: Arc<tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>>,
    id: String,
) {
    let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();
    let app_events = app.clone();
    let meta_ev = Arc::clone(&download_meta);
    tauri::async_runtime::spawn(async move {
        while let Some(progress) = rx.recv().await {
            let m = meta_ev.read().await.get(&progress.id).cloned();
            let _ = app_events.emit("download-progress", enrich_download(progress, m.as_ref()));
        }
    });

    tauri::async_runtime::spawn(async move {
        let _ = engine.run_download(&id, Some(tx)).await;
        pump_download_queue(
            app,
            engine,
            data_dir,
            default_dest,
            download_meta,
            media_pause_flags,
        )
        .await;
    });
}

async fn pump_download_queue(
    app: AppHandle,
    engine: Arc<DownloadEngine>,
    data_dir: PathBuf,
    default_dest: String,
    download_meta: Arc<tokio::sync::RwLock<HashMap<String, DownloadMeta>>>,
    media_pause_flags: Arc<tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>>,
) {
    let _pump_guard = pump_lock().lock().await;
    let Ok(settings) = engine.storage.get_settings(&default_dest).await else {
        return;
    };
    engine.set_global_speed_limit(settings.global_speed_limit_bps);
    let max_conc = (settings.max_concurrent_downloads as usize).clamp(1, 8);
    let Ok(all) = engine.storage.list_downloads().await else {
        return;
    };
    let mut active_count = all
        .iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::Downloading | DownloadStatus::Connecting
            )
        })
        .count();
    if active_count >= max_conc {
        return;
    }
    let wifi_ok = is_on_wifi(&data_dir);
    let meta_map = download_meta.read().await.clone();
    for mut job in all.into_iter().rev() {
        if active_count >= max_conc {
            break;
        }
        if job.status != DownloadStatus::Queued {
            continue;
        }
        let m = meta_map.get(&job.id);
        let needs_wifi = settings.wifi_only || m.is_some_and(|x| x.wifi_only);
        if needs_wifi && !wifi_ok {
            if job.error.as_deref() != Some("Waiting for Wi-Fi") {
                job.error = Some("Waiting for Wi-Fi".into());
                let _ = engine.storage.upsert_download(&job).await;
                let _ = app.emit("download-progress", enrich_download(job, m));
            }
            continue;
        }
        active_count += 1;
        let is_stream = is_hls_or_dash_url(&job.url)
            || m.and_then(|x| x.media_type.as_deref())
                .is_some_and(|t| t == "HLS" || t == "DASH");
        if is_stream {
            job.status = DownloadStatus::Connecting;
            let _ = engine.storage.upsert_download(&job).await;
            let hdrs = m.map(|x| x.headers.clone()).filter(|h| !h.is_empty());
            spawn_hls_dash_task(
                app.clone(),
                Arc::clone(&engine),
                data_dir.clone(),
                default_dest.clone(),
                Arc::clone(&download_meta),
                Arc::clone(&media_pause_flags),
                job,
                hdrs,
            );
        } else {
            job.status = DownloadStatus::Connecting;
            let _ = engine.storage.upsert_download(&job).await;
            spawn_download_task_with_queue(
                app.clone(),
                Arc::clone(&engine),
                data_dir.clone(),
                default_dest.clone(),
                Arc::clone(&download_meta),
                Arc::clone(&media_pause_flags),
                job.id.clone(),
            );
        }
    }
}

#[tauri::command]
async fn create_download(
    app: AppHandle,
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> Result<DownloadProgress, String> {
    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;

    state
        .engine
        .set_global_speed_limit(settings.global_speed_limit_bps);

    let source_page = request.source_page.clone();
    let wifi_only = request.wifi_only;
    let headers = request.headers.clone().unwrap_or_default();
    let job = state
        .engine
        .create_job(
            request,
            &settings.default_destination,
            settings.default_connections,
        )
        .await
        .map_err(|e| e.to_string())?;

    let meta = DownloadMeta {
        media_type: Some(infer_media_type_badge(&job.url, &job.filename)),
        source_page,
        date_added: Some(now_iso_lite()),
        wifi_only,
        can_resume: Some(true),
        headers,
        ..Default::default()
    };
    {
        let mut g = state.download_meta.write().await;
        g.insert(job.id.clone(), meta.clone());
        save_download_meta(&state.data_dir, &g);
    }

    let enriched = enrich_download(job.clone(), Some(&meta));
    let _ = app.emit("download-progress", enriched.clone());
    pump_download_queue(
        app,
        Arc::clone(&state.engine),
        state.data_dir.clone(),
        state.default_dest.clone(),
        Arc::clone(&state.download_meta),
        Arc::clone(&state.media_pause_flags),
    )
    .await;
    Ok(enriched)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetSubtitleInput {
    url: String,
    filename: String,
    headers: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetDownloadParams {
    url: String,
    filename: String,
    destination: String,
    start_immediately: bool,
    wifi_only: bool,
    #[serde(default)]
    source_page: Option<String>,
    #[serde(default)]
    headers: Option<HashMap<String, String>>,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    duration_secs: Option<f64>,
    #[serde(default)]
    resolution: Option<String>,
    #[serde(default)]
    parts_total: Option<usize>,
    #[serde(default)]
    can_resume: Option<bool>,
    #[serde(default)]
    subtitles: Vec<SheetSubtitleInput>,
}

#[tauri::command]
async fn queue_download_from_sheet(
    app: AppHandle,
    state: State<'_, AppState>,
    params: SheetDownloadParams,
) -> Result<DownloadProgress, String> {
    validate_download_url(&params.url).map_err(|e| e.to_string())?;
    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;
    let dest_dir = if params.destination.trim().is_empty() {
        settings.default_destination.clone()
    } else {
        params.destination.trim().to_string()
    };
    let clean_name = normalize_stream_filename(params.filename.trim());
    let is_stream = is_hls_or_dash_url(&params.url)
        || matches!(params.media_type.as_deref(), Some("HLS") | Some("DASH"));
    let hdrs = params.headers.clone().unwrap_or_default();

    let job = if is_stream {
        let reserved = reserved_destination_paths(&state.engine.storage).await;
        let dest_path =
            unique_destination_path_with_reserved(Path::new(&dest_dir), &clean_name, &reserved)?;
        let final_name = dest_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(clean_name);
        let j = DownloadProgress {
            id: uuid::Uuid::new_v4().to_string(),
            url: params.url.clone(),
            filename: final_name.clone(),
            destination: dest_path.to_string_lossy().to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bytes_per_second: 0,
            eta_seconds: None,
            percentage: Some(0.0),
            connections: 1,
            priority: DownloadPriority::Normal,
            category: infer_category(&final_name),
            status: if params.start_immediately {
                DownloadStatus::Queued
            } else {
                DownloadStatus::Paused
            },
            error: None,
            media_type: params
                .media_type
                .clone()
                .or_else(|| Some(infer_media_type_badge(&params.url, &final_name))),
            parts_done: Some(0),
            parts_total: params.parts_total,
            duration_secs: params.duration_secs,
            resolution: params.resolution.clone(),
            source_page: params.source_page.clone(),
            date_added: Some(now_iso_lite()),
            wifi_only: params.wifi_only,
            can_resume: Some(true),
        };
        state
            .engine
            .storage
            .upsert_download(&j)
            .await
            .map_err(|e| e.to_string())?;
        j
    } else {
        let mut j = state
            .engine
            .create_job(
                DownloadRequest {
                    url: params.url.clone(),
                    filename: Some(clean_name),
                    destination: Some(dest_dir.clone()),
                    connections: None,
                    priority: None,
                    headers: params.headers.clone(),
                    wifi_only: params.wifi_only,
                    source_page: params.source_page.clone(),
                },
                &dest_dir,
                settings.default_connections,
            )
            .await
            .map_err(|e| e.to_string())?;
        if !params.start_immediately {
            j.status = DownloadStatus::Paused;
            let _ = state.engine.storage.upsert_download(&j).await;
        }
        j
    };

    let meta = DownloadMeta {
        media_type: params
            .media_type
            .clone()
            .or_else(|| Some(infer_media_type_badge(&job.url, &job.filename))),
        parts_done: if is_stream { Some(0) } else { None },
        parts_total: params.parts_total,
        duration_secs: params.duration_secs,
        resolution: params.resolution,
        source_page: params.source_page.clone(),
        date_added: Some(now_iso_lite()),
        wifi_only: params.wifi_only,
        can_resume: params.can_resume.or(Some(true)),
        headers: hdrs,
    };
    {
        let mut g = state.download_meta.write().await;
        g.insert(job.id.clone(), meta.clone());
        for sub in params.subtitles {
            if validate_download_url(&sub.url).is_err() {
                continue;
            }
            if let Ok(mut sj) = state
                .engine
                .create_job(
                    DownloadRequest {
                        url: sub.url.clone(),
                        filename: Some(sub.filename),
                        destination: Some(dest_dir.clone()),
                        connections: Some(1),
                        priority: None,
                        headers: sub.headers.clone().or_else(|| params.headers.clone()),
                        wifi_only: params.wifi_only,
                        source_page: params.source_page.clone(),
                    },
                    &dest_dir,
                    1,
                )
                .await
            {
                if !params.start_immediately {
                    sj.status = DownloadStatus::Paused;
                    let _ = state.engine.storage.upsert_download(&sj).await;
                }
                let sm = DownloadMeta {
                    media_type: Some("SUB".into()),
                    source_page: params.source_page.clone(),
                    date_added: Some(now_iso_lite()),
                    wifi_only: params.wifi_only,
                    can_resume: Some(false),
                    headers: sub.headers.unwrap_or_default(),
                    ..Default::default()
                };
                let enriched_sub = enrich_download(sj.clone(), Some(&sm));
                g.insert(sj.id.clone(), sm);
                let _ = app.emit("download-progress", enriched_sub);
            }
        }
        save_download_meta(&state.data_dir, &g);
    }

    let enriched = enrich_download(job.clone(), Some(&meta));
    let _ = app.emit("download-progress", enriched.clone());
    if params.start_immediately {
        pump_download_queue(
            app,
            Arc::clone(&state.engine),
            state.data_dir.clone(),
            state.default_dest.clone(),
            Arc::clone(&state.download_meta),
            Arc::clone(&state.media_pause_flags),
        )
        .await;
    }
    Ok(enriched)
}

#[tauri::command]
async fn pause_download(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    if let Some(flag) = state.media_pause_flags.lock().await.get(&id).cloned() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let _ = state.engine.pause_download(&id).await;
    if let Ok(Some(mut job)) = state.engine.storage.get_download(&id).await {
        job.status = DownloadStatus::Paused;
        job.speed_bytes_per_second = 0;
        job.eta_seconds = None;
        let _ = state.engine.storage.upsert_download(&job).await;
        let m = state.download_meta.read().await.get(&id).cloned();
        let _ = app.emit("download-progress", enrich_download(job, m.as_ref()));
    }
    pump_download_queue(
        app,
        Arc::clone(&state.engine),
        state.data_dir.clone(),
        state.default_dest.clone(),
        Arc::clone(&state.download_meta),
        Arc::clone(&state.media_pause_flags),
    )
    .await;
    Ok(())
}

#[tauri::command]
async fn resume_download(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    if let Ok(Some(mut job)) = state.engine.storage.get_download(&id).await {
        job.status = DownloadStatus::Queued;
        job.error = None;
        let _ = state.engine.storage.upsert_download(&job).await;
        let m = state.download_meta.read().await.get(&id).cloned();
        let _ = app.emit("download-progress", enrich_download(job, m.as_ref()));
    }
    pump_download_queue(
        app,
        Arc::clone(&state.engine),
        state.data_dir.clone(),
        state.default_dest.clone(),
        Arc::clone(&state.download_meta),
        Arc::clone(&state.media_pause_flags),
    )
    .await;
    Ok(())
}

#[tauri::command]
async fn retry_failed_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let list = state
        .engine
        .storage
        .list_downloads()
        .await
        .map_err(|e| e.to_string())?;
    let mut retried = 0usize;
    for mut d in list {
        if d.status == DownloadStatus::Failed {
            d.status = DownloadStatus::Queued;
            d.error = None;
            let _ = state.engine.storage.upsert_download(&d).await;
            let m = state.download_meta.read().await.get(&d.id).cloned();
            let _ = app.emit("download-progress", enrich_download(d, m.as_ref()));
            retried += 1;
        }
    }
    if retried > 0 {
        pump_download_queue(
            app,
            Arc::clone(&state.engine),
            state.data_dir.clone(),
            state.default_dest.clone(),
            Arc::clone(&state.download_meta),
            Arc::clone(&state.media_pause_flags),
        )
        .await;
    }
    Ok(retried)
}

#[tauri::command]
async fn set_download_wifi_only(
    state: State<'_, AppState>,
    id: String,
    wifi_only: bool,
) -> Result<(), String> {
    let mut g = state.download_meta.write().await;
    let entry = g.entry(id).or_default();
    entry.wifi_only = wifi_only;
    save_download_meta(&state.data_dir, &g);
    Ok(())
}

#[tauri::command]
async fn cancel_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    media_cancel_set().lock().await.insert(id.clone());
    if let Some(flag) = state.media_pause_flags.lock().await.get(&id).cloned() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    state
        .engine
        .cancel_download(&id)
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(mut map) = live_progress_map().lock() {
        map.remove(&id);
    }
    Ok(())
}

#[tauri::command]
async fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadProgress>, String> {
    let rows = state
        .engine
        .storage
        .list_downloads()
        .await
        .map_err(|e| e.to_string())?;
    let meta = state.download_meta.read().await;
    Ok(rows
        .into_iter()
        .map(|d| {
            let m = meta.get(&d.id);
            enrich_download(d, m)
        })
        .collect())
}

#[tauri::command]
async fn delete_download(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    media_cancel_set().lock().await.insert(id.clone());
    if let Some(flag) = state.media_pause_flags.lock().await.get(&id).cloned() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Ok(Some(job)) = state.engine.storage.get_download(&id).await {
        let dest = PathBuf::from(&job.destination);
        let part = PathBuf::from(format!("{}.part", dest.display()));
        let _ = tokio::fs::remove_file(part).await;
        let ts_alt = dest.with_extension("ts");
        if ts_alt != dest {
            let ts_part = PathBuf::from(format!("{}.part", ts_alt.display()));
            let _ = tokio::fs::remove_file(ts_part).await;
        }
        if let Some(fname) = dest.file_name().and_then(|s| s.to_str()) {
            let state_file = dest.with_file_name(format!(".{fname}.adm_state"));
            let _ = tokio::fs::remove_file(state_file).await;
        }
    }
    {
        let mut g = state.download_meta.write().await;
        if g.remove(&id).is_some() {
            save_download_meta(&state.data_dir, &g);
        }
    }
    state
        .engine
        .delete_download(&id)
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(mut map) = live_progress_map().lock() {
        map.remove(&id);
    }
    pump_download_queue(
        app,
        Arc::clone(&state.engine),
        state.data_dir.clone(),
        state.default_dest.clone(),
        Arc::clone(&state.download_meta),
        Arc::clone(&state.media_pause_flags),
    )
    .await;
    Ok(())
}

#[tauri::command]
async fn open_completed_file(path: String) -> Result<(), String> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Err("Empty file path".into());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &trimmed])
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "android")]
    {
        let _ = trimmed;
        Ok(())
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FileChecksums {
    md5: String,
    sha256: String,
    size_bytes: u64,
}

#[tauri::command]
async fn compute_file_checksums(path: String) -> Result<FileChecksums, String> {
    tokio::task::spawn_blocking(move || {
        use md5::Digest as _;
        use std::io::Read;
        let mut f = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut md5_h = md5::Md5::new();
        let mut sha_h = sha2::Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut size_bytes = 0u64;
        loop {
            let n = f.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            size_bytes += n as u64;
            md5_h.update(&buf[..n]);
            sha_h.update(&buf[..n]);
        }
        let md5_hex: String = md5_h
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let sha_hex: String = sha_h
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(FileChecksums {
            md5: md5_hex,
            sha256: sha_hex,
            size_bytes,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StorageStats {
    default_path: String,
    free_bytes: u64,
    total_bytes: u64,
    adm_bytes: u64,
    temp_bytes: u64,
    temp_files_count: usize,
}

fn is_adm_temp_filename(name: &str) -> bool {
    if name.ends_with(".part") || name.ends_with(".adm_state") || name.ends_with(".adm_merge") {
        return true;
    }
    if let Some((_, suffix)) = name.rsplit_once(".part") {
        return !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit());
    }
    false
}

fn path_belongs_to_any_dest(
    p: &Path,
    name: &str,
    dests: &std::collections::HashSet<String>,
) -> bool {
    let p_str = p.to_string_lossy();
    dests.iter().any(|dest| {
        if p_str.starts_with(dest.as_str()) {
            return true;
        }
        let fname = Path::new(dest)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        !fname.is_empty()
            && (name == format!(".{fname}.part")
                || name == format!(".{fname}.adm_state")
                || name == format!("{fname}.adm_merge")
                || name.starts_with(&format!("{fname}.part")))
    })
}

fn scan_dir_sizes(
    root: &Path,
    active_paths: &std::collections::HashSet<String>,
) -> (u64, u64, usize) {
    let mut total = 0u64;
    let mut temp_bytes = 0u64;
    let mut temp_count = 0usize;
    let Ok(rd) = std::fs::read_dir(root) else {
        return (0, 0, 0);
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let (sub_tot, sub_tmp, sub_cnt) = scan_dir_sizes(&p, active_paths);
            total += sub_tot;
            temp_bytes += sub_tmp;
            temp_count += sub_cnt;
        } else if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            total += len;
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if is_adm_temp_filename(name) && !path_belongs_to_any_dest(&p, name, active_paths) {
                temp_bytes += len;
                temp_count += 1;
            }
        }
    }
    (total, temp_bytes, temp_count)
}

fn disk_space_for_path(path: &Path) -> (u64, u64) {
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("df")
            .args(["-Pk", path.to_string_lossy().as_ref()])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = txt.lines().nth(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 4 {
                    let tot = cols[1].parse::<u64>().unwrap_or(0) * 1024;
                    let avail = cols[3].parse::<u64>().unwrap_or(0) * 1024;
                    return (avail, tot);
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let escaped = path.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$d=[System.IO.DriveInfo]::new('{escaped}'); \"$($d.AvailableFreeSpace) $($d.TotalSize)\""
        );
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            let mut cols = txt.split_whitespace();
            if let (Some(a), Some(t)) = (cols.next(), cols.next()) {
                if let (Ok(avail), Ok(tot)) = (a.parse::<u64>(), t.parse::<u64>()) {
                    return (avail, tot);
                }
            }
        }
    }
    (0, 0)
}

#[tauri::command]
async fn get_storage_stats(state: State<'_, AppState>) -> Result<StorageStats, String> {
    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;
    let active_paths: std::collections::HashSet<String> = state
        .engine
        .storage
        .list_downloads()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::Queued
                    | DownloadStatus::Downloading
                    | DownloadStatus::Connecting
                    | DownloadStatus::Paused
            )
        })
        .map(|d| d.destination)
        .collect();
    let dest_path = PathBuf::from(&settings.default_destination);
    let data_dir = state.data_dir.clone();
    let res = tokio::task::spawn_blocking(move || {
        let (free_bytes, total_bytes) = disk_space_for_path(&dest_path);
        let (adm_bytes, tmp_b1, tmp_c1) = scan_dir_sizes(&dest_path, &active_paths);
        let (_, tmp_b2, tmp_c2) = scan_dir_sizes(&data_dir.join("downloads"), &active_paths);
        StorageStats {
            default_path: dest_path.to_string_lossy().to_string(),
            free_bytes,
            total_bytes,
            adm_bytes,
            temp_bytes: tmp_b1 + tmp_b2,
            temp_files_count: tmp_c1 + tmp_c2,
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(res)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CleanTempResult {
    removed_count: usize,
    freed_bytes: u64,
}

fn clean_temp_in_dir(
    root: &Path,
    active_prefixes: &std::collections::HashSet<String>,
) -> (usize, u64) {
    let mut removed = 0usize;
    let mut freed = 0u64;
    let Ok(rd) = std::fs::read_dir(root) else {
        return (0, 0);
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let (r, f) = clean_temp_in_dir(&p, active_prefixes);
            removed += r;
            freed += f;
        } else {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !is_adm_temp_filename(name) || path_belongs_to_any_dest(&p, name, active_prefixes) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                let len = meta.len();
                if std::fs::remove_file(&p).is_ok() {
                    removed += 1;
                    freed += len;
                }
            }
        }
    }
    (removed, freed)
}

#[tauri::command]
async fn clean_temp_files(state: State<'_, AppState>) -> Result<CleanTempResult, String> {
    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;
    let active_prefixes: std::collections::HashSet<String> = state
        .engine
        .storage
        .list_downloads()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|d| !matches!(d.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
        .map(|d| d.destination)
        .collect();
    let dest_path = PathBuf::from(&settings.default_destination);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let (r1, f1) = clean_temp_in_dir(&dest_path, &active_prefixes);
        let (r2, f2) = clean_temp_in_dir(&data_dir.join("downloads"), &active_prefixes);
        CleanTempResult {
            removed_count: r1 + r2,
            freed_bytes: f1 + f2,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

fn current_day_month_keys() -> (String, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Howard Hinnant civil-from-days (UTC) for exact calendar YYYY-MM-DD and YYYY-MM
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (
        format!("{year:04}-{m:02}-{d:02}"),
        format!("{year:04}-{m:02}"),
    )
}

fn load_data_usage(data_dir: &Path) -> DataUsageStats {
    let path = data_dir.join("data_usage.json");
    let mut stats = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<DataUsageStats>(&s).ok())
        .unwrap_or_default();
    let (dk, mk) = current_day_month_keys();
    if stats.day_key != dk {
        stats.wifi_bytes_today = 0;
        stats.cellular_bytes_today = 0;
        stats.day_key = dk;
    }
    if stats.month_key != mk {
        stats.wifi_bytes_month = 0;
        stats.cellular_bytes_month = 0;
        stats.month_key = mk;
    }
    stats
}

fn save_data_usage(data_dir: &Path, stats: &DataUsageStats) {
    let path = data_dir.join("data_usage.json");
    let tmp = data_dir.join("data_usage.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(stats) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn is_usable_lan_ip(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            if v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || o[0] == 0
                || o[0] >= 240
            {
                return false;
            }
            // 192.0.0.0/24 is IETF protocol assignment (e.g. 192.0.0.2 on dummy
            // adapters), 198.18.0.0/15 is benchmarking, 100.64.0.0/10 is CGNAT /
            // carrier-grade NAT / VPN overlays (not reachable on the local LAN).
            if o[0] == 192 && o[1] == 0 && o[2] == 0 {
                return false;
            }
            if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
                return false;
            }
            true
        }
        std::net::IpAddr::V6(v6) => {
            !v6.is_loopback() && !v6.is_unspecified() && !v6.is_unicast_link_local()
        }
    }
}

/// Lower score = more preferred for phone <-> PC handoff on the same Wi-Fi.
fn lan_ip_preference(ip: &std::net::IpAddr) -> u8 {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            if o[0] == 192 && o[1] == 168 {
                0
            } else if o[0] == 10 {
                1
            } else if o[0] == 172 && (16..=31).contains(&o[1]) {
                2
            } else {
                5
            }
        }
        std::net::IpAddr::V6(_) => 20,
    }
}

/// Normalize a captured media URL for deduplication.
/// - Lowercase the entire URL
/// - Remove query string (everything after `?`)
/// - Remove fragment (everything after `#`)
/// - This ensures the same HLS stream captured with different session IDs/timestamps
///   is treated as the same entry.
fn normalize_url(url: &str) -> String {
    let lower = url.to_lowercase();
    let without_query = lower.splitn(2, '?').next().unwrap_or(&lower).to_string();
    let without_fragment = without_query.splitn(2, '#').next().unwrap_or(&without_query).to_string();
    without_fragment
}

/// Interfaces that are virtual / offline / cellular and must never be advertised
/// as the LAN address (dummy adapters, VPN tunnels, WSL/Hyper-V switches, mobile data).
fn is_virtual_iface_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    const BAD: &[&str] = &[
        "loopback",
        "dummy",
        "rmnet",
        "ccmni",
        "p2p",
        "veth",
        "docker",
        "br-",
        "virbr",
        "vmnet",
        "vmware",
        "virtualbox",
        "vbox",
        "hyper-v",
        "vethernet",
        "wsl",
        "tun",
        "tap",
        "tailscale",
        "zerotier",
        "wireguard",
        "utun",
        "ipsec",
        "bluetooth",
        "bnep",
        "sit",
        "ip6tnl",
        "erspan",
        "ifb",
        "vnic",
        "teredo",
        "isatap",
        "npcap",
        "wintun",
    ];
    BAD.iter().any(|b| n.contains(b))
}

fn lan_iface_score(name: &str) -> i32 {
    let n = name.to_ascii_lowercase();
    let mut s = 0;
    if n.contains("wi-fi")
        || n.contains("wifi")
        || n.contains("wlan")
        || n.contains("wireless")
        || n.starts_with("swlan")
        || n.starts_with("ap")
    {
        s -= 30;
    }
    if n.contains("ethernet")
        || n.contains("eth")
        || n.starts_with("en")
        || n.contains("rndis")
        || n.contains("usb")
    {
        s -= 20;
    }
    s
}

fn detect_local_ips() -> Vec<String> {
    let mut scored: Vec<(i32, std::net::IpAddr)> = Vec::new();
    let mut push = |score: i32, ip: std::net::IpAddr| {
        if !is_usable_lan_ip(&ip) {
            return;
        }
        if let Some(entry) = scored.iter_mut().find(|(_, existing)| *existing == ip) {
            if score < entry.0 {
                entry.0 = score;
            }
        } else {
            scored.push((score, ip));
        }
    };

    use network_interface::NetworkInterfaceConfig as _;
    let ifaces = network_interface::NetworkInterface::show().unwrap_or_default();

    // Primary egress route (Wi-Fi on phones, LAN on PCs). Only trust it when the
    // owning interface is not a virtual / tunnel adapter.
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip();
                let virtual_owner = ifaces
                    .iter()
                    .find(|iface| iface.addr.iter().any(|a| a.ip() == ip))
                    .map(|iface| iface.internal || is_virtual_iface_name(&iface.name))
                    .unwrap_or(false);
                if is_usable_lan_ip(&ip) && !virtual_owner {
                    push(-40 + i32::from(lan_ip_preference(&ip)), ip);
                }
            }
        }
    }

    // Enumerate real interfaces; skip internal / offline / virtual / dummy adapters
    // and link-local / protocol-assignment addresses.
    for iface in &ifaces {
        if iface.internal || is_virtual_iface_name(&iface.name) {
            continue;
        }
        let iface_score = lan_iface_score(&iface.name);
        for a in &iface.addr {
            let ip = a.ip();
            if !is_usable_lan_ip(&ip) {
                continue;
            }
            let family_score = match ip {
                std::net::IpAddr::V4(_) => 0,
                std::net::IpAddr::V6(_) => 30,
            };
            push(
                iface_score + family_score + i32::from(lan_ip_preference(&ip)),
                ip,
            );
        }
    }

    scored.sort_by_key(|(score, ip)| (*score, lan_ip_preference(ip)));
    scored.into_iter().map(|(_, ip)| ip.to_string()).collect()
}

fn device_display_name() -> String {
    #[cfg(target_os = "android")]
    {
        "Android Device".to_string()
    }
    #[cfg(not(target_os = "android"))]
    {
        for key in ["COMPUTERNAME", "HOSTNAME"] {
            if let Ok(v) = std::env::var(key) {
                let v = v.trim().to_string();
                if !v.is_empty() {
                    return v;
                }
            }
        }
        "ADM Device".to_string()
    }
}

#[tauri::command]
async fn get_data_usage(state: State<'_, AppState>) -> Result<DataUsageStats, String> {
    let mut rolled = false;
    let snap = {
        let mut guard = state.data_usage.write().await;
        let (dk, mk) = current_day_month_keys();
        if guard.day_key != dk {
            guard.wifi_bytes_today = 0;
            guard.cellular_bytes_today = 0;
            guard.day_key = dk;
            rolled = true;
        }
        if guard.month_key != mk {
            guard.wifi_bytes_month = 0;
            guard.cellular_bytes_month = 0;
            guard.month_key = mk;
            rolled = true;
        }
        guard.clone()
    };
    if rolled {
        save_data_usage(&state.data_dir, &snap);
    }
    Ok(snap)
}

#[tauri::command]
async fn reset_data_usage(state: State<'_, AppState>) -> Result<DataUsageStats, String> {
    let (dk, mk) = current_day_month_keys();
    let fresh = DataUsageStats {
        wifi_bytes_today: 0,
        cellular_bytes_today: 0,
        wifi_bytes_month: 0,
        cellular_bytes_month: 0,
        day_key: dk,
        month_key: mk,
    };
    *state.data_usage.write().await = fresh.clone();
    save_data_usage(&state.data_dir, &fresh);
    Ok(fresh)
}

#[tauri::command]
async fn record_data_usage(state: State<'_, AppState>, bytes_delta: u64) -> Result<(), String> {
    if bytes_delta == 0 {
        return Ok(());
    }
    let on_wifi = is_on_wifi(&state.data_dir);
    let mut guard = state.data_usage.write().await;
    let (dk, mk) = current_day_month_keys();
    if guard.day_key != dk {
        guard.wifi_bytes_today = 0;
        guard.cellular_bytes_today = 0;
        guard.day_key = dk;
    }
    if guard.month_key != mk {
        guard.wifi_bytes_month = 0;
        guard.cellular_bytes_month = 0;
        guard.month_key = mk;
    }
    if on_wifi {
        guard.wifi_bytes_today = guard.wifi_bytes_today.saturating_add(bytes_delta);
        guard.wifi_bytes_month = guard.wifi_bytes_month.saturating_add(bytes_delta);
    } else {
        guard.cellular_bytes_today = guard.cellular_bytes_today.saturating_add(bytes_delta);
        guard.cellular_bytes_month = guard.cellular_bytes_month.saturating_add(bytes_delta);
    }
    save_data_usage(&state.data_dir, &guard);
    Ok(())
}

#[tauri::command]
async fn get_handoff_status(state: State<'_, AppState>) -> Result<HandoffStatus, String> {
    let transfer_destination = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map(|s| s.transfer_destination)
        .unwrap_or_default();
    Ok(HandoffStatus {
        enabled: state
            .handoff_enabled
            .load(std::sync::atomic::Ordering::Relaxed),
        port: state.handoff_port,
        token: state.handoff_token.lock().unwrap().clone(),
        local_ips: detect_local_ips(),
        device_name: device_display_name(),
        transfer_destination,
    })
}

#[tauri::command]
async fn set_handoff_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<HandoffStatus, String> {
    let was_enabled = state
        .handoff_enabled
        .swap(enabled, std::sync::atomic::Ordering::SeqCst);
    if !enabled {
        if let Some(handle) = state.handoff_task.lock().await.take() {
            handle.abort();
            let _ = handle.await;
        }
        return get_handoff_status(state).await;
    }
    if enabled && !was_enabled {
        if let Some(handle) = state.handoff_task.lock().await.take() {
            handle.abort();
            let _ = handle.await;
        }
        let flag = state.handoff_enabled.clone();
        let token = state.handoff_token.lock().unwrap().clone();
        let port = state.handoff_port;
        let app_clone = app.clone();
        let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
            .await
            .map_err(|e| {
                flag.store(false, std::sync::atomic::Ordering::SeqCst);
                format!("Failed to start Device Transfer listener on port {port}: {e}")
            })?;
        let handle = tauri::async_runtime::spawn(async move {
            let conn_sem = Arc::new(tokio::sync::Semaphore::new(64));
            while flag.load(std::sync::atomic::Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let Ok(permit) = conn_sem.clone().try_acquire_owned() else {
                    use tokio::io::AsyncWriteExt as _;
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n",
                        )
                        .await;
                    continue;
                };
                let expected_token = token.clone();
                let app_req = app_clone.clone();
                tauri::async_runtime::spawn(async move {
                    let _permit = permit;
                    handle_handoff_connection(app_req, stream, expected_token).await;
                });
            }
        });
        *state.handoff_task.lock().await = Some(handle);
    }
    get_handoff_status(state).await
}

#[tauri::command]
async fn set_handoff_token(state: State<'_, AppState>) -> Result<HandoffStatus, String> {
    // Regenerate the 6-digit pairing code (PIN) used by Device Transfer.
    *state.handoff_token.lock().unwrap() = format!("{:06}", rand::random::<u32>() % 1_000_000);
    Ok(get_handoff_status(state).await?)
}

async fn handle_handoff_connection(
    app_req: AppHandle,
    mut stream: tokio::net::TcpStream,
    expected_token: String,
) {
    use tokio::io::AsyncReadExt as _;
    let mut buf = Vec::<u8>::with_capacity(8192);
    let mut tmp = [0u8; 8192];
    let max_header: usize = 16 * 1024;

    // Phase 1: read only through the end of headers with a short deadline.
    // Nothing past the header block is buffered before the token is verified.
    let header_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut header_end: Option<usize> = None;
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos + 4);
            break;
        }
        let rem = header_deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() || buf.len() >= max_header {
            break;
        }
        let Ok(Ok(n)) = tokio::time::timeout(rem, stream.read(&mut tmp)).await else {
            break;
        };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let Some(end) = header_end else {
        return;
    };
    let head = String::from_utf8_lossy(&buf[..end - 4]).to_string();
    let mut req_line = head.lines().next().unwrap_or("").split_whitespace();
    let method = req_line.next().unwrap_or("").to_ascii_uppercase();
    let target = req_line.next().unwrap_or("/").to_string();
    let (path, query_str) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    if method == "OPTIONS" {
        http_respond_cors_preflight(&mut stream).await;
        return;
    }
    let mut content_len: usize = 0;
    let mut hdr_token = String::new();
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if key.eq_ignore_ascii_case("x-adm-token") {
                hdr_token = v.trim().to_string();
            }
        }
    }
    // Authenticate BEFORE buffering or streaming any request body.
    if hdr_token.is_empty() || hdr_token != expected_token {
        http_respond(
            &mut stream,
            401,
            "application/json",
            br#"{"ok":false,"error":"Unauthorized: pairing code mismatch"}"#,
        )
        .await;
        return;
    }
    let query = parse_query(&query_str);

    if path == "/adm/ping" {
        let val = serde_json::json!({
            "ok": true,
            "name": device_display_name(),
            "port": 47832,
            "version": 2
        });
        http_respond_json(&mut stream, 200, &val).await;
        return;
    }

    if path == "/adm/upload" {
        let max_part: u64 = 8 * 1024 * 1024 * 1024;
        let size = query
            .get("size")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(content_len as u64);
        if content_len as u64 > max_part || size > max_part {
            http_respond_json(
                &mut stream,
                413,
                &serde_json::json!({ "error": "Upload part too large" }),
            )
            .await;
            return;
        }
        let leftover = &buf[end..buf.len()];
        let (status, val) =
            handle_adm_upload(app_req.clone(), &query, &mut stream, leftover, size).await;
        http_respond_json(&mut stream, status, &val).await;
        return;
    }

    // Buffer JSON bodies (offers, completion, abort, legacy handoff).
    let max_body: usize = if path == "/handoff" {
        128 * 1024 * 1024
    } else if path == "/adm/offer" {
        32 * 1024 * 1024
    } else {
        64 * 1024
    };
    if content_len > max_body {
        http_respond_json(
            &mut stream,
            413,
            &serde_json::json!({ "error": "Request body too large" }),
        )
        .await;
        return;
    }
    let body_secs = if path == "/handoff" && content_len > 131_072 {
        120
    } else {
        15
    };
    let body_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(body_secs);
    let target_len = end + content_len;
    while buf.len() < target_len {
        let rem = body_deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            break;
        }
        let Ok(Ok(n)) = tokio::time::timeout(rem, stream.read(&mut tmp)).await else {
            break;
        };
        if n == 0 {
            break;
        }
        let allow = target_len.saturating_sub(buf.len());
        buf.extend_from_slice(&tmp[..n.min(allow)]);
    }
    if buf.len() < target_len {
        http_respond_json(
            &mut stream,
            400,
            &serde_json::json!({ "error": "Incomplete request body" }),
        )
        .await;
        return;
    }
    let body_bytes = &buf[end..target_len];

    if path == "/adm/offer" {
        let (status, val) = handle_adm_offer(app_req.clone(), body_bytes).await;
        http_respond_json(&mut stream, status, &val).await;
        return;
    }
    if path == "/adm/complete" {
        let (status, val) = handle_adm_complete(app_req.clone(), &query).await;
        http_respond_json(&mut stream, status, &val).await;
        return;
    }
    if path == "/adm/abort" {
        let (status, val) = handle_adm_abort(app_req.clone(), &query).await;
        http_respond_json(&mut stream, status, &val).await;
        return;
    }

    if path == "/handoff" {
        let body = String::from_utf8_lossy(body_bytes).to_string();
        // Legacy base64 JSON file transfer (older ADM builds). New builds use
        // the streamed /adm/* protocol; kept only for backwards compatibility.
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(body.trim()) {
            if val.get("kind").and_then(|v| v.as_str()) == Some("files") {
                let st = app_req.state::<AppState>();
                let dest_root = PathBuf::from(current_transfer_destination(&st).await);
                let mut saved = 0usize;
                if let Some(arr) = val.get("files").and_then(|v| v.as_array()) {
                    for f in arr {
                        let rel = f
                            .get("relativePath")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let Some(safe_rel) = sanitize_transfer_rel_path(rel) else {
                            continue;
                        };
                        let parent_rel = safe_rel
                            .rsplit_once('/')
                            .map(|(p, _)| p.to_string())
                            .unwrap_or_default();
                        let target_dir = if parent_rel.is_empty() {
                            dest_root.clone()
                        } else {
                            dest_root.join(&parent_rel)
                        };
                        if let Some(b64) = f.get("dataBase64").and_then(|v| v.as_str()) {
                            if let Some(bytes) = base64_decode(b64) {
                                if tokio::fs::create_dir_all(&target_dir).await.is_ok() {
                                    let file_name = safe_rel
                                        .rsplit('/')
                                        .next()
                                        .unwrap_or("file")
                                        .to_string();
                                    if let Ok(target) =
                                        create_unique_receive_file(&target_dir, &file_name).await
                                    {
                                        if tokio::fs::write(&target, &bytes).await.is_ok() {
                                            saved += 1;
                                        }
                                    }
                                }
                            }
                        } else if f
                            .get("isDir")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false)
                        {
                            let _ = tokio::fs::create_dir_all(&target_dir).await;
                        }
                    }
                }
                let _ = app_req.emit("transfer-files-received", saved);
                http_respond(
                    &mut stream,
                    200,
                    "text/plain",
                    saved.to_string().as_bytes(),
                )
                .await;
                return;
            }
        }
        if let Ok(payload) = serde_json::from_str::<HandoffPayload>(body.trim()) {
            let _ = app_req.emit("handoff-received", payload.clone());
            if payload.is_torrent.unwrap_or(false)
                || payload
                    .url
                    .trim_start()
                    .to_lowercase()
                    .starts_with("magnet:")
            {
                let st = app_req.state::<AppState>();
                let _ = add_torrent(app_req.clone(), st, payload.url, None).await;
            } else {
                let st = app_req.state::<AppState>();
                let dest = current_transfer_destination(&st).await;
                let _ = create_download(
                    app_req.clone(),
                    st,
                    DownloadRequest {
                        url: payload.url,
                        filename: payload.filename,
                        destination: Some(dest),
                        connections: None,
                        priority: None,
                        headers: payload.headers,
                        wifi_only: false,
                        source_page: None,
                    },
                )
                .await;
            }
            http_respond(&mut stream, 200, "text/plain", b"ok").await;
        } else {
            http_respond_json(
                &mut stream,
                400,
                &serde_json::json!({ "error": "Invalid handoff payload" }),
            )
            .await;
        }
        return;
    }

    http_respond_json(
        &mut stream,
        404,
        &serde_json::json!({ "error": "Not found" }),
    )
    .await;
}

#[tauri::command]
async fn send_to_pc_handoff(
    target_host: String,
    token: String,
    payload: HandoffPayload,
) -> Result<(), String> {
    let clean = target_host.trim().trim_end_matches('/');
    let endpoint = if clean.starts_with("http://") || clean.starts_with("https://") {
        if clean.ends_with("/handoff") {
            clean.to_string()
        } else {
            format!("{clean}/handoff")
        }
    } else if clean.contains(':') {
        format!("http://{clean}/handoff")
    } else {
        format!("http://{clean}:47832/handoff")
    };
    let body_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(&endpoint)
        .header("X-ADM-Token", token.trim())
        .header("Content-Type", "application/json")
        .body(body_json)
        .send()
        .await
        .map_err(|e| format!("PC handoff failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("PC rejected handoff (HTTP {})", resp.status()));
    }
    Ok(())
}

fn http_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

async fn http_respond(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) {
    use tokio::io::AsyncWriteExt as _;
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: X-ADM-Token, Content-Type\r\n\r\n",
        status,
        http_reason(status),
        content_type,
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.shutdown().await;
}

async fn http_respond_json(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    value: &serde_json::Value,
) {
    let body = value.to_string();
    http_respond(stream, status, "application/json", body.as_bytes()).await;
}

async fn http_respond_cors_preflight(stream: &mut tokio::net::TcpStream) {
    use tokio::io::AsyncWriteExt as _;
    let _ = stream
        .write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: X-ADM-Token, Content-Type\r\n\r\n",
        )
        .await;
    let _ = stream.shutdown().await;
}

fn pct_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let h = (bytes[i + 1] as char).to_digit(16);
                let l = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (h, l) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{:02X}", c));
        }
    }
    out
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(pct_decode(k), pct_decode(v));
    }
    map
}

/// Normalizes an untrusted relative path from a transfer offer. Returns a
/// forward-slash separated path with no `.`/`..`/empty segments, no drive
/// letters, no NUL bytes. Used by both receiver path lookup and staging.
fn sanitize_transfer_rel_path(raw: &str) -> Option<String> {
    let replaced = raw.replace('\\', "/");
    if replaced.is_empty() || replaced.len() > 1024 || replaced.contains('\0') {
        return None;
    }
    if replaced.starts_with('/') {
        return None;
    }
    let mut segs: Vec<String> = Vec::new();
    for seg in replaced.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        if seg.contains(':') || seg.contains('*') || seg.contains('?') || seg.contains('"') || seg.contains('<') || seg.contains('>') || seg.contains('|') {
            return None;
        }
        // Windows trims trailing dots/spaces; reject to avoid alias tricks.
        if seg.ends_with('.') || seg.ends_with(' ') || seg.starts_with(' ') {
            return None;
        }
        if seg.len() > 200 {
            return None;
        }
        segs.push(seg.to_string());
    }
    if segs.is_empty() {
        return None;
    }
    Some(segs.join("/"))
}

fn split_transfer_ranges(total: u64, parts: usize) -> Vec<(u64, u64)> {
    let n = parts.max(1) as u64;
    if total == 0 {
        return vec![(0, 0)];
    }
    let n = n.min(total);
    let base = total / n;
    let rem = total % n;
    let mut out = Vec::with_capacity(n as usize);
    let mut offset = 0u64;
    for i in 0..n {
        let len = base + if i < rem { 1 } else { 0 };
        out.push((offset, len));
        offset += len;
    }
    out
}

async fn current_transfer_destination(state: &AppState) -> String {
    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .ok();
    let preferred = settings
        .as_ref()
        .map(|s| s.transfer_destination.trim().to_string())
        .unwrap_or_default();
    if !preferred.is_empty() {
        return preferred;
    }
    settings
        .map(|s| s.default_destination)
        .unwrap_or_else(|| state.default_dest.clone())
}

fn compute_folders_total(files: &[TransferFileInfo], empty_dirs: &[String]) -> usize {
    let mut dirs: std::collections::HashSet<String> = std::collections::HashSet::new();
    for f in files {
        let mut cur = f.relative_path.as_str();
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if !dirs.insert(parent.to_string()) {
                break;
            }
            cur = parent;
        }
    }
    for d in empty_dirs {
        let mut cur = d.as_str();
        loop {
            dirs.insert(cur.to_string());
            match cur.rsplit_once('/') {
                Some((parent, _)) => cur = parent,
                None => break,
            }
        }
    }
    dirs.len()
}

async fn create_unique_receive_file(dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let safe_name: String = filename
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '_' } else { c })
        .collect();
    let base = safe_destination_path(dir, &safe_name).map_err(|e| e.to_string())?;
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let ext = base
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for idx in 0..5000u32 {
        let candidate = if idx == 0 {
            base.clone()
        } else {
            dir.join(format!("{stem} ({idx}){ext}"))
        };
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
            .await
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "Cannot create '{}': {e}",
                    candidate.file_name().and_then(|n| n.to_str()).unwrap_or("file")
                ))
            }
        }
    }
    Err("Could not allocate a unique filename at destination".into())
}

async fn prepare_receive_session(
    state: &AppState,
    offer: &TransferOffer,
    dest: &str,
) -> Result<ActiveReceiveSession, String> {
    let is_saf = dest.starts_with("content://");
    let (stage_root, export_tree_uri, direct_root) = if is_saf {
        let stage = state.data_dir.join("transfer_stage").join(&offer.session_id);
        let _ = tokio::fs::remove_dir_all(&stage).await;
        tokio::fs::create_dir_all(&stage)
            .await
            .map_err(|e| format!("Cannot prepare staging folder: {e}"))?;
        (stage, Some(dest.to_string()), None)
    } else {
        let root = PathBuf::from(dest);
        if !root.exists() {
            tokio::fs::create_dir_all(&root)
                .await
                .map_err(|e| format!("Cannot create destination folder: {e}"))?;
        }
        if !root.is_dir() {
            return Err("Destination is not a folder".into());
        }
        let stage = state.data_dir.join("transfer_stage").join(&offer.session_id);
        (stage, None, Some(root))
    };

    let mut targets: HashMap<String, PathBuf> = HashMap::new();
    let mut created_files: Vec<PathBuf> = Vec::new();
    let mut file_sizes: HashMap<String, u64> = HashMap::new();
    let mut bytes_by_file: HashMap<String, u64> = HashMap::new();

    let prepare_result: Result<(), String> = async {
        for f in &offer.files {
            let rel = sanitize_transfer_rel_path(&f.relative_path)
                .ok_or_else(|| format!("Unsafe path in transfer: {}", f.relative_path))?;
            let (parent_rel, file_name) = match rel.rsplit_once('/') {
                Some((p, n)) => (Some(p.to_string()), n.to_string()),
                None => (None, rel.clone()),
            };
            let target = if let Some(root) = &direct_root {
                let dir = match &parent_rel {
                    Some(p) => root.join(p),
                    None => root.clone(),
                };
                tokio::fs::create_dir_all(&dir)
                    .await
                    .map_err(|e| format!("Cannot create folder '{p}': {e}", p = parent_rel.as_deref().unwrap_or("")))?;
                create_unique_receive_file(&dir, &file_name).await?
            } else {
                let staged = match &parent_rel {
                    Some(p) => stage_root.join(p).join(&file_name),
                    None => stage_root.join(&file_name),
                };
                if let Some(parent) = staged.parent() {
                    tokio::fs::create_dir_all(parent)
                        .await
                        .map_err(|e| format!("Cannot create staging folder: {e}"))?;
                }
                tokio::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&staged)
                    .await
                    .map_err(|e| format!("Cannot create staging file: {e}"))?;
                staged
            };
            targets.insert(rel.clone(), target.clone());
            created_files.push(target);
            file_sizes.insert(rel.clone(), f.size_bytes);
            bytes_by_file.insert(rel, 0);
        }
        for d in &offer.empty_dirs {
            let rel = sanitize_transfer_rel_path(d)
                .ok_or_else(|| format!("Unsafe folder in transfer: {d}"))?;
            let dir = if let Some(root) = &direct_root {
                root.join(&rel)
            } else {
                stage_root.join(&rel)
            };
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(|e| format!("Cannot create folder: {e}"))?;
        }
        Ok(())
    }
    .await;

    if let Err(e) = prepare_result {
        if is_saf {
            let _ = tokio::fs::remove_dir_all(&stage_root).await;
        } else {
            for p in &created_files {
                let _ = tokio::fs::remove_file(p).await;
            }
        }
        return Err(e);
    }

    let folders_total = compute_folders_total(&offer.files, &offer.empty_dirs);
    let total_bytes = offer.files.iter().map(|f| f.size_bytes).sum();
    let now = std::time::Instant::now();
    Ok(ActiveReceiveSession {
        session_id: offer.session_id.clone(),
        sender_name: offer.sender_name.clone(),
        mode: offer.mode.clone(),
        dest_display: dest.to_string(),
        stage_root,
        export_tree_uri,
        files: offer.files.clone(),
        folders_total,
        total_bytes,
        file_sizes,
        targets: std::sync::Mutex::new(targets),
        created_files: std::sync::Mutex::new(created_files),
        bytes_by_file: std::sync::Mutex::new(bytes_by_file),
        uploaded_files: std::sync::Mutex::new(std::collections::HashSet::new()),
        received_count: std::sync::atomic::AtomicUsize::new(0),
        total_count: offer.files.len(),
        total_bytes_received: std::sync::atomic::AtomicU64::new(0),
        failed: std::sync::Mutex::new(Vec::new()),
        started_at: now,
        last_emit: std::sync::Mutex::new(now - std::time::Duration::from_secs(1)),
        speed_state: std::sync::Mutex::new((now, 0, 0)),
        completed: std::sync::atomic::AtomicBool::new(false),
        saf_import: std::sync::Mutex::new(None),
        _guard: TransferActiveGuard::new(&ACTIVE_RECEIVE_TRANSFERS),
    })
}

fn build_receive_progress(
    sess: &ActiveReceiveSession,
    status: &str,
    error: Option<String>,
    current_path: Option<&str>,
) -> TransferUiProgress {
    let bytes_done: u64 = {
        let map = sess.bytes_by_file.lock().unwrap();
        map.values().copied().sum()
    };
    let now = std::time::Instant::now();
    let mut speed = 0u64;
    if status == "transferring" {
        let mut guard = sess.speed_state.lock().unwrap();
        let (last_t, last_bytes, last_speed) = *guard;
        speed = last_speed;
        if now.duration_since(last_t).as_secs_f64() >= 0.4 {
            let dt = now.duration_since(last_t).as_secs_f64().max(0.001);
            let inst = if bytes_done >= last_bytes {
                ((bytes_done - last_bytes) as f64 / dt) as u64
            } else {
                0
            };
            speed = if last_speed == 0 {
                inst
            } else {
                (last_speed * 2 + inst) / 3
            };
            *guard = (now, bytes_done, speed);
        }
    }
    let files_total = sess.files.len();
    let (file_index, file_name, file_bytes_done, file_size) = if let Some(p) = current_path {
        let idx = sess
            .files
            .iter()
            .position(|f| f.relative_path == p)
            .map(|i| i + 1)
            .unwrap_or(0);
        let done = sess
            .bytes_by_file
            .lock()
            .unwrap()
            .get(p)
            .copied()
            .unwrap_or(0);
        let size = sess.file_sizes.get(p).copied().unwrap_or(0);
        let name = p.rsplit('/').next().unwrap_or(p).to_string();
        (idx, name, done, size)
    } else if status == "completed" {
        (files_total, String::new(), 0, 0)
    } else {
        (0, String::new(), 0, 0)
    };
    TransferUiProgress {
        direction: "receive".to_string(),
        session_id: sess.session_id.clone(),
        peer_name: sess.sender_name.clone(),
        mode: sess.mode.clone(),
        status: status.to_string(),
        error,
        destination: Some(sess.dest_display.clone()),
        files_total,
        folders_total: sess.folders_total,
        total_bytes: sess.total_bytes.max(bytes_done),
        bytes_done,
        file_index,
        file_count: files_total,
        file_name,
        file_bytes_done,
        file_size,
        speed_bps: speed,
    }
}

fn emit_receive_progress(
    app: &AppHandle,
    sess: &ActiveReceiveSession,
    status: &str,
    error: Option<String>,
    current_path: Option<&str>,
) {
    let progress = build_receive_progress(sess, status, error, current_path);
    let _ = app.emit("transfer-receive-progress", progress);
}

fn bump_receive_bytes(sess: &ActiveReceiveSession, path: &str, n: u64) {
    if n == 0 {
        return;
    }
    let mut map = sess.bytes_by_file.lock().unwrap();
    let entry = map.entry(path.to_string()).or_insert(0);
    *entry = entry.saturating_add(n);
}

fn maybe_emit_receive_progress(app: &AppHandle, sess: &ActiveReceiveSession, path: &str) {
    let should_emit = {
        let mut last = sess.last_emit.lock().unwrap();
        let now = std::time::Instant::now();
        if now.duration_since(*last).as_millis() >= 120 {
            *last = now;
            true
        } else {
            false
        }
    };
    if should_emit {
        emit_receive_progress(app, sess, "transferring", None, Some(path));
    }
}

async fn handle_adm_offer(app: AppHandle, body: &[u8]) -> (u16, serde_json::Value) {
    let parsed: TransferOffer = match serde_json::from_slice(body) {
        Ok(o) => o,
        Err(e) => {
            return (
                400,
                serde_json::json!({ "accepted": false, "error": format!("Invalid transfer offer: {e}") }),
            )
        }
    };
    if parsed.session_id.is_empty()
        || parsed.session_id.len() > 80
        || !parsed
            .session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return (
            400,
            serde_json::json!({ "accepted": false, "error": "Invalid transfer session id" }),
        );
    }
    if parsed.files.is_empty() {
        return (
            400,
            serde_json::json!({ "accepted": false, "error": "Transfer contains no files" }),
        );
    }
    if parsed.files.len() > TRANSFER_MAX_OFFER_FILES {
        return (
            413,
            serde_json::json!({ "accepted": false, "error": format!("Too many files (limit {TRANSFER_MAX_OFFER_FILES})") }),
        );
    }
    let mut files: Vec<TransferFileInfo> = Vec::with_capacity(parsed.files.len());
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for f in &parsed.files {
        let Some(rel) = sanitize_transfer_rel_path(&f.relative_path) else {
            return (
                400,
                serde_json::json!({ "accepted": false, "error": format!("Unsafe file path in transfer: {}", f.relative_path) }),
            );
        };
        if !seen.insert(rel.clone()) {
            continue;
        }
        files.push(TransferFileInfo {
            relative_path: rel,
            size_bytes: f.size_bytes,
            is_empty_dir: false,
        });
    }
    let mut empty_dirs: Vec<String> = Vec::new();
    for d in &parsed.empty_dirs {
        if let Some(rel) = sanitize_transfer_rel_path(d) {
            if !empty_dirs.contains(&rel) {
                empty_dirs.push(rel);
            }
        }
    }
    let mode = match parsed.mode.as_str() {
        "single" | "multiple" | "folder" => parsed.mode.clone(),
        _ => "multiple".to_string(),
    };
    let total_bytes: u64 = files.iter().map(|f| f.size_bytes).sum();
    let sender_name = {
        let t = parsed.sender_name.trim();
        if t.is_empty() {
            "ADM Device".to_string()
        } else {
            t.chars().take(64).collect()
        }
    };
    let offer = TransferOffer {
        session_id: parsed.session_id.clone(),
        sender_name,
        files,
        empty_dirs,
        total_bytes,
        mode,
    };
    let st = app.state::<AppState>();
    let receiver_name = device_display_name();
    let (tx, rx) = tokio::sync::oneshot::channel::<TransferDecision>();
    {
        let mut pending = st.pending_transfer_sessions.lock().await;
        // Only one pending offer at a time: decline older ones so the UI is not flooded.
        let old_ids: Vec<String> = pending.keys().cloned().collect();
        for id in old_ids {
            if id != offer.session_id {
                if let Some(mut old) = pending.remove(&id) {
                    if let Some(tx_old) = old.decision.take() {
                        let _ = tx_old.send(TransferDecision {
                            accepted: false,
                            destination_path: None,
                            error: Some("Superseded by another incoming transfer".into()),
                        });
                    }
                }
            }
        }
        pending.insert(
            offer.session_id.clone(),
            PendingTransferSession {
                session_id: offer.session_id.clone(),
                sender_name: offer.sender_name.clone(),
                mode: offer.mode.clone(),
                files: offer.files.clone(),
                empty_dirs: offer.empty_dirs.clone(),
                total_bytes: offer.total_bytes,
                started_at: std::time::Instant::now(),
                decision: Some(tx),
            },
        );
    }
    let mut payload = serde_json::to_value(&offer).unwrap_or_default();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("receiverName".into(), serde_json::json!(receiver_name));
        obj.insert(
            "receiverDefaultDestination".into(),
            serde_json::json!(current_transfer_destination(&st).await),
        );
    }
    let _ = app.emit("transfer-offer-received", payload);

    let decision = tokio::time::timeout(std::time::Duration::from_secs(120), rx).await;
    match decision {
        Ok(Ok(d)) if d.accepted => {
            let dest = d.destination_path.unwrap_or_default();
            match prepare_receive_session(&st, &offer, &dest).await {
                Ok(session) => {
                    let sid = offer.session_id.clone();
                    let dest_display = session.dest_display.clone();
                    {
                        let mut active = st.active_transfer_sessions.lock().await;
                        active.insert(sid.clone(), Arc::new(session));
                    }
                    #[cfg(target_os = "android")]
                    start_android_foreground_service();
                    let active = st.active_transfer_sessions.lock().await;
                    if let Some(sess) = active.get(&sid) {
                        emit_receive_progress(&app, sess, "transferring", None, None);
                    }
                    (
                        200,
                        serde_json::json!({
                            "sessionId": sid,
                            "accepted": true,
                            "destinationPath": dest_display,
                            "receiverName": receiver_name
                        }),
                    )
                }
                Err(e) => (
                    200,
                    serde_json::json!({
                        "sessionId": offer.session_id,
                        "accepted": false,
                        "receiverName": receiver_name,
                        "error": format!("Receiver could not prepare destination: {e}")
                    }),
                ),
            }
        }
        Ok(Ok(d)) => {
            st.pending_transfer_sessions
                .lock()
                .await
                .remove(&offer.session_id);
            (
                200,
                serde_json::json!({
                    "sessionId": offer.session_id,
                    "accepted": false,
                    "receiverName": receiver_name,
                    "error": d.error.unwrap_or_else(|| "Declined by receiver".to_string())
                }),
            )
        }
        _ => {
            st.pending_transfer_sessions
                .lock()
                .await
                .remove(&offer.session_id);
            (
                200,
                serde_json::json!({
                    "sessionId": offer.session_id,
                    "accepted": false,
                    "receiverName": receiver_name,
                    "error": "No response from receiver (timed out after 2 minutes)"
                }),
            )
        }
    }
}

async fn handle_adm_upload(
    app: AppHandle,
    query: &HashMap<String, String>,
    stream: &mut tokio::net::TcpStream,
    leftover: &[u8],
    size: u64,
) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};
    let sid = query.get("session").cloned().unwrap_or_default();
    let rel = query.get("path").cloned().unwrap_or_default();
    let offset: u64 = query
        .get("offset")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let st = app.state::<AppState>();
    let sess = {
        let active = st.active_transfer_sessions.lock().await;
        active.get(&sid).cloned()
    };
    let Some(sess) = sess else {
        return (
            404,
            serde_json::json!({ "error": "Transfer session not found or already finished" }),
        );
    };
    let target = {
        let targets = sess.targets.lock().unwrap();
        targets.get(&rel).cloned()
    };
    let Some(target) = target else {
        return (
            400,
            serde_json::json!({ "error": "File was not part of the accepted transfer" }),
        );
    };
    let mut file = match tokio::fs::OpenOptions::new().write(true).open(&target).await {
        Ok(f) => f,
        Err(e) => {
            return (
                500,
                serde_json::json!({ "error": format!("Cannot open destination file: {e}") }),
            )
        }
    };
    if let Err(e) = file.seek(std::io::SeekFrom::Start(offset)).await {
        return (
            500,
            serde_json::json!({ "error": format!("Cannot seek destination file: {e}") }),
        );
    }
    let mut remaining = size;
    let mut buf = vec![0u8; 64 * 1024];
    if !leftover.is_empty() && remaining > 0 {
        let take = (leftover.len() as u64).min(remaining) as usize;
        if let Err(e) = file.write_all(&leftover[..take]).await {
            return (
                500,
                serde_json::json!({ "error": format!("Write failed: {e}") }),
            );
        }
        bump_receive_bytes(&sess, &rel, take as u64);
        maybe_emit_receive_progress(&app, &sess, &rel);
        remaining -= take as u64;
    }
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = match stream.read(&mut buf[..want]).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                return (
                    400,
                    serde_json::json!({ "error": format!("Upload stream error: {e}") }),
                )
            }
        };
        if let Err(e) = file.write_all(&buf[..n]).await {
            return (
                500,
                serde_json::json!({ "error": format!("Write failed: {e}") }),
            );
        }
        bump_receive_bytes(&sess, &rel, n as u64);
        maybe_emit_receive_progress(&app, &sess, &rel);
        remaining -= n as u64;
    }
    if remaining > 0 {
        return (
            400,
            serde_json::json!({ "error": format!("Upload interrupted: {remaining} bytes missing") }),
        );
    }
    if let Err(e) = file.flush().await {
        return (
            500,
            serde_json::json!({ "error": format!("Flush failed: {e}") }),
        );
    }
    let expected = sess.file_sizes.get(&rel).copied().unwrap_or(0);
    let received = sess
        .bytes_by_file
        .lock()
        .unwrap()
        .get(&rel)
        .copied()
        .unwrap_or(0);
    // Verify bytes_written == expected_size for this received file.
    if received != expected {
        // The file did not receive its full byte count: record it as failed.
        let mut failed = sess.failed.lock().unwrap();
        if !failed.contains(&rel) {
            failed.push(rel.clone());
        }
    }
    if received >= expected {
        // insert() returns true only the first time this file is fully received.
        if sess.uploaded_files.lock().unwrap().insert(rel.clone()) {
            sess.received_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            sess.total_bytes_received.fetch_add(expected, std::sync::atomic::Ordering::Relaxed);
        }
    }
    emit_receive_progress(&app, &sess, "transferring", None, Some(&rel));
    (200, serde_json::json!({ "ok": true }))
}

/// Final receive summary for a session: { ok, received, total, bytes, failed }.
fn receive_session_summary(sess: &ActiveReceiveSession) -> serde_json::Value {
    let failed = sess.failed.lock().unwrap().clone();
    let received_count = sess.received_count.load(std::sync::atomic::Ordering::Relaxed);
    let total_bytes_received = sess.total_bytes_received.load(std::sync::atomic::Ordering::Relaxed);
    let ok = received_count == sess.total_count && failed.is_empty();
    serde_json::json!({
        "ok": ok,
        "received": received_count,
        "total": sess.total_count,
        "bytes": total_bytes_received,
        "failed": failed,
    })
}

async fn cleanup_receive_session(sess: &ActiveReceiveSession) {
    if sess.export_tree_uri.is_some() {
        let _ = tokio::fs::remove_dir_all(&sess.stage_root).await;
    } else {
        let files: Vec<PathBuf> = sess.created_files.lock().unwrap().clone();
        for p in files {
            let _ = tokio::fs::remove_file(p).await;
        }
    }
}

async fn handle_adm_complete(app: AppHandle, query: &HashMap<String, String>) -> (u16, serde_json::Value) {
    let sid = query.get("session").cloned().unwrap_or_default();
    let st = app.state::<AppState>();
    let sess = {
        let active = st.active_transfer_sessions.lock().await;
        active.get(&sid).cloned()
    };
    let Some(sess) = sess else {
        return (
            404,
            serde_json::json!({ "error": "Transfer session not found or already finished" }),
        );
    };
    let uploaded = sess.uploaded_files.lock().unwrap().len();
    if uploaded < sess.files.len() {
        return (
            409,
            serde_json::json!({ "error": format!("Transfer incomplete: {uploaded} of {} files received", sess.files.len()) }),
        );
    }
    if let Some(tree_uri) = sess.export_tree_uri.clone() {
        emit_receive_progress(&app, &sess, "importing", None, None);
        let (tx, rx) = tokio::sync::oneshot::channel::<Result<usize, String>>();
        *sess.saf_import.lock().unwrap() = Some(tx);
        let _ = app.emit(
            "transfer-saf-import-request",
            serde_json::json!({
                "sessionId": sid,
                "treeUri": tree_uri,
                "stageRoot": sess.stage_root.to_string_lossy(),
            }),
        );
        let import_result = tokio::time::timeout(std::time::Duration::from_secs(1800), rx).await;
        match import_result {
            Ok(Ok(Ok(count))) => {
                let _ = tokio::fs::remove_dir_all(&sess.stage_root).await;
                let saved = count.max(sess.files.len());
                let dest_display = sess.dest_display.clone();
                sess.completed.store(true, std::sync::atomic::Ordering::SeqCst);
                {
                    let mut active = st.active_transfer_sessions.lock().await;
                    active.remove(&sid);
                }
                // Final summary before marking complete.
                let summary = receive_session_summary(&sess);
                emit_receive_progress(&app, &sess, "completed", None, None);
                let _ = app.emit("transfer-files-received", saved);
                return (
                    200,
                    serde_json::json!({ "destinationPath": dest_display, "savedFiles": saved, "summary": summary }),
                );
            }
            Ok(Ok(Err(e))) => {
                cleanup_receive_session(&sess).await;
                {
                    let mut active = st.active_transfer_sessions.lock().await;
                    active.remove(&sid);
                }
                emit_receive_progress(&app, &sess, "failed", Some(e.clone()), None);
                return (500, serde_json::json!({ "error": e }));
            }
            _ => {
                cleanup_receive_session(&sess).await;
                {
                    let mut active = st.active_transfer_sessions.lock().await;
                    active.remove(&sid);
                }
                let e = "Timed out saving files to the selected folder".to_string();
                emit_receive_progress(&app, &sess, "failed", Some(e.clone()), None);
                return (500, serde_json::json!({ "error": e }));
            }
        }
    }
    let saved = sess.files.len();
    let dest_display = sess.dest_display.clone();
    sess.completed.store(true, std::sync::atomic::Ordering::SeqCst);
    {
        let mut active = st.active_transfer_sessions.lock().await;
        active.remove(&sid);
    }
    // Final summary before marking complete.
    let summary = receive_session_summary(&sess);
    emit_receive_progress(&app, &sess, "completed", None, None);
    let _ = app.emit("transfer-files-received", saved);
    (
        200,
        serde_json::json!({ "destinationPath": dest_display, "savedFiles": saved, "summary": summary }),
    )
}

async fn handle_adm_abort(app: AppHandle, query: &HashMap<String, String>) -> (u16, serde_json::Value) {
    let sid = query.get("session").cloned().unwrap_or_default();
    let reason = query
        .get("reason")
        .cloned()
        .unwrap_or_else(|| "Transfer cancelled by sender".to_string());
    let st = app.state::<AppState>();
    // Cancel a pending (not yet accepted) offer too.
    if let Some(mut pending) = st.pending_transfer_sessions.lock().await.remove(&sid) {
        if let Some(tx) = pending.decision.take() {
            let _ = tx.send(TransferDecision {
                accepted: false,
                destination_path: None,
                error: Some(reason.clone()),
            });
        }
    }
    let sess = {
        let mut active = st.active_transfer_sessions.lock().await;
        active.remove(&sid)
    };
    if let Some(sess) = sess {
        cleanup_receive_session(&sess).await;
        emit_receive_progress(&app, &sess, "failed", Some(reason), None);
    }
    (200, serde_json::json!({ "ok": true }))
}

async fn await_cancel_or<F: std::future::Future>(
    cancel: &Arc<std::sync::atomic::AtomicBool>,
    fut: F,
) -> Result<F::Output, String> {
    tokio::pin!(fut);
    loop {
        tokio::select! {
            out = &mut fut => return Ok(out),
            _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Transfer cancelled".into());
                }
            }
        }
    }
}

fn spawn_stream_upload(
    client: reqwest::Client,
    url: String,
    token: String,
    content_len: u64,
    rx: tokio::sync::mpsc::Receiver<Result<bytes::Bytes, std::io::Error>>,
) -> tauri::async_runtime::JoinHandle<Result<(), String>> {
    tauri::async_runtime::spawn(async move {
        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        let body = reqwest::Body::wrap_stream(stream);
        let resp = client
            .post(&url)
            .header("X-ADM-Token", token)
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", content_len.to_string())
            .body(body)
            .send()
            .await
            .map_err(|e| format!("Upload failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let short: String = text.chars().take(200).collect();
            return Err(format!(
                "Receiver rejected upload (HTTP {}): {}",
                status.as_u16(),
                short
            ));
        }
        Ok(())
    })
}

fn normalize_transfer_target(host: &str, port: Option<u16>) -> Result<(String, u16), String> {
    let mut h = host.trim().trim_end_matches('/').to_string();
    for prefix in ["http://", "https://"] {
        if let Some(rest) = h.strip_prefix(prefix) {
            h = rest.to_string();
        }
    }
    if let Some((before, _)) = h.split_once('/') {
        h = before.to_string();
    }
    if h.is_empty() {
        return Err("Enter the other device's IP address first".into());
    }
    let mut p = port.unwrap_or(47832);
    if let Some(rest) = h.strip_prefix('[') {
        if let Some((inner, after)) = rest.split_once(']') {
            if let Some(port_str) = after.strip_prefix(':') {
                if let Ok(v) = port_str.parse::<u16>() {
                    p = v;
                }
            }
            h = inner.to_string();
        }
    } else if h.matches(':').count() == 1 {
        if let Some((ip, port_str)) = h.rsplit_once(':') {
            if let Ok(v) = port_str.parse::<u16>() {
                p = v;
                h = ip.to_string();
            }
        }
    }
    if p == 0 {
        p = 47832;
    }
    Ok((h, p))
}

fn transfer_base_url(host: &str, port: Option<u16>) -> Result<(String, String, u16), String> {
    let (h, p) = normalize_transfer_target(host, port)?;
    let url_host = if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]")
    } else {
        h.clone()
    };
    Ok((format!("http://{url_host}:{p}"), h, p))
}

#[tauri::command]
async fn transfer_ping(host: String, token: String, port: Option<u16>) -> Result<TransferPingResult, String> {
    let (base, _, p) = match transfer_base_url(&host, port) {
        Ok(v) => v,
        Err(e) => {
            return Ok(TransferPingResult {
                online: false,
                authorized: false,
                device_name: None,
                error: Some(e),
                port: port.unwrap_or(47832),
            })
        }
    };
    let client = match reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_millis(1800))
        .timeout(std::time::Duration::from_millis(2600))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return Ok(TransferPingResult {
                online: false,
                authorized: false,
                device_name: None,
                error: Some(e.to_string()),
                port: p,
            })
        }
    };
    match client
        .get(format!("{base}/adm/ping"))
        .header("X-ADM-Token", token.trim())
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status();
            if status.as_u16() == 401 {
                return Ok(TransferPingResult {
                    online: true,
                    authorized: false,
                    device_name: None,
                    error: Some("Online, but the pairing code does not match".into()),
                    port: p,
                });
            }
            if !status.is_success() {
                return Ok(TransferPingResult {
                    online: true,
                    authorized: false,
                    device_name: None,
                    error: Some(format!("Unexpected reply (HTTP {})", status.as_u16())),
                    port: p,
                });
            }
            let text = resp.text().await.unwrap_or_default();
            let val: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let name = val
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            Ok(TransferPingResult {
                online: true,
                authorized: true,
                device_name: name,
                error: None,
                port: p,
            })
        }
        Err(e) => {
            let msg = if e.is_timeout() {
                "Device did not respond (offline or wrong IP)".to_string()
            } else if e.is_connect() {
                "No Device Transfer receiver reachable at this address".to_string()
            } else {
                format!("Connection failed: {e}")
            };
            Ok(TransferPingResult {
                online: false,
                authorized: false,
                device_name: None,
                error: Some(msg),
                port: p,
            })
        }
    }
}

#[tauri::command]
async fn respond_transfer_offer(
    state: State<'_, AppState>,
    session_id: String,
    accept: bool,
    destination: Option<String>,
) -> Result<(), String> {
    let pending = state.pending_transfer_sessions.lock().await.remove(&session_id);
    let Some(mut session) = pending else {
        return Err("Transfer request is no longer pending".into());
    };
    if !accept {
        if let Some(tx) = session.decision.take() {
            let _ = tx.send(TransferDecision {
                accepted: false,
                destination_path: None,
                error: Some("Declined by receiver".into()),
            });
        }
        return Ok(());
    }
    let mut dest = destination.unwrap_or_default().trim().to_string();
    if dest.is_empty() {
        dest = current_transfer_destination(&state).await;
    }
    if dest.is_empty() {
        return Err("Choose a destination folder before accepting".into());
    }
    if !dest.starts_with("content://") {
        let p = PathBuf::from(&dest);
        if !p.exists() {
            if let Err(e) = tokio::fs::create_dir_all(&p).await {
                return Err(format!("Cannot create destination folder '{dest}': {e}"));
            }
        }
        if !p.is_dir() {
            return Err(format!("Destination '{dest}' is not a folder"));
        }
    }
    if let Some(tx) = session.decision.take() {
        let _ = tx.send(TransferDecision {
            accepted: true,
            destination_path: Some(dest),
            error: None,
        });
    }
    Ok(())
}

#[tauri::command]
async fn transfer_accept(
    state: State<'_, AppState>,
    session_id: String,
    destination_path: String,
) -> Result<TransferResponse, String> {
    respond_transfer_offer(state, session_id.clone(), true, Some(destination_path.clone())).await?;
    Ok(TransferResponse {
        session_id,
        accepted: true,
        destination_path: Some(destination_path),
        receiver_name: Some(device_display_name()),
        error: None,
    })
}

#[tauri::command]
async fn transfer_decline(state: State<'_, AppState>, session_id: String) -> Result<TransferResponse, String> {
    respond_transfer_offer(state, session_id.clone(), false, None).await?;
    Ok(TransferResponse {
        session_id,
        accepted: false,
        destination_path: None,
        receiver_name: Some(device_display_name()),
        error: None,
    })
}

#[tauri::command]
async fn transfer_saf_import_done(
    state: State<'_, AppState>,
    session_id: String,
    ok: bool,
    count: Option<usize>,
    error: Option<String>,
) -> Result<(), String> {
    let sess = {
        let active = state.active_transfer_sessions.lock().await;
        active.get(&session_id).cloned()
    };
    let Some(sess) = sess else {
        return Ok(());
    };
    let tx = sess.saf_import.lock().unwrap().take();
    if let Some(tx) = tx {
        if ok {
            let _ = tx.send(Ok(count.unwrap_or(0)));
        } else {
            let _ = tx.send(Err(error.unwrap_or_else(|| "Could not save files to the selected folder".into())));
        }
    }
    Ok(())
}

fn emit_send_progress(app: &AppHandle, progress: &TransferUiProgress) {
    let _ = app.emit("transfer-send-progress", progress);
}

async fn abort_send_session(app: &AppHandle, state: &AppState, session_id: &str) -> Result<(), String> {
    let meta = state.send_sessions.lock().await.remove(session_id);
    let upload = state.send_uploads.lock().await.remove(session_id);
    if let Some(mut upload) = upload {
        upload.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        for mut slot in upload.parts.drain(..) {
            slot.sender.take();
            if let Some(t) = slot.producer.take() {
                t.abort();
            }
            if let Some(t) = slot.task.take() {
                t.abort();
            }
        }
    }
    let _ = app;
    if let Some(meta) = meta {
        meta.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Ok(client) = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_millis(1500))
            .timeout(std::time::Duration::from_secs(3))
            .build()
        {
            let _ = client
                .post(format!(
                    "{}/adm/abort?session={}",
                    meta.target_host,
                    pct_encode(session_id)
                ))
                .header("X-ADM-Token", meta.token)
                .send()
                .await;
        }
    }
    Ok(())
}

#[tauri::command]
async fn transfer_cancel(app: AppHandle, state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    abort_send_session(&app, &state, &session_id).await
}

#[tauri::command]
async fn transfer_abort(app: AppHandle, state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    abort_send_session(&app, &state, &session_id).await
}

#[tauri::command]
async fn transfer_status(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<TransferProgressUpdate, String> {
    if let Some(meta) = state.send_sessions.lock().await.get(&session_id) {
        return Ok(TransferProgressUpdate {
            session_id: meta.offer.session_id.clone(),
            bytes_transferred: 0,
            speed_bps: 0,
            status: "sending".to_string(),
            error: None,
        });
    }
    if let Some(sess) = state.active_transfer_sessions.lock().await.get(&session_id).cloned() {
        let p = build_receive_progress(&sess, "transferring", None, None);
        return Ok(TransferProgressUpdate {
            session_id,
            bytes_transferred: p.bytes_done,
            speed_bps: p.speed_bps,
            status: "transferring".to_string(),
            error: None,
        });
    }
    if state.pending_transfer_sessions.lock().await.contains_key(&session_id) {
        return Ok(TransferProgressUpdate {
            session_id,
            bytes_transferred: 0,
            speed_bps: 0,
            status: "pending".to_string(),
            error: None,
        });
    }
    Err("Transfer session not found".to_string())
}

#[tauri::command]
async fn transfer_offer_request(
    app: AppHandle,
    state: State<'_, AppState>,
    host: String,
    token: String,
    port: Option<u16>,
    offer: TransferOffer,
    folders_total: usize,
) -> Result<TransferOfferReply, String> {
    let (base_url, _, _) = transfer_base_url(&host, port)?;
    let token = token.trim().to_string();
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let session_id = offer.session_id.clone();
    let peer_hint = host.trim().to_string();
    {
        let mut sessions = state.send_sessions.lock().await;
        sessions.insert(
            session_id.clone(),
            SendSessionMeta {
                offer: offer.clone(),
                target_host: base_url.clone(),
                token: token.clone(),
                folders_total,
                cancel: cancel.clone(),
            },
        );
    }
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(150))
        .build()
        .map_err(|e| e.to_string())?;
    let body = serde_json::to_string(&offer).map_err(|e| e.to_string())?;
    let result = client
        .post(format!("{base_url}/adm/offer"))
        .header("X-ADM-Token", &token)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await;
    let resp = match result {
        Ok(r) => r,
        Err(e) => {
            state.send_sessions.lock().await.remove(&session_id);
            let msg = if e.is_timeout() {
                "The other device did not respond".to_string()
            } else if e.is_connect() {
                format!("Could not connect to {peer_hint}. Check that Device Transfer is enabled on the other device and both are on the same Wi-Fi.")
            } else {
                format!("Could not reach {peer_hint}: {e}")
            };
            return Ok(TransferOfferReply {
                session_id: Some(session_id),
                accepted: false,
                destination_path: None,
                receiver_name: None,
                error: Some(msg),
            });
        }
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let parsed: TransferResponse = match serde_json::from_str(&text) {
        Ok(p) => p,
        Err(_) => TransferResponse {
            session_id: session_id.clone(),
            accepted: false,
            destination_path: None,
            receiver_name: None,
            error: Some(format!(
                "Unexpected reply from receiver (HTTP {}): {}",
                status.as_u16(),
                text.chars().take(160).collect::<String>()
            )),
        },
    };
    if !parsed.accepted {
        state.send_sessions.lock().await.remove(&session_id);
        return Ok(TransferOfferReply {
            session_id: Some(session_id),
            accepted: false,
            destination_path: None,
            receiver_name: parsed.receiver_name,
            error: Some(parsed.error.unwrap_or_else(|| "Declined by receiver".into())),
        });
    }
    let cancelled = cancel.load(std::sync::atomic::Ordering::SeqCst)
        || !state.send_sessions.lock().await.contains_key(&session_id);
    if cancelled {
        let _ = client
            .post(format!("{base_url}/adm/abort?session={}", pct_encode(&session_id)))
            .header("X-ADM-Token", &token)
            .send()
            .await;
        state.send_sessions.lock().await.remove(&session_id);
        return Ok(TransferOfferReply {
            session_id: Some(session_id),
            accepted: false,
            destination_path: None,
            receiver_name: parsed.receiver_name,
            error: Some("Transfer cancelled".into()),
        });
    }
    let peer_name = parsed
        .receiver_name
        .clone()
        .unwrap_or_else(|| "Remote device".to_string());
    let progress = TransferUiProgress {
        direction: "send".to_string(),
        session_id: session_id.clone(),
        peer_name,
        mode: offer.mode.clone(),
        status: "transferring".to_string(),
        error: None,
        destination: parsed.destination_path.clone(),
        files_total: offer.files.len(),
        folders_total,
        total_bytes: offer.total_bytes,
        bytes_done: 0,
        file_index: 0,
        file_count: offer.files.len(),
        file_name: String::new(),
        file_bytes_done: 0,
        file_size: 0,
        speed_bps: 0,
    };
    emit_send_progress(&app, &progress);
    Ok(TransferOfferReply {
        session_id: Some(session_id),
        accepted: true,
        destination_path: parsed.destination_path,
        receiver_name: parsed.receiver_name,
        error: None,
    })
}

#[tauri::command]
async fn transfer_upload_begin(
    state: State<'_, AppState>,
    session_id: String,
    file_index: usize,
    relative_path: String,
    file_size: u64,
) -> Result<TransferUploadBegin, String> {
    let (base_url, token, cancel, base_bytes_done) = {
        let sessions = state.send_sessions.lock().await;
        let meta = sessions
            .get(&session_id)
            .ok_or_else(|| "Send session not found".to_string())?;
        (meta.target_host.clone(), meta.token.clone(), meta.cancel.clone(), 0u64)
    };
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Transfer cancelled".into());
    }
    let ranges = split_transfer_ranges(
        file_size,
        if file_size >= TRANSFER_PARALLEL_THRESHOLD {
            TRANSFER_PARALLEL_PARTS
        } else {
            1
        },
    );
    let parts_count = ranges.len();
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(3600))
        .build()
        .map_err(|e| e.to_string())?;
    let bytes_sent = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut slots: Vec<SendPartSlot> = Vec::with_capacity(parts_count);
    let mut part_infos: Vec<TransferPartInfo> = Vec::with_capacity(parts_count);
    for (part_idx, (offset, length)) in ranges.iter().enumerate() {
        let url = format!(
            "{base_url}/adm/upload?session={}&path={}&part={}&parts={}&offset={}&size={}",
            pct_encode(&session_id),
            pct_encode(&relative_path),
            part_idx,
            parts_count,
            offset,
            length
        );
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(8);
        let task = spawn_stream_upload(client.clone(), url, token.clone(), *length, rx);
        slots.push(SendPartSlot {
            sender: Some(tx),
            task: Some(task),
            producer: None,
        });
        part_infos.push(TransferPartInfo {
            part: part_idx,
            offset: *offset,
            length: *length,
        });
    }
    let mut uploads = state.send_uploads.lock().await;
    uploads.insert(
        session_id,
        ActiveSendUpload {
            parts: slots,
            source: "js".to_string(),
            file_index,
            relative_path,
            file_size,
            base_bytes_done,
            bytes_sent,
            cancel,
        },
    );
    Ok(TransferUploadBegin {
        source: "js".to_string(),
        parts: part_infos,
    })
}

#[tauri::command]
async fn transfer_upload_chunk(
    state: State<'_, AppState>,
    session_id: String,
    part: usize,
    data_b64: String,
) -> Result<usize, String> {
    let bytes = base64_decode(&data_b64).ok_or_else(|| "Invalid chunk encoding".to_string())?;
    let len = bytes.len();
    let sender = {
        let uploads = state.send_uploads.lock().await;
        let upload = uploads
            .get(&session_id)
            .ok_or_else(|| "Upload session is no longer active".to_string())?;
        if upload.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Transfer cancelled".into());
        }
        upload
            .parts
            .get(part)
            .and_then(|s| s.sender.clone())
            .ok_or_else(|| "Upload part is no longer active".to_string())?
    };
    sender
        .send(Ok(bytes::Bytes::from(bytes)))
        .await
        .map_err(|_| "Receiver connection closed while sending".to_string())?;
    Ok(len)
}

#[tauri::command]
async fn transfer_upload_file_done(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    file_index: usize,
    relative_path: String,
    bytes_done: u64,
) -> Result<(), String> {
    let upload = state.send_uploads.lock().await.remove(&session_id);
    if let Some(mut upload) = upload {
        let upload_file_size = upload.file_size;
        let mut first_err: Option<String> = None;
        for mut slot in upload.parts.drain(..) {
            slot.sender.take();
            if let Some(t) = slot.producer.take() {
                if let Ok(Err(e)) = t.await {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
            if let Some(t) = slot.task.take() {
                match t.await {
                    Ok(Err(e)) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(format!("Upload task failed: {e}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
        let _ = (&app, file_index, relative_path, bytes_done, upload_file_size);
    }
    Ok(())
}

#[tauri::command]
async fn transfer_finish(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<TransferFinishInfo, String> {
    let meta = {
        let sessions = state.send_sessions.lock().await;
        sessions.get(&session_id).map(|m| {
            (
                m.target_host.clone(),
                m.token.clone(),
                m.offer.clone(),
                m.folders_total,
                m.cancel.clone(),
            )
        })
    };
    let Some((base_url, token, offer, folders_total, cancel)) = meta else {
        return Err("Send session not found".to_string());
    };
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(1800))
        .build()
        .map_err(|e| e.to_string())?;
    let req = client
        .post(format!("{base_url}/adm/complete?session={}", pct_encode(&session_id)))
        .header("X-ADM-Token", &token)
        .send();
    let resp = match await_cancel_or(&cancel, req).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(format!("Finalizing transfer failed: {e}")),
        Err(e) => return Err(e),
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let val: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Receiver could not finalize transfer (HTTP {})", status.as_u16()));
        return Err(msg);
    }
    let saved_files = val
        .get("savedFiles")
        .and_then(|v| v.as_u64())
        .unwrap_or(offer.files.len() as u64) as usize;
    let destination_path = val
        .get("destinationPath")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    state.send_sessions.lock().await.remove(&session_id);
    let _ = (&app, folders_total);
    Ok(TransferFinishInfo {
        destination_path,
        saved_files,
    })
}

fn unique_transfer_file_name(used: &mut HashMap<String, usize>, name: &str) -> String {
    let lower = name.to_lowercase();
    let count = used.entry(lower).or_insert(0);
    *count += 1;
    if *count == 1 {
        return name.to_string();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    format!("{stem} ({}){ext}", *count)
}

fn build_files_manifest(paths: Vec<String>) -> Result<NativePickManifest, String> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut files: Vec<NativeSendEntry> = Vec::new();
    let mut total_bytes = 0u64;
    for p in paths {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let meta = std::fs::metadata(&path).map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;
        if !meta.is_file() {
            continue;
        }
        if files.len() >= TRANSFER_MAX_OFFER_FILES {
            return Err(format!("Too many files selected (limit {TRANSFER_MAX_OFFER_FILES})"));
        }
        let raw_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let rel = unique_transfer_file_name(&mut used, &raw_name);
        let size = meta.len();
        total_bytes += size;
        files.push(NativeSendEntry {
            relative_path: rel,
            size_bytes: size,
            local_path: path.to_string_lossy().to_string(),
        });
    }
    if files.is_empty() {
        return Err("No files selected".into());
    }
    let mode = if files.len() == 1 { "single" } else { "multiple" };
    Ok(NativePickManifest {
        mode: mode.to_string(),
        root_name: String::new(),
        files,
        empty_dirs: Vec::new(),
        total_bytes,
    })
}

fn build_folder_manifest(folder: &str) -> Result<NativePickManifest, String> {
    let root = PathBuf::from(folder);
    if !root.is_dir() {
        return Err(format!("'{}' is not a folder", root.display()));
    }
    let root_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "Folder".to_string());
    let mut files: Vec<NativeSendEntry> = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    let mut dir_has_content: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut stack: Vec<(PathBuf, String)> = vec![(root.clone(), root_name.clone())];
    let mut total_bytes = 0u64;
    while let Some((dir, rel)) = stack.pop() {
        let rd = std::fs::read_dir(&dir)
            .map_err(|e| format!("Cannot read folder '{}': {e}", dir.display()))?;
        let mut has_child = false;
        for ent in rd.flatten() {
            let Ok(ft) = ent.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name == "." || name == ".." {
                continue;
            }
            let child_rel = format!("{rel}/{name}");
            if ft.is_dir() {
                has_child = true;
                dirs.push(child_rel.clone());
                stack.push((ent.path(), child_rel));
            } else if ft.is_file() {
                has_child = true;
                if files.len() >= TRANSFER_MAX_OFFER_FILES {
                    return Err(format!("Too many files in folder (limit {TRANSFER_MAX_OFFER_FILES})"));
                }
                let size = ent.metadata().map(|m| m.len()).unwrap_or(0);
                total_bytes += size;
                files.push(NativeSendEntry {
                    relative_path: child_rel,
                    size_bytes: size,
                    local_path: ent.path().to_string_lossy().to_string(),
                });
            }
        }
        if has_child {
            let mut cur = rel.as_str();
            loop {
                if !dir_has_content.insert(cur.to_string()) {
                    break;
                }
                match cur.rsplit_once('/') {
                    Some((parent, _)) => cur = parent,
                    None => break,
                }
            }
        }
    }
    let empty_dirs: Vec<String> = dirs
        .into_iter()
        .filter(|d| !dir_has_content.contains(d))
        .collect();
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(NativePickManifest {
        mode: "folder".to_string(),
        root_name,
        files,
        empty_dirs,
        total_bytes,
    })
}

#[tauri::command]
async fn pick_transfer_send_files() -> Result<NativePickManifest, String> {
    #[cfg(target_os = "windows")]
    {
        let paths = tauri::async_runtime::spawn_blocking(|| -> Result<Vec<String>, String> {
            use std::process::Command;
            let script = "Add-Type -AssemblyName System.Windows.Forms; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = 'Select Files to Send'; $d.Multiselect = $true; $d.CheckFileExists = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileNames | ForEach-Object { Write-Output $_ } }";
            let output = Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", script])
                .output()
                .map_err(|e| format!("Could not open file picker: {e}"))?;
            let text = String::from_utf8_lossy(&output.stdout).to_string();
            let list: Vec<String> = text
                .lines()
                .map(|l| l.trim().trim_end_matches('\r').to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if list.is_empty() {
                return Err("No files selected".into());
            }
            Ok(list)
        })
        .await
        .map_err(|e| format!("File picker failed: {e}"))??;
        return build_files_manifest(paths);
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Native file picker is not available on this platform".into())
    }
}

#[tauri::command]
async fn pick_transfer_send_folder() -> Result<NativePickManifest, String> {
    #[cfg(target_os = "windows")]
    {
        let folder = tauri::async_runtime::spawn_blocking(|| -> Result<String, String> {
            use std::process::Command;
            let script = "Add-Type -AssemblyName System.Windows.Forms; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select Folder to Send'; $d.ShowNewFolderButton = $false; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.SelectedPath }";
            let output = Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", script])
                .output()
                .map_err(|e| format!("Could not open folder picker: {e}"))?;
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if path.is_empty() {
                return Err("No folder selected".into());
            }
            Ok(path)
        })
        .await
        .map_err(|e| format!("Folder picker failed: {e}"))??;
        let manifest = tauri::async_runtime::spawn_blocking(move || build_folder_manifest(&folder))
            .await
            .map_err(|e| format!("Folder scan failed: {e}"))??;
        return Ok(manifest);
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Native folder picker is not available on this platform".into())
    }
}

async fn run_native_send(
    app: AppHandle,
    base_url: String,
    token: String,
    offer: TransferOffer,
    manifest: NativePickManifest,
    folders_total: usize,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> Result<(Option<String>, usize), String> {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(3600))
        .build()
        .map_err(|e| e.to_string())?;
    let files_total = offer.files.len();
    let total_bytes = offer.total_bytes;
    let mut progress = TransferUiProgress {
        direction: "send".to_string(),
        session_id: offer.session_id.clone(),
        peer_name: "Remote device".to_string(),
        mode: offer.mode.clone(),
        status: "waiting".to_string(),
        error: None,
        destination: None,
        files_total,
        folders_total,
        total_bytes,
        bytes_done: 0,
        file_index: 0,
        file_count: files_total,
        file_name: String::new(),
        file_bytes_done: 0,
        file_size: 0,
        speed_bps: 0,
    };
    emit_send_progress(&app, &progress);
    let offer_body = serde_json::to_string(&offer).map_err(|e| e.to_string())?;
    let req = client
        .post(format!("{base_url}/adm/offer"))
        .header("X-ADM-Token", &token)
        .header("Content-Type", "application/json")
        .body(offer_body)
        .send();
    let resp = match await_cancel_or(&cancel, req).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            let msg = if e.is_timeout() {
                "The other device did not respond".to_string()
            } else if e.is_connect() {
                "Could not connect to the other device. Check that Device Transfer is enabled there and both devices are on the same Wi-Fi.".to_string()
            } else {
                format!("Could not reach the other device: {e}")
            };
            progress.status = "failed".into();
            progress.error = Some(msg.clone());
            emit_send_progress(&app, &progress);
            return Err(msg);
        }
        Err(e) => {
            progress.status = "failed".into();
            progress.error = Some(e.clone());
            emit_send_progress(&app, &progress);
            return Err(e);
        }
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let parsed: TransferResponse = serde_json::from_str(&text).unwrap_or(TransferResponse {
        session_id: offer.session_id.clone(),
        accepted: false,
        destination_path: None,
        receiver_name: None,
        error: Some(format!(
            "Unexpected reply from receiver (HTTP {}): {}",
            status.as_u16(),
            text.chars().take(160).collect::<String>()
        )),
    });
    if !parsed.accepted {
        let err = parsed.error.unwrap_or_else(|| "Transfer was declined".into());
        progress.status = if err.to_lowercase().contains("declin") {
            "declined".into()
        } else {
            "failed".into()
        };
        progress.error = Some(err.clone());
        emit_send_progress(&app, &progress);
        return Err(err);
    }
    let peer = parsed
        .receiver_name
        .clone()
        .unwrap_or_else(|| "Remote device".to_string());
    let remote_dest = parsed.destination_path.clone();
    progress.peer_name = peer.clone();
    progress.destination = remote_dest.clone();
    progress.status = "transferring".into();
    emit_send_progress(&app, &progress);

    let mut base_done: u64 = 0;
    let mut last_speed: u64 = 0;
    let mut speed_t = std::time::Instant::now();
    let mut last_bytes = 0u64;
    for (idx, entry) in manifest.files.iter().enumerate() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Transfer cancelled".into());
        }
        let ranges = split_transfer_ranges(
            entry.size_bytes,
            if entry.size_bytes >= TRANSFER_PARALLEL_THRESHOLD {
                TRANSFER_PARALLEL_PARTS
            } else {
                1
            },
        );
        let parts_count = ranges.len();
        let bytes_sent = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut tasks: Vec<(
            Option<tauri::async_runtime::JoinHandle<Result<(), String>>>,
            tauri::async_runtime::JoinHandle<Result<(), String>>,
        )> = Vec::new();
        for (part_idx, (offset, length)) in ranges.iter().enumerate() {
            let offset_v = *offset;
            let length_v = *length;
            let url = format!(
                "{base_url}/adm/upload?session={}&path={}&part={}&parts={}&offset={}&size={}",
                pct_encode(&offer.session_id),
                pct_encode(&entry.relative_path),
                part_idx,
                parts_count,
                offset_v,
                length_v
            );
            let (tx, rx) = tokio::sync::mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(8);
            let consumer = spawn_stream_upload(client.clone(), url, token.clone(), length_v, rx);
            let path_for_task = PathBuf::from(&entry.local_path);
            let rel_for_task = entry.relative_path.clone();
            let cancel_p = cancel.clone();
            let sent = bytes_sent.clone();
            let producer = tauri::async_runtime::spawn(async move {
                use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
                let mut f = tokio::fs::File::open(&path_for_task)
                    .await
                    .map_err(|e| format!("Cannot open '{}': {e}", path_for_task.display()))?;
                f.seek(std::io::SeekFrom::Start(offset_v))
                    .await
                    .map_err(|e| e.to_string())?;
                let mut remaining = length_v;
                let mut buf = vec![0u8; 256 * 1024];
                while remaining > 0 {
                    if cancel_p.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("Transfer cancelled".into());
                    }
                    let want = remaining.min(buf.len() as u64) as usize;
                    let n = f.read(&mut buf[..want]).await.map_err(|e| e.to_string())?;
                    if n == 0 {
                        return Err(format!("File '{rel_for_task}' changed during transfer"));
                    }
                    tx.send(Ok(bytes::Bytes::copy_from_slice(&buf[..n])))
                        .await
                        .map_err(|_| "Upload stream closed".to_string())?;
                    sent.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
                    remaining -= n as u64;
                }
                Ok(())
            });
            tasks.push((Some(producer), consumer));
        }
        let (done_tx, mut done_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
        tauri::async_runtime::spawn(async move {
            let mut first_err: Option<String> = None;
            for (prod, cons) in tasks {
                if let Some(p) = prod {
                    if let Ok(Err(e)) = p.await {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                }
                match cons.await {
                    Ok(Err(e)) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(format!("Upload task failed: {e}"));
                        }
                    }
                    _ => {}
                }
            }
            let _ = done_tx.send(match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            });
        });
        let mut cancelled_at: Option<std::time::Instant> = None;
        let file_res: Result<(), String> = loop {
            tokio::select! {
                res = &mut done_rx => {
                    break match res {
                        Ok(r) => r,
                        Err(_) => Err("Upload task stopped unexpectedly".into()),
                    };
                }
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        let started = *cancelled_at.get_or_insert_with(std::time::Instant::now);
                        if started.elapsed() > std::time::Duration::from_secs(2) {
                            break Err("Transfer cancelled".into());
                        }
                    }
                    let sent = bytes_sent.load(std::sync::atomic::Ordering::Relaxed);
                    let done = base_done + sent;
                    let now = std::time::Instant::now();
                    let dt = now.duration_since(speed_t).as_secs_f64();
                    let mut speed = last_speed;
                    if dt >= 0.4 {
                        let inst = if done >= last_bytes {
                            ((done - last_bytes) as f64 / dt) as u64
                        } else {
                            0
                        };
                        speed = if last_speed == 0 {
                            inst
                        } else {
                            (last_speed * 2 + inst) / 3
                        };
                        last_speed = speed;
                        last_bytes = done;
                        speed_t = now;
                    }
                    progress.bytes_done = done;
                    progress.file_index = idx + 1;
                    progress.file_name = entry.relative_path.clone();
                    progress.file_bytes_done = sent;
                    progress.file_size = entry.size_bytes;
                    progress.speed_bps = speed;
                    progress.status = "transferring".into();
                    emit_send_progress(&app, &progress);
                }
            }
        };
        file_res?;
        base_done += entry.size_bytes;
    }
    let req = client
        .post(format!("{base_url}/adm/complete?session={}", pct_encode(&offer.session_id)))
        .header("X-ADM-Token", &token)
        .send();
    let resp = match await_cancel_or(&cancel, req).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(format!("Finalizing transfer failed: {e}")),
        Err(e) => return Err(e),
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let val: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if !status.is_success() {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Receiver could not finalize transfer (HTTP {})", status.as_u16()));
        return Err(msg);
    }
    let saved = val
        .get("savedFiles")
        .and_then(|v| v.as_u64())
        .unwrap_or(files_total as u64) as usize;
    let dest = val
        .get("destinationPath")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or(remote_dest);
    progress.status = "completed".into();
    progress.bytes_done = total_bytes;
    progress.file_index = files_total;
    progress.file_name = String::new();
    progress.file_bytes_done = 0;
    progress.file_size = 0;
    progress.speed_bps = 0;
    progress.destination = dest.clone();
    emit_send_progress(&app, &progress);
    Ok((dest, saved))
}

#[tauri::command]
async fn transfer_start_send(
    app: AppHandle,
    state: State<'_, AppState>,
    host: String,
    token: String,
    port: Option<u16>,
    manifest: NativePickManifest,
) -> Result<String, String> {
    if manifest.files.is_empty() {
        return Err("No files selected".to_string());
    }
    if manifest.files.len() > TRANSFER_MAX_OFFER_FILES {
        return Err(format!("Too many files (limit {TRANSFER_MAX_OFFER_FILES})"));
    }
    let (base_url, _, _) = transfer_base_url(&host, port)?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err("Pairing code is missing".into());
    }
    let session_id = uuid::Uuid::new_v4().simple().to_string();
    let files: Vec<TransferFileInfo> = manifest
        .files
        .iter()
        .map(|e| TransferFileInfo {
            relative_path: e.relative_path.clone(),
            size_bytes: e.size_bytes,
            is_empty_dir: false,
        })
        .collect();
    let mode = match manifest.mode.as_str() {
        "single" | "multiple" | "folder" => manifest.mode.clone(),
        _ => "multiple".to_string(),
    };
    let total_bytes: u64 = files.iter().map(|f| f.size_bytes).sum();
    let offer = TransferOffer {
        session_id: session_id.clone(),
        sender_name: device_display_name(),
        files,
        empty_dirs: manifest.empty_dirs.clone(),
        total_bytes,
        mode,
    };
    let folders_total = compute_folders_total(&offer.files, &offer.empty_dirs);
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut sessions = state.send_sessions.lock().await;
        sessions.insert(
            session_id.clone(),
            SendSessionMeta {
                offer: offer.clone(),
                target_host: base_url.clone(),
                token: token.clone(),
                folders_total,
                cancel: cancel.clone(),
            },
        );
    }
    #[cfg(target_os = "android")]
    start_android_foreground_service();
    let app_task = app.clone();
    let sessions_ref = state.send_sessions.clone();
    let sid_task = session_id.clone();
    let offer_task = offer.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = TransferActiveGuard::new(&ACTIVE_SEND_TRANSFERS);
        let result = run_native_send(
            app_task.clone(),
            base_url,
            token,
            offer_task.clone(),
            manifest,
            folders_total,
            cancel,
        )
        .await;
        sessions_ref.lock().await.remove(&sid_task);
        if let Err(e) = result {
            let lower = e.to_lowercase();
            let status = if lower.contains("declin") {
                "declined"
            } else if lower.contains("cancel") {
                "failed"
            } else {
                "failed"
            };
            let progress = TransferUiProgress {
                direction: "send".to_string(),
                session_id: sid_task,
                peer_name: "Remote device".to_string(),
                mode: offer_task.mode.clone(),
                status: status.to_string(),
                error: Some(e),
                destination: None,
                files_total: offer_task.files.len(),
                folders_total,
                total_bytes: offer_task.total_bytes,
                bytes_done: 0,
                file_index: 0,
                file_count: offer_task.files.len(),
                file_name: String::new(),
                file_bytes_done: 0,
                file_size: 0,
                speed_bps: 0,
            };
            emit_send_progress(&app_task, &progress);
        }
    });
    Ok(session_id)
}

#[tauri::command]
async fn pause_all_transfers(state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.engine.pause_all().await;
    let _ = state.torrents.pause_all().await;
    Ok(())
}

#[tauri::command]
async fn resume_all_transfers(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let mut queued_any = false;
    if let Ok(list) = state.engine.storage.list_downloads().await {
        let meta = state.download_meta.read().await;
        for mut job in list {
            if matches!(job.status, DownloadStatus::Paused | DownloadStatus::Failed) {
                job.status = DownloadStatus::Queued;
                job.error = None;
                let _ = state.engine.storage.upsert_download(&job).await;
                let m = meta.get(&job.id);
                let _ = app.emit("download-progress", enrich_download(job, m));
                queued_any = true;
            }
        }
    }
    if queued_any {
        pump_download_queue(
            app,
            Arc::clone(&state.engine),
            state.data_dir.clone(),
            state.default_dest.clone(),
            Arc::clone(&state.download_meta),
            Arc::clone(&state.media_pause_flags),
        )
        .await;
    }
    let _ = state.torrents.resume_all().await;
    Ok(())
}

#[tauri::command]
async fn clear_completed_downloads(state: State<'_, AppState>) -> Result<(), String> {
    state
        .engine
        .clear_completed()
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(mut map) = live_progress_map().lock() {
        map.retain(|_, d| d.status != DownloadStatus::Completed);
    }
    Ok(())
}

#[tauri::command]
async fn list_bookmarks(state: State<'_, AppState>) -> Result<Vec<(String, String)>, String> {
    state
        .engine
        .storage
        .list_bookmarks()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_bookmark(
    state: State<'_, AppState>,
    url: String,
    title: String,
) -> Result<(), String> {
    let parsed = validate_download_url(&url).map_err(|e| e.to_string())?;
    state
        .engine
        .storage
        .add_bookmark(parsed.as_str(), &title)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_bookmark(state: State<'_, AppState>, url: String) -> Result<(), String> {
    state
        .engine
        .storage
        .remove_bookmark(&url)
        .await
        .map_err(|e| e.to_string())
}

// Popunder/ad-redirect URL patterns that must never end up in browser history.
fn is_popunder_url(url: &str) -> bool {
    let low = url.trim().to_ascii_lowercase();
    low.contains("/afu.php") || low.contains("zoneid=") || low.contains("propellerads")
}

fn is_clean_history_url(url: &str) -> bool {
    let low = url.trim().to_ascii_lowercase();
    (low.starts_with("http://") || low.starts_with("https://")) && !is_popunder_url(url)
}

#[tauri::command]
async fn list_history(state: State<'_, AppState>) -> Result<Vec<(String, String)>, String> {
    let rows = state
        .engine
        .storage
        .list_history()
        .await
        .map_err(|e| e.to_string())?;
    // Hide legacy ad-redirect/popunder entries that were saved before filtering existed.
    Ok(rows
        .into_iter()
        .filter(|(u, _)| is_clean_history_url(u))
        .collect())
}

#[tauri::command]
async fn add_history(state: State<'_, AppState>, url: String, title: String) -> Result<(), String> {
    if state
        .mobile_incognito
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        return Ok(());
    }
    if !is_clean_history_url(&url) {
        return Ok(());
    }
    let parsed = validate_download_url(&url).map_err(|e| e.to_string())?;
    state
        .engine
        .storage
        .add_history(parsed.as_str(), &title)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    state
        .engine
        .storage
        .clear_history()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    let parsed = validate_download_url(&url).map_err(|e| e.to_string())?;
    let u = parsed.to_string();
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &u])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "android")]
    {
        std::process::Command::new("am")
            .args(["start", "-a", "android.intent.action.VIEW", "-d", &u])
            .spawn()
            .map_err(|e| format!("Failed to open external browser: {e}"))?;
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&u)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn path_is_busy(candidate: &Path, reserved: &std::collections::HashSet<PathBuf>) -> bool {
    if candidate.exists() || reserved.contains(candidate) {
        return true;
    }
    let part = PathBuf::from(format!("{}.part", candidate.display()));
    let part0 = PathBuf::from(format!("{}.part0", candidate.display()));
    let ts_alt = candidate.with_extension("ts");
    part.exists() || part0.exists() || (ts_alt != candidate && ts_alt.exists())
}

fn unique_destination_path_with_reserved(
    dir: &Path,
    filename: &str,
    reserved: &std::collections::HashSet<PathBuf>,
) -> Result<PathBuf, String> {
    let base = safe_destination_path(dir, filename).map_err(|e| e.to_string())?;
    if !path_is_busy(&base, reserved) {
        return Ok(base);
    }
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = base
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for idx in 1..1000u32 {
        let candidate = dir.join(format!("{stem}_{idx}{ext}"));
        if !path_is_busy(&candidate, reserved) {
            return Ok(candidate);
        }
    }
    Ok(dir.join(format!("{stem}_{}{ext}", uuid::Uuid::new_v4().simple())))
}

fn unique_destination_path(dir: &Path, filename: &str) -> Result<PathBuf, String> {
    unique_destination_path_with_reserved(dir, filename, &std::collections::HashSet::new())
}

async fn reserved_destination_paths(
    storage: &storage::StorageRepository,
) -> std::collections::HashSet<PathBuf> {
    storage
        .list_downloads()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::Queued
                    | DownloadStatus::Connecting
                    | DownloadStatus::Downloading
                    | DownloadStatus::Paused
            )
        })
        .map(|d| PathBuf::from(d.destination))
        .collect()
}

#[tauri::command]
async fn analyze_media(
    state: State<'_, AppState>,
    url: String,
    headers: Option<HashMap<String, String>>,
) -> Result<MediaAnalysis, String> {
    validate_download_url(&url).map_err(|e| e.to_string())?;
    let client = state.engine.network_client().await;
    analyze_media_url_with_headers(&client, &url, headers.as_ref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_media(
    app: AppHandle,
    state: State<'_, AppState>,
    video_url: String,
    audio_url: Option<String>,
    filename: String,
    protection_status: ProtectionStatus,
    headers: Option<HashMap<String, String>>,
) -> Result<String, String> {
    validate_download_url(&video_url).map_err(|e| e.to_string())?;
    if let Some(ref aud) = audio_url {
        validate_download_url(aud).map_err(|e| e.to_string())?;
    }
    if matches!(protection_status, ProtectionStatus::DrmProtectedMedia) {
        return Err(
            "Stream contains DRM protection signaling; only unencrypted or AES-128 authorized media is supported."
                .into(),
        );
    }

    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;

    let dest = unique_destination_path(Path::new(&settings.default_destination), &filename)?;
    let dest_str = dest.to_string_lossy().to_string();
    let final_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(filename);

    let mut job = DownloadProgress {
        id: uuid::Uuid::new_v4().to_string(),
        url: video_url.clone(),
        filename: final_name.clone(),
        destination: dest_str.clone(),
        downloaded_bytes: 0,
        total_bytes: None,
        speed_bytes_per_second: 0,
        eta_seconds: None,
        percentage: Some(0.0),
        connections: 1,
        priority: DownloadPriority::Normal,
        category: infer_category(&final_name),
        status: DownloadStatus::Downloading,
        error: None,
        media_type: Some(infer_media_type_badge(&video_url, &final_name)),
        parts_done: None,
        parts_total: None,
        duration_secs: None,
        resolution: None,
        source_page: None,
        date_added: Some(now_iso_lite()),
        wifi_only: false,
        can_resume: Some(true),
    };

    {
        let mut g = state.download_meta.write().await;
        g.insert(
            job.id.clone(),
            DownloadMeta {
                media_type: job.media_type.clone(),
                date_added: job.date_added.clone(),
                can_resume: job.can_resume,
                headers: headers.clone().unwrap_or_default(),
                ..Default::default()
            },
        );
        save_download_meta(&state.data_dir, &g);
    }
    state
        .engine
        .storage
        .upsert_download(&job)
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.emit("download-progress", job.clone());

    let data_dir_bg = state.data_dir.clone();
    let default_dest_state_bg = state.default_dest.clone();
    let download_meta_bg = Arc::clone(&state.download_meta);
    let media_pause_flags_bg = Arc::clone(&state.media_pause_flags);
    let storage = state.engine.storage.clone();
    let engine_ref = Arc::clone(&state.engine);
    let app_bg = app.clone();
    let hdrs_bg = headers.clone();
    let default_dest_bg = settings.default_destination.clone();
    let default_conns = settings.default_connections;
    tauri::async_runtime::spawn(async move {
        #[cfg(target_os = "android")]
        {
            if let Some(aud) = audio_url.filter(|a| a != &video_url) {
                let aud_stem = Path::new(&final_name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("audio");
                let aud_name = format!("{aud_stem}_audio.m4a");
                let aud_req = DownloadRequest {
                    url: aud,
                    filename: Some(aud_name),
                    destination: Some(default_dest_bg.clone()),
                    connections: None,
                    priority: None,
                    headers: hdrs_bg.clone(),
                    ..Default::default()
                };
                if let Ok(aud_job) = engine_ref
                    .create_job(aud_req, &default_dest_bg, default_conns)
                    .await
                {
                    spawn_download_task_with_queue(
                        app_bg.clone(),
                        Arc::clone(&engine_ref),
                        data_dir_bg.clone(),
                        default_dest_state_bg.clone(),
                        Arc::clone(&download_meta_bg),
                        Arc::clone(&media_pause_flags_bg),
                        aud_job.id,
                    );
                }
            }
            let client = engine_ref.network_client().await;
            let mut last_emit = std::time::Instant::now();
            let start_time = std::time::Instant::now();
            let lower_v = video_url.to_lowercase();
            if !lower_v.contains(".mpd") && !lower_v.contains(".m3u8") {
                let _ = storage.upsert_download(&job).await;
                let (ptx, mut prx) = tokio::sync::mpsc::unbounded_channel();
                let app_p = app_bg.clone();
                tokio::spawn(async move {
                    while let Some(p) = prx.recv().await {
                        let _ = app_p.emit("download-progress", p);
                    }
                });
                let _ = engine_ref.run_download(&job.id, Some(ptx)).await;
                return;
            }
            let pause_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            {
                let mut flags = media_pause_flags_bg.lock().await;
                flags.insert(job.id.clone(), Arc::clone(&pause_flag));
            }
            let res = if lower_v.contains(".mpd") {
                download_dash_to_file_resumable_with_concurrency(
                    &client,
                    &video_url,
                    &dest,
                    hdrs_bg.as_ref(),
                    Some(pause_flag.as_ref()),
                    8,
                    |bytes, done, total| {
                        if last_emit.elapsed().as_millis() >= 400 || done == total {
                            last_emit = std::time::Instant::now();
                            let secs = start_time.elapsed().as_secs_f64().max(0.2);
                            job.downloaded_bytes = bytes;
                            job.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                            job.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            let _ = app_bg.emit("download-progress", job.clone());
                        }
                    },
                    |_| {},
                )
                .await
            } else {
                download_hls_to_file_resumable_with_concurrency(
                    &client,
                    &video_url,
                    &dest,
                    hdrs_bg.as_ref(),
                    Some(pause_flag.as_ref()),
                    8,
                    |bytes, done, total| {
                        if last_emit.elapsed().as_millis() >= 400 || done == total {
                            last_emit = std::time::Instant::now();
                            let secs = start_time.elapsed().as_secs_f64().max(0.2);
                            job.downloaded_bytes = bytes;
                            job.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                            job.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            let _ = app_bg.emit("download-progress", job.clone());
                        }
                    },
                    |_| {},
                )
                .await
            };
            {
                let mut flags = media_pause_flags_bg.lock().await;
                if flags
                    .get(&job.id)
                    .is_some_and(|existing| Arc::ptr_eq(existing, &pause_flag))
                {
                    flags.remove(&job.id);
                }
            }
            let was_cancelled = media_cancel_set().lock().await.remove(&job.id);
            match res {
                Ok(total_bytes) => {
                    if !dest.exists() {
                        let ts_alt = dest.with_extension("ts");
                        if ts_alt.exists() {
                            job.destination = ts_alt.to_string_lossy().to_string();
                            if let Some(fname) = ts_alt.file_name().and_then(|s| s.to_str()) {
                                job.filename = fname.to_string();
                            }
                        }
                    }
                    job.total_bytes = Some(total_bytes);
                    job.downloaded_bytes = total_bytes;
                    job.percentage = Some(100.0);
                    job.speed_bytes_per_second = 0;
                    job.eta_seconds = None;
                    job.status = DownloadStatus::Completed;
                }
                Err(media_engine::MediaError::Paused) => {
                    job.speed_bytes_per_second = 0;
                    job.eta_seconds = None;
                    job.status = if was_cancelled {
                        DownloadStatus::Cancelled
                    } else {
                        DownloadStatus::Paused
                    };
                }
                Err(e) => {
                    job.speed_bytes_per_second = 0;
                    job.eta_seconds = None;
                    job.status = if was_cancelled {
                        DownloadStatus::Cancelled
                    } else {
                        DownloadStatus::Failed
                    };
                    job.error = if was_cancelled {
                        None
                    } else {
                        Some(e.to_string())
                    };
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (
                default_dest_bg,
                default_conns,
                data_dir_bg,
                default_dest_state_bg,
                download_meta_bg,
                media_pause_flags_bg,
            );
            if matches!(protection_status, ProtectionStatus::EncryptedMedia) {
                let client = engine_ref.network_client().await;
                let mut last_emit = std::time::Instant::now();
                let start_time = std::time::Instant::now();
                let res = download_hls_to_file_with_headers(
                    &client,
                    &video_url,
                    &dest,
                    hdrs_bg.as_ref(),
                    |bytes, done, total| {
                        if last_emit.elapsed().as_millis() >= 400 || done == total {
                            last_emit = std::time::Instant::now();
                            let secs = start_time.elapsed().as_secs_f64().max(0.2);
                            job.downloaded_bytes = bytes;
                            job.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                            job.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            let _ = app_bg.emit("download-progress", job.clone());
                        }
                    },
                )
                .await;
                match res {
                    Ok(total_bytes) => {
                        job.total_bytes = Some(total_bytes);
                        job.downloaded_bytes = total_bytes;
                        job.percentage = Some(100.0);
                        job.speed_bytes_per_second = 0;
                        job.eta_seconds = None;
                        job.status = DownloadStatus::Completed;
                    }
                    Err(e) => {
                        job.speed_bytes_per_second = 0;
                        job.eta_seconds = None;
                        job.status = DownloadStatus::Failed;
                        job.error = Some(e.to_string());
                    }
                }
            } else {
                match download_and_mux_with_ffmpeg_with_headers(
                    &video_url,
                    audio_url.as_deref(),
                    &dest,
                    protection_status,
                    hdrs_bg.as_ref(),
                )
                .await
                {
                    Ok(()) => {
                        if let Ok(meta) = tokio::fs::metadata(&dest).await {
                            job.total_bytes = Some(meta.len());
                            job.downloaded_bytes = meta.len();
                        }
                        job.percentage = Some(100.0);
                        job.status = DownloadStatus::Completed;
                    }
                    Err(e) => {
                        job.status = DownloadStatus::Failed;
                        job.error = Some(e.to_string());
                    }
                }
            }
        }
        let _ = storage.upsert_download(&job).await;
        let _ = app_bg.emit("download-progress", job);
    });

    Ok(dest_str)
}

#[tauri::command]
async fn scan_page_media(
    state: State<'_, AppState>,
    url: String,
) -> Result<Vec<ScannedLink>, String> {
    validate_download_url(&url).map_err(|e| e.to_string())?;
    let client = state.engine.network_client().await;
    let html = client.get_text(&url).await.map_err(|e| e.to_string())?;
    Ok(scan_page_links(&html, &url))
}

fn resolve_search_or_url(input: &str, search_engine: &str) -> String {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return trimmed.to_string();
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        return format!("https://{trimmed}");
    }
    let encoded = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect::<String>();
    format!("{search_engine}{encoded}")
}

#[tauri::command]
async fn search_or_browse(
    state: State<'_, AppState>,
    input: String,
) -> Result<BrowsePageResult, String> {
    // Magnet URLs are not searchable - return empty result instead of a validation error
    if input.trim().to_lowercase().starts_with("magnet:?") {
        return Ok(BrowsePageResult {
            final_url: input.clone(),
            title: "Magnet Link".to_string(),
            links: vec![],
            captured: vec![],
        });
    }
    let target = resolve_search_or_url(&input, "https://html.duckduckgo.com/html/?q=");
    validate_download_url(&target).map_err(|e| e.to_string())?;
    let client = state.engine.network_client().await;
    let html = client.get_text(&target).await.map_err(|e| e.to_string())?;
    Ok(extract_browse_result(&html, &target))
}

#[tauri::command]
async fn add_torrent(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    destination: Option<String>,
) -> Result<TorrentProgress, String> {
    torrent_engine::validate_torrent_source(&source).map_err(|e| e.to_string())?;
    // Keep the Android foreground service alive from the very start of
    // INITIALIZING so the OS does not freeze metadata/peer discovery.
    start_android_foreground_service();

    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;
    let dest = destination
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or(settings.default_destination);

    let torrents = Arc::clone(&state.torrents);
    let storage = state.engine.storage.clone();
    let pending_ref = Arc::clone(&state.pending_torrents);
    let pending_id = state
        .pending_next_id
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let started_at = std::time::Instant::now();
    let display_name = torrent_source_display_name(&source);
    {
        let mut p = state.pending_torrents.lock().await;
        p.push(PendingTorrent {
            id: pending_id,
            name: display_name.clone(),
            source: source.clone(),
            destination: dest.clone(),
            started_at,
        });
    }
    let src_bg = source.clone();
    let dest_bg = dest.clone();
    let app_bg = app.clone();

    let pending_ref_outer = Arc::clone(&pending_ref);
    let app_outer = app.clone();
    tauri::async_runtime::spawn(async move {
        let inner = tauri::async_runtime::spawn(async move {
            let res = torrents
                .add_torrent_to_dir_started(&src_bg, Some(&dest_bg), Some(started_at))
                .await;
            let still_pending = {
                let mut p = pending_ref.lock().await;
                let existed = p.iter().any(|t| t.id == pending_id);
                p.retain(|t| t.id != pending_id);
                existed
            };
            match res {
                Ok(progress) => {
                    if !still_pending {
                        let _ = torrents.delete_torrent(progress.id, true).await;
                        return;
                    }
                    let _ = storage
                        .upsert_saved_torrent(&SavedTorrent {
                            info_hash: progress.info_hash,
                            source: src_bg,
                            name: progress.name,
                            destination: dest_bg,
                            status: progress.status,
                        })
                        .await;
                }
                Err(e) => {
                    if still_pending {
                        let _ = app_bg.emit("torrent-error", e.to_string());
                    }
                }
            }
        });
        if let Err(join_err) = inner.await {
            {
                let mut p = pending_ref_outer.lock().await;
                p.retain(|t| t.id != pending_id);
            }
            let _ = app_outer.emit(
                "torrent-error",
                format!("Torrent background task panicked: {join_err}"),
            );
        }
    });

    Ok(TorrentProgress {
        id: pending_id,
        name: display_name,
        info_hash: String::new(),
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bytes_per_second: 0,
        upload_speed_bytes_per_second: 0,
        peers_connected: 0,
        peers_seen: 0,
        peers_live: 0,
        seeders: 0,
        percentage: 0.0,
        status: "initializing".into(),
        error: None,
        elapsed_seconds: 0,
        metadata_bytes_received: 0,
        metadata_bytes_total: 0,
    })
}

/// Human-readable name for a pending torrent before librqbit has metadata:
/// magnet `dn` parameter, or the `.torrent` file name from the URL.
fn torrent_source_display_name(source: &str) -> String {
    if let Ok(u) = url::Url::parse(source.trim()) {
        if u.scheme().eq_ignore_ascii_case("magnet") {
            if let Some(dn) = u
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("dn"))
                .map(|(_, v)| v.into_owned())
            {
                let trimmed = dn.trim();
                if !trimmed.is_empty() {
                    return trimmed.chars().take(160).collect();
                }
            }
        } else if let Some(seg) = u.path_segments().and_then(|s| s.last()) {
            let seg = seg.trim();
            let cleaned = seg.strip_suffix(".torrent").unwrap_or(seg).trim();
            if !cleaned.is_empty() {
                return cleaned.chars().take(160).collect();
            }
        }
    }
    "Fetching torrent metadata...".to_string()
}

fn is_pending_torrent_id(id: usize) -> bool {
    id >= PENDING_TORRENT_ID_START
}

#[tauri::command]
async fn list_torrents(state: State<'_, AppState>) -> Result<Vec<TorrentProgress>, String> {
    let mut list = state
        .torrents
        .list_torrents()
        .await
        .map_err(|e| e.to_string())?;
    let pending = state.pending_torrents.lock().await;
    for p in pending.iter().rev() {
        list.insert(
            0,
            TorrentProgress {
                id: p.id,
                name: p.name.clone(),
                info_hash: String::new(),
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bytes_per_second: 0,
                upload_speed_bytes_per_second: 0,
                peers_connected: 0,
                peers_seen: 0,
                peers_live: 0,
                seeders: 0,
                percentage: 0.0,
                status: "initializing".into(),
                error: None,
                elapsed_seconds: p.started_at.elapsed().as_secs(),
                metadata_bytes_received: 0,
                metadata_bytes_total: 0,
            },
        );
    }
    Ok(list)
}

fn parse_torrent_id(id: f64) -> Result<usize, String> {
    if !id.is_finite() || id < 0.0 || id > (usize::MAX as f64) {
        return Err(format!("Invalid torrent id: {id}"));
    }
    Ok(id as usize)
}

#[tauri::command]
async fn pause_torrent(state: State<'_, AppState>, id: f64) -> Result<(), String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        return Ok(());
    }
    let info_hash = state
        .torrents
        .list_torrents()
        .await
        .ok()
        .and_then(|list| list.into_iter().find(|t| t.id == id).map(|t| t.info_hash));
    state
        .torrents
        .pause_torrent(id)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(ih) = info_hash {
        let _ = state
            .engine
            .storage
            .update_saved_torrent_status(&ih, "paused")
            .await;
    }
    Ok(())
}

#[tauri::command]
async fn resume_torrent(state: State<'_, AppState>, id: f64) -> Result<(), String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        return Ok(());
    }
    let info_hash = state
        .torrents
        .list_torrents()
        .await
        .ok()
        .and_then(|list| list.into_iter().find(|t| t.id == id).map(|t| t.info_hash));
    state
        .torrents
        .resume_torrent(id)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(ih) = info_hash {
        let _ = state
            .engine
            .storage
            .update_saved_torrent_status(&ih, "downloading")
            .await;
    }
    Ok(())
}

#[tauri::command]
async fn get_torrent_details(
    state: State<'_, AppState>,
    id: f64,
) -> Result<shared_types::TorrentDetails, String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        let pending = state.pending_torrents.lock().await;
        let pt = pending
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| format!("torrent {id} not found"))?;
        let elapsed_seconds = pt.started_at.elapsed().as_secs();
        return Ok(shared_types::TorrentDetails {
            id,
            name: pt.name,
            info_hash: String::new(),
            source: Some(pt.source),
            output_folder: pt.destination,
            status: "initializing".into(),
            error: None,
            finished: false,
            percentage: 0.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            uploaded_bytes: 0,
            speed_bytes_per_second: 0,
            upload_speed_bytes_per_second: 0,
            peers_live: 0,
            peers_seen: 0,
            peers_queued: 0,
            peers_connecting: 0,
            seeders: 0,
            file_count: 0,
            files: Vec::new(),
            trackers: Vec::new(),
            elapsed_seconds,
            metadata_bytes_received: 0,
            metadata_bytes_total: 0,
        });
    }
    let mut details = state
        .torrents
        .get_torrent_details(id, None)
        .await
        .map_err(|e| e.to_string())?;
    if !details.info_hash.is_empty() {
        if let Ok(saved) = state.engine.storage.list_saved_torrents().await {
            if let Some(row) = saved
                .into_iter()
                .find(|t| t.info_hash.eq_ignore_ascii_case(&details.info_hash))
            {
                details.source = Some(row.source);
            }
        }
    }
    Ok(details)
}

#[tauri::command]
async fn delete_torrent(
    state: State<'_, AppState>,
    id: f64,
    delete_files: bool,
) -> Result<(), String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        let mut pending = state.pending_torrents.lock().await;
        pending.retain(|t| t.id != id);
        return Ok(());
    }
    let info_hash = state
        .torrents
        .list_torrents()
        .await
        .ok()
        .and_then(|list| list.into_iter().find(|t| t.id == id).map(|t| t.info_hash));
    state
        .torrents
        .delete_torrent(id, delete_files)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(ih) = info_hash {
        let _ = state.engine.storage.delete_saved_torrent(&ih).await;
    }
    Ok(())
}

#[tauri::command]
async fn list_torrent_files(
    state: State<'_, AppState>,
    id: f64,
) -> Result<Vec<shared_types::TorrentFileInfo>, String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        return Ok(vec![]);
    }
    state
        .torrents
        .list_torrent_files(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_torrent_selected_files(
    state: State<'_, AppState>,
    id: f64,
    indices: Vec<usize>,
) -> Result<(), String> {
    let id = parse_torrent_id(id)?;
    if is_pending_torrent_id(id) {
        return Ok(());
    }
    state
        .torrents
        .set_torrent_selected_files(id, indices)
        .await
        .map_err(|e| e.to_string())
}

fn load_adblock_config(data_dir: &Path) -> AdblockConfig {
    let path = data_dir.join("adblock_config.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AdblockConfig>(&raw) {
            return cfg;
        }
    }
    AdblockConfig::default()
}

fn save_adblock_config(data_dir: &Path, cfg: &AdblockConfig) {
    let path = data_dir.join("adblock_config.json");
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, json);
    }
}

fn sync_android_bridge_file_with(
    data_dir: &Path,
    port: u16,
    token: &str,
    incognito: bool,
    cfg: &AdblockConfig,
) {
    if !cfg!(target_os = "android") {
        return;
    }
    let ab_meta = load_adblock_cache_meta(data_dir);
    let bridge_info = serde_json::json!({
        "port": port,
        "token": token,
        "shields": cfg.shields_enabled,
        "incognito": incognito,
        "customDomains": cfg.custom_domains,
        "allowlist": cfg.allowlisted_sites,
        "adHosts": DEFAULT_AD_HOSTS,
        // The injected JS list stays compact; the full filter-list engine lives in the
        // on-disk cache (adblock_domains_cache.txt) and is loaded natively as a HashSet.
        "adblockUpdatedAt": ab_meta.updated_at,
        "adblockVersion": ab_meta.version,
        "adblockCount": ab_meta.count,
    });
    let _ = std::fs::write(
        data_dir.join("adm_capture_bridge.json"),
        bridge_info.to_string(),
    );
}

// ---------------------------------------------------------------------------
// Ad-block filter-list engine
//
// Downloads reputable public ad/tracker blocklists, parses hosts-file and
// `||domain^` rules into a deduplicated lowercase domain cache on disk
// (refreshed every 48h, with a 6h background check) and exposes the count /
// version through the Android bridge. Native Android code loads the cache into
// a HashSet and matches suffixes in O(1) per label, so nothing large is ever
// injected into page JS.
// ---------------------------------------------------------------------------

const ADBLOCK_CACHE_FILE: &str = "adblock_domains_cache.txt";
const ADBLOCK_META_FILE: &str = "adblock_cache_meta.json";
const ADBLOCK_TTL_SECS: u64 = 48 * 3600;
const ADBLOCK_MAX_LIST_BYTES: usize = 24 * 1024 * 1024;

struct FilterSource {
    key: &'static str,
    urls: &'static [&'static str],
}

/// Public filter lists fetched by the background updater. Each entry lists a
/// primary URL plus a mirror fallback where one is available.
const FILTER_SOURCES: &[FilterSource] = &[
    FilterSource {
        // Peter Lowe's Ad and tracking server list (hosts format, ~3.5k domains).
        key: "pgl",
        urls: &["https://pgl.yoyo.org/adservers/serverlist.php?hostformat=hosts&showintro=0&mimetype=plaintext"],
    },
    FilterSource {
        // StevenBlack unified hosts (adware + malware, includes several curated lists).
        key: "stevenblack",
        urls: &[
            "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
            "https://cdn.jsdelivr.net/gh/StevenBlack/hosts@master/hosts",
        ],
    },
    FilterSource {
        // EasyList (domain anchors only; path/element-hiding rules are skipped).
        key: "easylist",
        urls: &[
            "https://easylist.to/easylist/easylist.txt",
            "https://easylist-downloads.adblockplus.org/easylist.txt",
        ],
    },
    FilterSource {
        // EasyPrivacy (trackers; domain anchors only).
        key: "easyprivacy",
        urls: &[
            "https://easylist.to/easylist/easyprivacy.txt",
            "https://easylist-downloads.adblockplus.org/easyprivacy.txt",
        ],
    },
];

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdblockCacheMeta {
    #[serde(default)]
    updated_at: u64,
    /// Monotonic-ish cache generation (epoch millis) used by Android to detect updates.
    #[serde(default)]
    version: u64,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    exceptions: usize,
    #[serde(default)]
    source_status: std::collections::BTreeMap<String, String>,
}

fn load_adblock_cache_meta(data_dir: &Path) -> AdblockCacheMeta {
    let path = data_dir.join(ADBLOCK_META_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<AdblockCacheMeta>(&s).ok())
        .unwrap_or_default()
}

fn save_adblock_cache_meta(data_dir: &Path, meta: &AdblockCacheMeta) {
    let path = data_dir.join(ADBLOCK_META_FILE);
    let tmp = data_dir.join("adblock_cache_meta.json.tmp");
    if let Ok(json) = serde_json::to_string(meta) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Validates a single hostname suitable for domain-level blocking. Rejects
/// comments, URLs, wildcards, paths, raw IPs and malformed labels.
fn is_valid_filter_domain(raw: &str) -> bool {
    let d = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if d.is_empty() || d.len() > 253 || !d.contains('.') {
        return false;
    }
    if d.split('.').any(|label| {
        label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return false;
    }
    // Raw IPv4 addresses are not useful as domain blocks.
    if d.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    match d.rsplit('.').next() {
        Some(tld) => {
            tld.len() >= 2
                && (tld.bytes().all(|b| b.is_ascii_alphabetic()) || tld.starts_with("xn--"))
        }
        None => false,
    }
}

/// Parses one list into `blocked` / `exceptions` sets. Understands:
/// - hosts-file lines: `0.0.0.0 domain`, `127.0.0.1 domain [more] [# comment]`
/// - Adblock domain anchors: `||domain^` and exception `@@||domain^`
/// Invalid lines, comments and rules with options/paths/wildcards are skipped.
fn parse_filter_text(
    text: &str,
    blocked: &mut std::collections::HashSet<String>,
    exceptions: &mut std::collections::HashSet<String>,
) {
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        // Adblock domain rules.
        let (is_exception, rest) = if let Some(r) = line.strip_prefix("@@||") {
            (true, Some(r))
        } else if let Some(r) = line.strip_prefix("||") {
            (false, Some(r))
        } else {
            (false, None)
        };
        if let Some(r) = rest {
            // Only pure domain anchors ending at '^' with no options/path/wildcards.
            let Some(domain) = r.strip_suffix('^') else {
                continue;
            };
            let domain = domain.trim();
            if domain
                .chars()
                .any(|c| matches!(c, '$' | '/' | '*' | '|' | '^' | '?' | '=' | ',' | ' ') || c.is_whitespace())
            {
                continue;
            }
            if !is_valid_filter_domain(domain) {
                continue;
            }
            let clean = domain.trim_end_matches('.').to_ascii_lowercase();
            if is_exception {
                exceptions.insert(clean);
            } else {
                blocked.insert(clean);
            }
            continue;
        }
        // Hosts-file lines.
        let before_comment = line.split('#').next().unwrap_or("").trim();
        let mut parts = before_comment.split_whitespace();
        let Some(addr) = parts.next() else {
            continue;
        };
        if !matches!(addr, "0.0.0.0" | "127.0.0.1" | "::" | "::1" | "0:0:0:0:0:0:0:0") {
            continue;
        }
        for host in parts {
            let h = host.trim_end_matches('.').to_ascii_lowercase();
            // Skip hosts-file boilerplate and single-label names.
            if matches!(
                h.as_str(),
                "localhost"
                    | "localhost.localdomain"
                    | "local"
                    | "broadcasthost"
                    | "ip6-localhost"
                    | "ip6-loopback"
                    | "ip6-localnet"
                    | "ip6-mcastprefix"
                    | "ip6-allnodes"
                    | "ip6-allrouters"
                    | "ip6-allhosts"
                    | "0.0.0.0"
            ) {
                continue;
            }
            if is_valid_filter_domain(&h) {
                blocked.insert(h);
            }
        }
    }
}

/// True when `host` or any parent suffix of it is present in `set`.
fn domain_or_parent_in_set(host: &str, set: &std::collections::HashSet<String>) -> bool {
    if set.is_empty() {
        return false;
    }
    if set.contains(host) {
        return true;
    }
    let mut idx = host.find('.');
    while let Some(i) = idx {
        let suffix = &host[i + 1..];
        if suffix.is_empty() {
            break;
        }
        if set.contains(suffix) {
            return true;
        }
        idx = host[i + 1..].find('.').map(|j| i + 1 + j);
    }
    false
}

fn adblock_update_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn adblock_http_client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(6))
        .user_agent("Mozilla/5.0 (Linux; Android 14; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36")
        .build()
        .ok()
}

async fn fetch_filter_source(client: &reqwest::Client, source: &FilterSource) -> Result<String, String> {
    let mut last_err = String::from("no source URL configured");
    for url in source.urls {
        let attempt = async {
            let resp = client
                .get(*url)
                .send()
                .await
                .map_err(|e| format!("request failed: {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(format!("HTTP {}", status.as_u16()));
            }
            if let Some(len) = resp.content_length() {
                if len as usize > ADBLOCK_MAX_LIST_BYTES {
                    return Err(format!("list too large ({len} bytes)"));
                }
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("read failed: {e}"))?;
            if bytes.len() > ADBLOCK_MAX_LIST_BYTES {
                return Err(format!("list too large ({} bytes)", bytes.len()));
            }
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        };
        match tokio::time::timeout(std::time::Duration::from_secs(25), attempt).await {
            Ok(Ok(text)) => return Ok(text),
            Ok(Err(e)) => last_err = e,
            Err(_) => last_err = "timed out".to_string(),
        }
    }
    Err(last_err)
}

fn adblock_update_json(meta: &AdblockCacheMeta, refreshed: bool) -> serde_json::Value {
    let any_ok = meta.source_status.values().any(|s| s.starts_with("ok"));
    serde_json::json!({
        "count": meta.count,
        "updatedAt": meta.updated_at,
        "exceptions": meta.exceptions,
        "sourceStatus": meta.source_status,
        "refreshed": refreshed,
        "offline": !refreshed && !any_ok && meta.count > 0,
    })
}

/// Refreshes the on-disk domain cache from the public filter lists. When
/// `force` is false the existing cache is reused while it is younger than the
/// TTL. On network failure the last good cache is kept untouched so blocking
/// keeps working offline. Returns `(meta, refreshed_from_network)`.
async fn refresh_adblock_cache(app: &AppHandle, force: bool) -> (AdblockCacheMeta, bool) {
    let _guard = adblock_update_lock().lock().await;
    let data_dir = app.state::<AppState>().data_dir.clone();
    let existing = load_adblock_cache_meta(&data_dir);
    let cache_path = data_dir.join(ADBLOCK_CACHE_FILE);
    let cache_exists = cache_path.exists();
    let now = now_unix_secs();
    if !force
        && existing.count > 0
        && cache_exists
        && now >= existing.updated_at
        && now.saturating_sub(existing.updated_at) < ADBLOCK_TTL_SECS
    {
        return (existing, false);
    }
    let Some(client) = adblock_http_client() else {
        return (existing, false);
    };
    let mut tasks = Vec::with_capacity(FILTER_SOURCES.len());
    for source in FILTER_SOURCES {
        let client = client.clone();
        tasks.push(async move { (source.key, fetch_filter_source(&client, source).await) });
    }
    let results = futures_util::future::join_all(tasks).await;
    let mut blocked = std::collections::HashSet::<String>::new();
    let mut exceptions = std::collections::HashSet::<String>::new();
    let mut status = std::collections::BTreeMap::<String, String>::new();
    let mut ok_sources = 0usize;
    for (key, res) in results {
        match res {
            Ok(text) => {
                let before = blocked.len();
                parse_filter_text(&text, &mut blocked, &mut exceptions);
                ok_sources += 1;
                let parsed = blocked.len().saturating_sub(before);
                eprintln!("[adblock] source={key} ok parsed={parsed} bytes={}", text.len());
                status.insert(key.to_string(), format!("ok ({parsed} domains)"));
            }
            Err(e) => {
                eprintln!("[adblock] source={key} failed: {e}");
                status.insert(key.to_string(), format!("error: {e}"));
            }
        }
    }
    if ok_sources == 0 {
        // Offline or every source failed: keep serving the last good cache.
        let mut meta = existing;
        if meta.count == 0 && cache_exists {
            meta.count = std::fs::read_to_string(&cache_path)
                .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
                .unwrap_or(0);
        }
        meta.source_status = status;
        return (meta, false);
    }
    // Honor `@@||domain^` exceptions: any blocked domain covered by an exception
    // (exact match or subdomain) is dropped from the final block set.
    let exception_count = exceptions.len();
    let mut final_domains: Vec<String> = blocked
        .into_iter()
        .filter(|d| !domain_or_parent_in_set(d, &exceptions))
        .collect();
    final_domains.sort_unstable();
    final_domains.dedup();
    let count = final_domains.len();
    let updated_at = now;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(updated_at.saturating_mul(1000));
    let version = now_ms.max(existing.version.saturating_add(1));
    // Write the domain cache atomically first, then the meta file, so Android
    // never sees a new version before the matching domain file is on disk.
    let cache_tmp = data_dir.join("adblock_domains_cache.txt.tmp");
    let mut body = String::with_capacity(count * 18);
    for d in &final_domains {
        body.push_str(d);
        body.push('\n');
    }
    if std::fs::write(&cache_tmp, body).is_ok() {
        let _ = std::fs::rename(&cache_tmp, &cache_path);
    } else {
        eprintln!("[adblock] failed to write cache file {}", cache_path.display());
    }
    let meta = AdblockCacheMeta {
        updated_at,
        version,
        count,
        exceptions: exception_count,
        source_status: status,
    };
    save_adblock_cache_meta(&data_dir, &meta);
    eprintln!(
        "[adblock] blocklist refreshed count={} exceptions={} sources_ok={}/{}",
        meta.count,
        meta.exceptions,
        ok_sources,
        FILTER_SOURCES.len()
    );
    // Rewrite the Android bridge file so the native matcher picks up the new version.
    let state = app.state::<AppState>();
    sync_android_bridge_from_state(&state).await;
    (meta, true)
}

fn spawn_adblock_updater(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let (meta, refreshed) = refresh_adblock_cache(&app, false).await;
            eprintln!(
                "[adblock] background check: count={} refreshed={} updatedAt={}",
                meta.count, refreshed, meta.updated_at
            );
            let nap = if meta.count == 0 || meta.updated_at == 0 {
                15 * 60
            } else {
                6 * 3600
            };
            tokio::time::sleep(std::time::Duration::from_secs(nap)).await;
        }
    });
}

#[tauri::command]
async fn update_adblock_blocklist(app: AppHandle) -> Result<serde_json::Value, String> {
    let (meta, refreshed) = refresh_adblock_cache(&app, true).await;
    Ok(adblock_update_json(&meta, refreshed))
}

async fn sync_android_bridge_from_state(state: &AppState) {
    let cfg = state.adblock_config.read().await.clone();
    let inc = state
        .mobile_incognito
        .load(std::sync::atomic::Ordering::Relaxed);
    sync_android_bridge_file_with(
        &state.data_dir,
        state.capture_port,
        &state.capture_token,
        inc,
        &cfg,
    );
}

fn normalize_stream_filename(name: &str) -> String {
    let low = name.to_lowercase();
    if let Some(stem) = if low.ends_with(".m3u8") {
        Some(&name[..name.len() - 5])
    } else if low.ends_with(".mpd") {
        Some(&name[..name.len() - 4])
    } else {
        None
    } {
        let s = stem.trim_end_matches('.');
        return if s.is_empty() {
            "video.mp4".to_string()
        } else {
            format!("{s}.mp4")
        };
    }
    name.to_string()
}

fn infer_capture_filename(url: &str, custom_name: Option<&str>, ct: Option<&str>) -> String {
    if let Some(name) = custom_name {
        let t = name.trim();
        if !t.is_empty() {
            return normalize_stream_filename(t);
        }
    }
    if url.to_lowercase().starts_with("magnet:?") {
        if let Ok(u) = url::Url::parse(url) {
            if let Some(dn) = u.query_pairs().find(|(k, _)| k == "dn").map(|(_, v)| v) {
                let s = dn.trim();
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        return "Torrent Magnet".to_string();
    }
    if let Ok(u) = url::Url::parse(url) {
        if let Some(seg) = u.path_segments().and_then(|s| s.last()) {
            let clean = seg.trim();
            if !clean.is_empty() && clean.contains('.') {
                return normalize_stream_filename(clean);
            }
        }
        let host = u.host_str().unwrap_or("file");
        let ext = match ct.unwrap_or("").to_lowercase().as_str() {
            c if c.contains("mpegurl") => "mp4",
            c if c.contains("dash+xml") => "mp4",
            c if c.contains("video/webm") => "webm",
            c if c.contains("video/") => "mp4",
            c if c.contains("audio/mpeg") => "mp3",
            c if c.contains("audio/") => "m4a",
            c if c.contains("application/pdf") => "pdf",
            _ => "bin",
        };
        return format!("{}_{}.{ext}", host.replace('.', "_"), "media");
    }
    "captured_file".to_string()
}

#[tauri::command]
async fn get_adblock_state(state: State<'_, AppState>) -> Result<AdblockConfig, String> {
    Ok(state.adblock_config.read().await.clone())
}

#[tauri::command]
async fn set_shields_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AdblockConfig, String> {
    state
        .mobile_shields
        .store(enabled, std::sync::atomic::Ordering::Relaxed);
    let cfg = {
        let mut guard = state.adblock_config.write().await;
        guard.shields_enabled = enabled;
        save_adblock_config(&state.data_dir, &guard);
        guard.clone()
    };
    sync_android_bridge_from_state(&state).await;
    Ok(cfg)
}

#[tauri::command]
async fn toggle_site_allowlist(
    state: State<'_, AppState>,
    host: String,
) -> Result<AdblockConfig, String> {
    let clean = host.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return Ok(state.adblock_config.read().await.clone());
    }
    let cfg = {
        let mut guard = state.adblock_config.write().await;
        if let Some(pos) = guard.allowlisted_sites.iter().position(|h| h == &clean) {
            guard.allowlisted_sites.remove(pos);
        } else {
            guard.allowlisted_sites.push(clean);
        }
        save_adblock_config(&state.data_dir, &guard);
        guard.clone()
    };
    sync_android_bridge_from_state(&state).await;
    Ok(cfg)
}

#[tauri::command]
async fn add_custom_ad_domain(
    state: State<'_, AppState>,
    domain: String,
) -> Result<AdblockConfig, String> {
    let clean = domain
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if clean.is_empty() || !clean.contains('.') {
        return Err("Enter a valid domain such as ads.example.com".into());
    }
    let cfg = {
        let mut guard = state.adblock_config.write().await;
        if !guard.custom_domains.iter().any(|d| d == &clean) {
            guard.custom_domains.push(clean);
        }
        save_adblock_config(&state.data_dir, &guard);
        guard.clone()
    };
    sync_android_bridge_from_state(&state).await;
    Ok(cfg)
}

#[tauri::command]
async fn remove_custom_ad_domain(
    state: State<'_, AppState>,
    domain: String,
) -> Result<AdblockConfig, String> {
    let clean = domain.trim().to_ascii_lowercase();
    let cfg = {
        let mut guard = state.adblock_config.write().await;
        guard.custom_domains.retain(|d| d != &clean);
        save_adblock_config(&state.data_dir, &guard);
        guard.clone()
    };
    sync_android_bridge_from_state(&state).await;
    Ok(cfg)
}

#[tauri::command]
async fn reset_adblock_stats(state: State<'_, AppState>) -> Result<AdblockConfig, String> {
    let cfg = {
        let mut guard = state.adblock_config.write().await;
        guard.blocked_count = 0;
        save_adblock_config(&state.data_dir, &guard);
        guard.clone()
    };
    Ok(cfg)
}

#[tauri::command]
async fn list_captured_media(state: State<'_, AppState>) -> Result<Vec<CapturedMediaItem>, String> {
    Ok(state.captured_items.lock().await.clone())
}

#[tauri::command]
async fn clear_captured_media(state: State<'_, AppState>) -> Result<(), String> {
    state.captured_items.lock().await.clear();
    Ok(())
}

#[tauri::command]
async fn download_captured_item(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    filename: Option<String>,
    kind: Option<MediaKind>,
    headers: Option<HashMap<String, String>>,
) -> Result<String, String> {
    let low = url.to_lowercase();
    if low.starts_with("magnet:?") || low.ends_with(".torrent") || low.contains(".torrent?") {
        add_torrent(app, state, url, None).await?;
        return Ok("torrent".into());
    }
    let resolved_kind = kind.unwrap_or_else(|| media_engine::classify_url(&url, None));
    if matches!(resolved_kind, MediaKind::Hls | MediaKind::Dash)
        || low.contains(".m3u8")
        || low.contains(".mpd")
    {
        let fname = infer_capture_filename(&url, filename.as_deref(), None);
        return download_media(
            app,
            state,
            url,
            None,
            fname,
            ProtectionStatus::UnencryptedMedia,
            headers,
        )
        .await;
    }
    let req = DownloadRequest {
        url: url.clone(),
        filename,
        destination: None,
        connections: None,
        priority: None,
        headers,
        ..Default::default()
    };
    let job = create_download(app, state, req).await?;
    Ok(job.id)
}

async fn push_captured_item(
    captured_items: &tokio::sync::Mutex<Vec<CapturedMediaItem>>,
    app: &AppHandle,
    item: CapturedMediaItem,
) {
    let (inserted, total) = {
        let mut guard = captured_items.lock().await;
        let norm_item = normalize_url(&item.url);
        if let Some(existing) = guard.iter_mut().find(|x| normalize_url(&x.url) == norm_item) {
            if !item.headers.is_empty() && existing.headers.is_empty() {
                existing.headers = item.headers.clone();
            }
            if existing.size_bytes.is_none() && item.size_bytes.is_some() {
                existing.size_bytes = item.size_bytes;
            }
            if existing.quality.is_none() && item.quality.is_some() {
                existing.quality = item.quality.clone();
            }
            (false, guard.len())
        } else {
            guard.insert(0, item.clone());
            if guard.len() > 100 {
                guard.truncate(100);
            }
            (true, guard.len())
        }
    };
    if inserted {
        eprintln!(
            "[capture] emitted {:?} {} (total={})",
            item.kind, item.url, total
        );
        let _ = app.emit("browser-media-captured", item);
    }
}

async fn build_browser_bridge_state_json(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    let cfg = state.adblock_config.read().await.clone();
    let incognito = state
        .mobile_incognito
        .load(std::sync::atomic::Ordering::Relaxed);
    let bookmarks = state
        .engine
        .storage
        .list_bookmarks()
        .await
        .unwrap_or_default();
    let history = state
        .engine
        .storage
        .list_history()
        .await
        .unwrap_or_default();
    let ab_meta = load_adblock_cache_meta(&state.data_dir);
    serde_json::json!({
        "shields": cfg.shields_enabled,
        "blockedCount": cfg.blocked_count,
        "allowlist": cfg.allowlisted_sites,
        "customDomains": cfg.custom_domains,
        "incognito": incognito,
        "bookmarks": bookmarks,
        "history": history,
        "blocklistCount": ab_meta.count,
        "blocklistUpdatedAt": ab_meta.updated_at,
        "blocklistVersion": ab_meta.version,
        "blocklistExceptions": ab_meta.exceptions,
        "blocklistSources": ab_meta.source_status,
    })
    .to_string()
}

async fn write_bridge_json(socket: &mut tokio::net::TcpStream, body: &str) {
    use tokio::io::AsyncWriteExt;
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = socket.write_all(resp.as_bytes()).await;
}

async fn start_capture_bridge(
    app: AppHandle,
    expected_token: String,
    captured_items: Arc<tokio::sync::Mutex<Vec<CapturedMediaItem>>>,
) -> u16 {
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
        return 0;
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);

    tauri::async_runtime::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let app = app.clone();
            let token = expected_token.clone();
            let items = Arc::clone(&captured_items);
            tokio::spawn(async move {
                let mut raw_buf = Vec::with_capacity(4096);
                let mut tmp = [0u8; 4096];
                loop {
                    let Ok(Ok(n)) = tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        socket.read(&mut tmp),
                    )
                    .await
                    else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    raw_buf.extend_from_slice(&tmp[..n]);
                    if raw_buf.windows(4).any(|w| w == b"\r\n\r\n") || raw_buf.len() >= 65_536 {
                        break;
                    }
                }
                if raw_buf.is_empty() {
                    return;
                }
                let req = String::from_utf8_lossy(&raw_buf);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("");
                if let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{path}")) {
                    let mut req_token = None;
                    let mut captured_url = None;
                    let mut aux_url = None;
                    let mut aux_title = None;
                    let mut aux_host = None;
                    let mut aux_enabled: Option<bool> = None;
                    let mut custom_name = None;
                    let mut ref_hdr = None;
                    let mut origin_hdr = None;
                    let mut ua_hdr = None;
                    let mut cookie_hdr = None;
                    let mut ct_param = None;
                    let mut size_param = None;
                    let mut quality_param = None;
                    let mut blocked_flag = false;
                    let mut dl_flag = false;
                    let mut frame_flag = false;
                    for (k, v) in parsed.query_pairs() {
                        if k == "token" {
                            req_token = Some(v.into_owned());
                        } else if k == "url" {
                            let owned = v.into_owned();
                            captured_url = Some(owned.clone());
                            aux_url = Some(owned);
                        } else if k == "title" {
                            aux_title = Some(v.into_owned());
                        } else if k == "host" {
                            aux_host = Some(v.into_owned());
                        } else if k == "enabled" {
                            aux_enabled = Some(v == "1" || v.eq_ignore_ascii_case("true"));
                        } else if k == "name" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                custom_name = Some(trimmed.to_string());
                            }
                        } else if k == "ref" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                ref_hdr = Some(trimmed.to_string());
                            }
                        } else if k == "origin" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                origin_hdr = Some(trimmed.to_string());
                            }
                        } else if k == "ua" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                ua_hdr = Some(trimmed.to_string());
                            }
                        } else if k == "cookie" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                cookie_hdr = Some(trimmed.to_string());
                            }
                        } else if k == "ct" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                ct_param = Some(trimmed.to_string());
                            }
                        } else if k == "size" {
                            if let Ok(sz) = v.trim().parse::<u64>() {
                                size_param = Some(sz);
                            }
                        } else if k == "quality" {
                            let trimmed = v.trim();
                            if !trimmed.is_empty() {
                                quality_param = Some(trimmed.to_string());
                            }
                        } else if k == "blocked" && v == "1" {
                            blocked_flag = true;
                        } else if k == "dl" && v == "1" {
                            dl_flag = true;
                        } else if k == "frame" && v == "1" {
                            frame_flag = true;
                        }
                    }
                    if req_token.as_deref() != Some(token.as_str()) {
                        eprintln!("[capture] 401 unauthorized token on {}", parsed.path());
                        let _ = socket
                            .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                        return;
                    }
                    if parsed.path() == "/clear" {
                        items.lock().await.clear();
                    } else if parsed.path() == "/list" {
                        let list = items.lock().await.clone();
                        let body = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                        return;
                    } else if parsed.path() == "/browser/state" {
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/shields" {
                        let enabled = aux_enabled.unwrap_or(true);
                        {
                            let state = app.state::<AppState>();
                            state
                                .mobile_shields
                                .store(enabled, std::sync::atomic::Ordering::Relaxed);
                            {
                                let mut guard = state.adblock_config.write().await;
                                guard.shields_enabled = enabled;
                                save_adblock_config(&state.data_dir, &guard);
                            }
                            sync_android_bridge_from_state(&state).await;
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/allowlist" {
                        if let Some(host) = aux_host.clone() {
                            let clean = host.trim().to_ascii_lowercase();
                            if !clean.is_empty() {
                                let state = app.state::<AppState>();
                                {
                                    let mut guard = state.adblock_config.write().await;
                                    if let Some(pos) = guard
                                        .allowlisted_sites
                                        .iter()
                                        .position(|h| h == &clean)
                                    {
                                        guard.allowlisted_sites.remove(pos);
                                    } else {
                                        guard.allowlisted_sites.push(clean);
                                    }
                                    save_adblock_config(&state.data_dir, &guard);
                                }
                                sync_android_bridge_from_state(&state).await;
                            }
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/incognito" {
                        let enabled = aux_enabled.unwrap_or(false);
                        {
                            let state = app.state::<AppState>();
                            state
                                .mobile_incognito
                                .store(enabled, std::sync::atomic::Ordering::Relaxed);
                            sync_android_bridge_from_state(&state).await;
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/bookmark" {
                        if let Some(u) = aux_url.clone() {
                            if let Ok(parsed_url) = validate_download_url(&u) {
                                let title = aux_title
                                    .clone()
                                    .filter(|t| !t.trim().is_empty())
                                    .unwrap_or_else(|| u.clone());
                                let state = app.state::<AppState>();
                                let _ = state
                                    .engine
                                    .storage
                                    .add_bookmark(parsed_url.as_str(), &title)
                                    .await;
                            }
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/history_add" {
                        if let Some(u) = aux_url.clone() {
                            let incognito = app
                                .state::<AppState>()
                                .mobile_incognito
                                .load(std::sync::atomic::Ordering::Relaxed);
                            if !incognito && is_clean_history_url(&u) {
                                if let Ok(parsed_url) = validate_download_url(&u) {
                                    let title = aux_title
                                        .clone()
                                        .filter(|t| !t.trim().is_empty())
                                        .unwrap_or_else(|| u.clone());
                                    let state = app.state::<AppState>();
                                    let _ = state
                                        .engine
                                        .storage
                                        .add_history(parsed_url.as_str(), &title)
                                        .await;
                                }
                            }
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/history_clear" {
                        {
                            let state = app.state::<AppState>();
                            let _ = state.engine.storage.clear_history().await;
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/reset_blocked" {
                        {
                            let state = app.state::<AppState>();
                            let mut guard = state.adblock_config.write().await;
                            guard.blocked_count = 0;
                            save_adblock_config(&state.data_dir, &guard);
                        }
                        let body = build_browser_bridge_state_json(&app).await;
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if parsed.path() == "/browser/adblock/update" {
                        let (meta, refreshed) = refresh_adblock_cache(&app, true).await;
                        let body = adblock_update_json(&meta, refreshed).to_string();
                        write_bridge_json(&mut socket, &body).await;
                        return;
                    } else if blocked_flag {
                        let state = app.state::<AppState>();
                        let total_blocked = {
                            let mut guard = state.adblock_config.write().await;
                            guard.blocked_count = guard.blocked_count.saturating_add(1);
                            save_adblock_config(&state.data_dir, &guard);
                            guard.blocked_count
                        };
                        let _ = app.emit("browser-shield-blocked", total_blocked);
                    } else if let Some(target) = captured_url {
                        let low_src = target.to_lowercase();
                        let is_torrent_src = low_src.starts_with("magnet:?")
                            || low_src.ends_with(".torrent")
                            || low_src.contains(".torrent?");
                        if is_torrent_src || validate_download_url(&target).is_ok() {
                            let kind = media_engine::classify_url(&target, ct_param.as_deref());
                            let mut fwd_headers = HashMap::new();
                            if let Some(r) = ref_hdr.clone() {
                                fwd_headers.insert("Referer".to_string(), r);
                            }
                            if let Some(o) = origin_hdr.clone() {
                                fwd_headers.insert("Origin".to_string(), o);
                            }
                            if let Some(u) = ua_hdr.clone() {
                                fwd_headers.insert("User-Agent".to_string(), u);
                            }
                            if let Some(c) = cookie_hdr.clone() {
                                fwd_headers.insert("Cookie".to_string(), c);
                            }
                            let fwd_headers_opt = if fwd_headers.is_empty() {
                                None
                            } else {
                                Some(fwd_headers.clone())
                            };
                            if dl_flag {
                                if is_torrent_src {
                                    // Native browser magnet/.torrent path: kick the foreground
                                    // service immediately so metadata discovery is not frozen.
                                    start_android_foreground_service();
                                }
                                let app_dl = app.clone();
                                let url_dl = target.clone();
                                let name_dl = custom_name.clone();
                                tauri::async_runtime::spawn(async move {
                                    let state = app_dl.state::<AppState>();
                                    let Ok(settings) = state
                                        .engine
                                        .storage
                                        .get_settings(&state.default_dest)
                                        .await
                                    else {
                                        return;
                                    };
                                    let low = url_dl.to_lowercase();
                                    if low.starts_with("magnet:?")
                                        || low.ends_with(".torrent")
                                        || low.contains(".torrent?")
                                    {
                                        let display = name_dl
                                            .clone()
                                            .filter(|n| !n.trim().is_empty())
                                            .unwrap_or_else(|| {
                                                torrent_source_display_name(&url_dl)
                                            });
                                        let started_at = std::time::Instant::now();
                                        let pending_id = state
                                            .pending_next_id
                                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                        {
                                            let mut pending = state.pending_torrents.lock().await;
                                            pending.push(PendingTorrent {
                                                id: pending_id,
                                                name: display,
                                                source: url_dl.clone(),
                                                destination: settings.default_destination.clone(),
                                                started_at,
                                            });
                                        }
                                        let pending_ref = Arc::clone(&state.pending_torrents);
                                        let pending_ref_outer = Arc::clone(&state.pending_torrents);
                                        let torrents_bg = Arc::clone(&state.torrents);
                                        let storage_bg = state.engine.storage.clone();
                                        let dest_bg = settings.default_destination.clone();
                                        let url_bg = url_dl.clone();
                                        let app_inner = app_dl.clone();
                                        let inner = tauri::async_runtime::spawn(async move {
                                            let res = torrents_bg
                                                .add_torrent_to_dir_started(
                                                    &url_bg,
                                                    Some(&dest_bg),
                                                    Some(started_at),
                                                )
                                                .await;
                                            let still_pending = {
                                                let mut pending = pending_ref.lock().await;
                                                let existed =
                                                    pending.iter().any(|t| t.id == pending_id);
                                                pending.retain(|t| t.id != pending_id);
                                                existed
                                            };
                                            match res {
                                                Ok(progress) => {
                                                    if !still_pending {
                                                        let _ = torrents_bg
                                                            .delete_torrent(progress.id, true)
                                                            .await;
                                                        return;
                                                    }
                                                    let _ = storage_bg
                                                        .upsert_saved_torrent(&SavedTorrent {
                                                            info_hash: progress.info_hash,
                                                            source: url_bg.clone(),
                                                            name: progress.name,
                                                            destination: dest_bg,
                                                            status: progress.status,
                                                        })
                                                        .await;
                                                    let _ = app_inner
                                                        .emit("browser-magnet-captured", url_bg);
                                                }
                                                Err(e) => {
                                                    if still_pending {
                                                        let _ = app_inner
                                                            .emit("torrent-error", e.to_string());
                                                    }
                                                }
                                            }
                                        });
                                        if let Err(join_err) = inner.await {
                                            {
                                                let mut pending = pending_ref_outer.lock().await;
                                                pending.retain(|t| t.id != pending_id);
                                            }
                                            let _ = app_dl.emit(
                                                "torrent-error",
                                                format!(
                                                    "Torrent background task panicked: {join_err}"
                                                ),
                                            );
                                        }
                                        return;
                                    }
                                    if kind == MediaKind::Hls
                                        || kind == MediaKind::Dash
                                        || low.contains(".m3u8")
                                        || low.contains(".mpd")
                                    {
                                        let is_dash =
                                            kind == MediaKind::Dash || low.contains(".mpd");
                                        let base_name = name_dl
                                            .map(|n| normalize_stream_filename(&n))
                                            .unwrap_or_else(|| {
                                                format!(
                                                    "video_{}.mp4",
                                                    uuid::Uuid::new_v4()
                                                        .to_string()
                                                        .chars()
                                                        .take(8)
                                                        .collect::<String>()
                                                )
                                            });
                                        let reserved =
                                            reserved_destination_paths(&state.engine.storage).await;
                                        let Ok(dest) = unique_destination_path_with_reserved(
                                            Path::new(&settings.default_destination),
                                            &base_name,
                                            &reserved,
                                        ) else {
                                            return;
                                        };
                                        let final_name = dest
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or(base_name);
                                        let media_type_str = if is_dash { "DASH" } else { "HLS" };
                                        let job = DownloadProgress {
                                            id: uuid::Uuid::new_v4().to_string(),
                                            url: url_dl.clone(),
                                            filename: final_name.clone(),
                                            destination: dest.to_string_lossy().to_string(),
                                            downloaded_bytes: 0,
                                            total_bytes: None,
                                            speed_bytes_per_second: 0,
                                            eta_seconds: None,
                                            percentage: Some(0.0),
                                            connections: 6,
                                            priority: DownloadPriority::Normal,
                                            category: infer_category(&final_name),
                                            status: DownloadStatus::Queued,
                                            error: None,
                                            media_type: Some(media_type_str.to_string()),
                                            parts_done: None,
                                            parts_total: None,
                                            duration_secs: None,
                                            resolution: None,
                                            source_page: None,
                                            date_added: Some(now_iso_lite()),
                                            wifi_only: false,
                                            can_resume: Some(true),
                                        };
                                        {
                                            let mut g = state.download_meta.write().await;
                                            g.insert(
                                                job.id.clone(),
                                                DownloadMeta {
                                                    media_type: Some(media_type_str.to_string()),
                                                    date_added: job.date_added.clone(),
                                                    can_resume: Some(true),
                                                    headers: fwd_headers_opt.unwrap_or_default(),
                                                    ..Default::default()
                                                },
                                            );
                                            save_download_meta(&state.data_dir, &g);
                                        }
                                        let _ = state.engine.storage.upsert_download(&job).await;
                                        let _ = app_dl.emit("download-progress", job);
                                        pump_download_queue(
                                            app_dl.clone(),
                                            Arc::clone(&state.engine),
                                            state.data_dir.clone(),
                                            state.default_dest.clone(),
                                            Arc::clone(&state.download_meta),
                                            Arc::clone(&state.media_pause_flags),
                                        )
                                        .await;
                                        return;
                                    }
                                    state
                                        .engine
                                        .set_global_speed_limit(settings.global_speed_limit_bps);
                                    let req = DownloadRequest {
                                        url: url_dl,
                                        filename: name_dl,
                                        destination: None,
                                        connections: None,
                                        priority: None,
                                        headers: fwd_headers_opt,
                                        ..Default::default()
                                    };
                                    match state
                                        .engine
                                        .create_job(
                                            req,
                                            &settings.default_destination,
                                            settings.default_connections,
                                        )
                                        .await
                                    {
                                        Ok(job) => {
                                            let _ = app_dl.emit("download-progress", job);
                                            pump_download_queue(
                                                app_dl.clone(),
                                                Arc::clone(&state.engine),
                                                state.data_dir.clone(),
                                                state.default_dest.clone(),
                                                Arc::clone(&state.download_meta),
                                                Arc::clone(&state.media_pause_flags),
                                            )
                                            .await;
                                        }
                                        Err(e) => {
                                            let _ = app_dl.emit("download-error", e.to_string());
                                        }
                                    }
                                });
                            } else if frame_flag {
                                let app_fr = app.clone();
                                let items_fr = Arc::clone(&items);
                                let frame_url = target.clone();
                                let frame_hdrs = fwd_headers_opt.clone();
                                tauri::async_runtime::spawn(async move {
                                    let state = app_fr.state::<AppState>();
                                    let client = state.engine.network_client().await;
                                    let html_opt = if let Some(ref h) = frame_hdrs {
                                        client
                                            .get_range_with_headers(&frame_url, None, Some(h))
                                            .await
                                            .ok()
                                            .and_then(|r| {
                                                if r.status().is_success() {
                                                    Some(r)
                                                } else {
                                                    None
                                                }
                                            })
                                    } else {
                                        None
                                    };
                                    let html = if let Some(r) = html_opt {
                                        r.text().await.ok()
                                    } else {
                                        client.get_text(&frame_url).await.ok()
                                    };
                                    if let Some(html) = html {
                                        for found in scan_page_links(&html, &frame_url) {
                                            let host = url::Url::parse(&found.url)
                                                .ok()
                                                .and_then(|u| u.host_str().map(str::to_string))
                                                .unwrap_or_default();
                                            let fname =
                                                infer_capture_filename(&found.url, None, None);
                                            push_captured_item(
                                                &items_fr,
                                                &app_fr,
                                                CapturedMediaItem {
                                                    url: found.url,
                                                    kind: found.kind,
                                                    filename: fname,
                                                    content_type: None,
                                                    size_bytes: None,
                                                    quality: None,
                                                    host,
                                                    headers: frame_hdrs.clone().unwrap_or_default(),
                                                },
                                            )
                                            .await;
                                        }
                                    }
                                });
                            } else {
                                let host = url::Url::parse(&target)
                                    .ok()
                                    .and_then(|u| u.host_str().map(str::to_string))
                                    .unwrap_or_default();
                                let fname = infer_capture_filename(
                                    &target,
                                    custom_name.as_deref(),
                                    ct_param.as_deref(),
                                );
                                push_captured_item(
                                    &items,
                                    &app,
                                    CapturedMediaItem {
                                        url: target,
                                        kind,
                                        filename: fname,
                                        content_type: ct_param,
                                        size_bytes: size_param,
                                        quality: quality_param,
                                        host,
                                        headers: fwd_headers,
                                    },
                                )
                                .await;
                            }
                        } else if parsed.path().starts_with("/handoff") {
                            // Legacy Device Transfer endpoints were replaced by the /adm/* protocol.
                            let body = "{\"error\":\"Legacy transfer endpoint removed\"}";
                            let resp = format!(
                                "HTTP/1.1 410 Gone\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = socket.write_all(resp.as_bytes()).await;
                            return;
                        } else {
                            eprintln!("[capture] rejected url={target}");
                        }
                    }
                }
                let _ = socket
                    .write_all(b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });

    port
}

fn is_local_app_url(url: &url::Url) -> bool {
    if url.scheme() == "tauri" {
        return true;
    }
    matches!(
        url.host_str(),
        Some("tauri.localhost") | Some("localhost") | Some("127.0.0.1")
    )
}

fn build_browser_init_js(
    port: u16,
    token: &str,
    cfg: &AdblockConfig,
    home_url: Option<&str>,
) -> String {
    if port == 0 {
        return String::new();
    }
    let home_json = serde_json::to_string(&home_url).unwrap_or_else(|_| "null".to_string());
    // Compact JS-side shield list only: DEFAULT_AD_HOSTS + common popup networks.
    // The full (tens of thousands) filter-list cache is enforced natively in Kotlin,
    // never injected into page JS.
    let mut js_ad_hosts: Vec<&str> = Vec::with_capacity(DEFAULT_AD_HOSTS.len() + POPUP_AD_HOSTS.len());
    for h in DEFAULT_AD_HOSTS.iter().chain(POPUP_AD_HOSTS.iter()) {
        if !js_ad_hosts.iter().any(|x| x.eq_ignore_ascii_case(h)) {
            js_ad_hosts.push(h);
        }
    }
    let ad_hosts_json = serde_json::to_string(&js_ad_hosts).unwrap_or_else(|_| "[]".to_string());
    let custom_hosts_json =
        serde_json::to_string(&cfg.custom_domains).unwrap_or_else(|_| "[]".to_string());
    let allowlist_json =
        serde_json::to_string(&cfg.allowlisted_sites).unwrap_or_else(|_| "[]".to_string());
    let shields = cfg.shields_enabled;
    format!(
        r#"(function() {{
  if (window.__admInitDone) return;
  window.__admInitDone = true;
  const ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&url=";
  const LIST_ENDPOINT = "http://127.0.0.1:{port}/list?token={token}";
  const CLEAR_ENDPOINT = "http://127.0.0.1:{port}/clear?token={token}";
  const DL_ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&dl=1&url=";
  const SHIELD_PING = "http://127.0.0.1:{port}/capture?token={token}&blocked=1";
  const SHIELDS = {shields};
  const HOME_URL = {home_json};
  const AD_HOSTS = {ad_hosts_json};
  const CUSTOM_AD_HOSTS = {custom_hosts_json};
  const SITE_ALLOWLIST = {allowlist_json};
  const PAGE_HOST = (location.hostname || '').toLowerCase();
  const SITE_ALLOWED = SITE_ALLOWLIST.some((d) => PAGE_HOST === d || PAGE_HOST.endsWith('.' + d));
  const ACTIVE_SHIELDS = SHIELDS && !SITE_ALLOWED;
  const VIDEO_HOSTS = ["googlevideo.com","youtube.com","ytimg.com","vimeo.com","dailymotion.com","netflix.com","twitch.tv","facebook.com","instagram.com","tiktok.com","akamaihd.net","cloudfront.net","azureedge.net","fastly.net","jwpltx.com","vimeocdn.com","brightcove.com","brightcove.net"];
  function isAd(u) {{
    try {{
      const h = new URL(u, location.href).hostname.toLowerCase();
      if (CUSTOM_AD_HOSTS.some((d) => h === d || h.endsWith('.' + d))) return true;
      if (VIDEO_HOSTS.some((d) => h === d || h.endsWith('.' + d))) return false;
      return AD_HOSTS.some((d) => h === d || h.endsWith('.' + d));
    }} catch (_) {{ return false; }}
  }}
  const IS_CHALLENGE_PAGE = /cloudflare\.com$/i.test(location.hostname) || location.pathname.startsWith('/cdn-cgi/');
  if (ACTIVE_SHIELDS && !IS_CHALLENGE_PAGE && !document.getElementById('__adm_cosmetic_css')) {{
    try {{
      const injectCosmetic = () => {{
        try {{
          if (document.getElementById('__adm_cosmetic_css')) return;
          const st = document.createElement('style');
          st.id = '__adm_cosmetic_css';
          st.textContent = '.adsbygoogle,ins.adsbygoogle,[id^="div-gpt-ad"],iframe[src*="doubleclick.net"],iframe[src*="googlesyndication.com"],[class*="ad-banner"],[class*="sticky-ad"]{{display:none!important;visibility:hidden!important;height:0!important;}}';
          const parent = document.head || document.documentElement;
          if (parent) parent.appendChild(st);
        }} catch (_) {{}}
      }};
      if (document.head || document.documentElement) injectCosmetic();
      else document.addEventListener('DOMContentLoaded', injectCosmetic, {{ once: true }});
    }} catch (_) {{}}
  }}
  const origFetchRef = window.fetch.bind(window);
  const HAS_WV2 = !!(window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function' && !window.AdmBridge);
  const nativePending = new Map();
  function postNative(msg) {{
    try {{
      if (!HAS_WV2) return false;
      window.chrome.webview.postMessage('__adm__' + JSON.stringify(msg));
      return true;
    }} catch (_) {{ return false; }}
  }}
  if (window === window.top && HAS_WV2) {{
    try {{
      window.chrome.webview.addEventListener('message', (ev) => {{
        try {{
          const raw = typeof ev.data === 'string' ? ev.data : '';
          if (!raw.startsWith('__adm__')) return;
          const msg = JSON.parse(raw.slice(7));
          if (msg && msg.type === 'list' && Array.isArray(msg.items)) {{
            applyCapturedList(msg.items);
          }} else if (msg && msg.type === 'result' && msg.reqId) {{
            const key = String(msg.reqId);
            const cb = nativePending.get(key);
            if (cb) {{
              nativePending.delete(key);
              cb(!!msg.ok, String(msg.error || ''));
            }}
          }}
        }} catch (_) {{}}
      }});
    }} catch (_) {{}}
  }}
  function sendClear() {{
    try {{
      if (window.AdmBridge && typeof window.AdmBridge.clearCaptured === 'function') {{
        window.AdmBridge.clearCaptured();
        return Promise.resolve();
      }}
    }} catch (_) {{}}
    if (postNative({{ type: 'clear' }})) return Promise.resolve();
    return origFetchRef(CLEAR_ENDPOINT).catch(() => {{}});
  }}
  function sendShieldPing() {{
    try {{
      if (window.AdmBridge && typeof window.AdmBridge.reportShieldBlocked === 'function') {{
        window.AdmBridge.reportShieldBlocked();
        return;
      }}
    }} catch (_) {{}}
    if (postNative({{ type: 'shield' }})) return;
    origFetchRef(SHIELD_PING).catch(() => {{}});
  }}
  const clearPromise = window === window.top
    ? sendClear()
    : Promise.resolve();
  const seen = new Set();
  const seenFrames = new Set();
  const captured = [];
  const VIDEO_STREAM_RE = /\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v)(\?|$)/i;
  const MEDIA_RE = /\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v|m4s|ts|m2ts|flv|vob|3gp|ogv|mp3|m4a|aac|flac|wav|ogg|opus|m4b|wma|amr|vtt|srt|ass|ssa|sub|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\.gz|iso|exe|msi|apk|torrent)(\?|$)/i;
  const PREVIEW_NOISE_RE = /(preview|thumb|thumbnail|teaser|ad_clip|vast|vmap|doubleclick|googlesyndication)/i;
  function isVideoOrStreamUrl(abs) {{
    if (VIDEO_STREAM_RE.test(abs)) return true;
    const low = abs.toLowerCase();
    return low.includes('/videoplayback') || low.includes('mime=video') || low.includes('mime%3dvideo') || low.includes('.m3u8') || low.includes('.mpd');
  }}
  function isMediaUrl(abs) {{
    if (MEDIA_RE.test(abs)) return true;
    const low = abs.toLowerCase();
    return low.includes('/videoplayback') || low.includes('googlevideo.com') || low.includes('/api/timedtext') || low.includes('mime=video') || low.includes('mime%3dvideo') || low.includes('mime=audio') || low.includes('mime%3daudio') || low.includes('.m3u8') || low.includes('.mpd');
  }}
  function normalizeAndDescribe(abs) {{
    try {{
      if (abs.toLowerCase().startsWith('magnet:?')) {{
        const dn = new URL(abs).searchParams.get('dn') || 'Torrent Magnet';
        return {{ url: abs, key: abs, label: '🧲 ' + dn, filename: '', isTorrent: true }};
      }}
      const u = new URL(abs);
      if (u.pathname.includes('/videoplayback')) {{
        u.searchParams.delete('range');
        u.searchParams.delete('rn');
        u.searchParams.delete('rbuf');
        const mime = (u.searchParams.get('mime') || '').toLowerCase();
        const itag = u.searchParams.get('itag') || '';
        const vid = u.searchParams.get('id') || '';
        const isAud = mime.startsWith('audio/');
        const ext = mime.includes('webm') ? 'webm' : (isAud ? 'm4a' : 'mp4');
        const key = 'yt:' + vid + ':' + (itag || mime) + ':' + u.pathname;
        const label = (isAud ? '🔊 Audio' : '🎬 Video') + ' (' + ext.toUpperCase() + (itag ? ' · #' + itag : '') + ')';
        const filename = (isAud ? 'audio_' : 'video_') + (itag || 'stream') + '.' + ext;
        return {{ url: u.toString(), key, label, filename, isTorrent: false }};
      }}
      if (u.pathname.includes('/api/timedtext')) {{
        const lang = u.searchParams.get('lang') || 'sub';
        return {{ url: abs, key: abs, label: '📝 Subtitle (' + lang + ')', filename: 'subtitle_' + lang + '.vtt', isTorrent: false }};
      }}
      const tail = u.pathname.split('/').pop() || u.hostname;
      const isTor = /\.torrent(\?|$)/i.test(abs);
      let icon = '⬇ ';
      if (/\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v)(\?|$)/i.test(abs)) icon = '🎬 ';
      else if (/\.(mp3|m4a|aac|flac|wav|ogg|opus)(\?|$)/i.test(abs)) icon = '🔊 ';
      else if (/\.(vtt|srt|ass|ssa|sub)(\?|$)/i.test(abs)) icon = '📝 ';
      else if (/\.(pdf|doc|docx|ppt|pptx|xls|xlsx|epub)(\?|$)/i.test(abs)) icon = '📄 ';
      else if (/\.(zip|rar|7z|iso|apk|exe|torrent)(\?|$)/i.test(abs)) icon = isTor ? '🧲 ' : '📦 ';
      return {{ url: abs, key: abs, label: icon + tail, filename: '', isTorrent: isTor }};
    }} catch (_) {{
      return {{ url: abs, key: abs, label: abs, filename: '', isTorrent: false }};
    }}
  }}
  const NON_MEDIA_EXT_RE = /\.(js|mjs|css|png|jpe?g|gif|svg|webp|ico|woff2?|ttf|eot|otf|json|html?|xml|wasm)(\?|$)/i);
  // Normalize key for deduplication: lowercase, strip query and fragment
  // For magnet URLs, use the info hash (xt parameter) as the unique key
  function normalizeKeyForDedup(k) {{
    try {{
      if (typeof k !== 'string') return k;
      if (k.toLowerCase().startsWith('magnet:?')) {{
        try {{
          const m = new URL(k);
          const xt = m.searchParams.get('xt') || '';
          if (xt) return 'magnet:' + xt.toLowerCase();
        }} catch {{}}
      }}
      return k.toLowerCase().split('?')[0].split('#')[0];
    }} catch {{ return k.toLowerCase().split('?')[0].split('#')[0]; }}
  }}
  function addCapturedItem(abs, force, meta) {{
    if (!meta) {{
      if (!force && !isMediaUrl(abs)) return;
      if (force && NON_MEDIA_EXT_RE.test(abs)) return;
    }}
    const info = normalizeAndDescribe(abs);
    if (meta && typeof meta === 'object') {{
      const k = String(meta.kind || '').toLowerCase();
      let icon = '⬇ ';
      if (k === 'hls' || k === 'dash' || k === 'video') icon = '🎬 ';
      else if (k === 'audio') icon = '🔊 ';
      else if (k === 'subtitle') icon = '📝 ';
      else if (k === 'document') icon = '📄 ';
      else if (k === 'archive') icon = '📦 ';
      else if (info.isTorrent) icon = '🧲 ';
      const fname = meta.filename || info.filename || '';
      const q = meta.quality ? ' · ' + meta.quality : '';
      const sz = meta.sizeBytes ? ' · ' + (meta.sizeBytes >= 1048576 ? (meta.sizeBytes / 1048576).toFixed(1) + ' MB' : Math.round(meta.sizeBytes / 1024) + ' KB') : '';
      if (fname) {{
        info.filename = fname;
        info.label = icon + fname + q + sz;
      }} else if (q || sz) {{
        info.label = info.label + q + sz;
      }}
    }}
    const normKey = normalizeKeyForDedup(info.key);
    if (seen.has(normKey)) return;
    seen.add(normKey);
    captured.unshift(info);
    return info;
  }}
  function hdrQuery() {{
    let q = '&ref=' + encodeURIComponent(location.href);
    if (location.origin && location.origin !== 'null') q += '&origin=' + encodeURIComponent(location.origin);
    if (navigator.userAgent) q += '&ua=' + encodeURIComponent(navigator.userAgent);
    try {{
      const pageTitle = String(document.title || '').slice(0, 200);
      if (pageTitle) q += '&title=' + encodeURIComponent(pageTitle);
    }} catch (_) {{}}
    try {{
      if (document.cookie && document.cookie.length <= 2048) {{
        q += '&cookie=' + encodeURIComponent(document.cookie);
      }}
    }} catch (_) {{}}
    return q;
  }}
  function report(u, force, isVideoPlay, extraCt) {{
    try {{
      if (u && typeof u === 'object' && typeof u.href === 'string') u = u.href;
      if (!u || typeof u !== 'string') return;
      if (u.startsWith("http://127.0.0.1:{port}/")) return;
      const abs = u.toLowerCase().startsWith('magnet:?') ? u : new URL(u, location.href).toString();
      if (abs.startsWith("http://127.0.0.1:{port}/")) return;
      if (!/^(https?:\/\/|magnet:\?)/i.test(abs)) return;
      if (isAd(abs)) return;
      // Only capture video/stream URLs when triggered by actual playback or manifest/video response
      if (isVideoOrStreamUrl(abs) && !isVideoPlay) return;
      if (isVideoPlay && PREVIEW_NOISE_RE.test(abs)) return;
      const info = addCapturedItem(abs, !!force);
      if (info) {{
        if (window !== window.top) {{
          try {{ window.top.postMessage({{ __admCapture: true, url: info.url }}, '*'); }} catch (_) {{}}
        }}
        try {{
          if (window.AdmBridge && typeof window.AdmBridge.reportCaptured === 'function') {{
            let ck = '';
            try {{ if (document.cookie && document.cookie.length <= 2048) ck = document.cookie; }} catch (_) {{}}
            const orig = (location.origin && location.origin !== 'null') ? location.origin : '';
            let pageTitle = '';
            try {{ pageTitle = String(document.title || '').slice(0, 200); }} catch (_) {{}}
            window.AdmBridge.reportCaptured(info.url, location.href, orig, navigator.userAgent || '', ck, extraCt || '', pageTitle);
            return;
          }}
        }} catch (_) {{}}
        let ck2 = '';
        try {{ if (document.cookie && document.cookie.length <= 2048) ck2 = document.cookie; }} catch (_) {{}}
        const orig2 = (location.origin && location.origin !== 'null') ? location.origin : '';
        let pageTitle2 = '';
        try {{ pageTitle2 = String(document.title || '').slice(0, 200); }} catch (_) {{}}
        if (postNative({{ type: 'capture', url: info.url, referer: location.href, origin: orig2, ua: navigator.userAgent || '', cookie: ck2, ct: extraCt || '', title: pageTitle2, filename: info.filename || '', isTorrent: !!info.isTorrent }})) return;
        let q = ENDPOINT + encodeURIComponent(info.url) + hdrQuery();
        if (extraCt) q += '&ct=' + encodeURIComponent(extraCt);
        origFetchRef(q).catch(() => {{}});
      }}
    }} catch (_) {{}}
  }}
  if (window === window.top) {{
    window.addEventListener('message', (e) => {{
      try {{
        if (!e || !e.source) return;
        if (e.data && e.data.__admCapture === true && typeof e.data.url === 'string' && /^https?:\/\//i.test(e.data.url)) {{
          report(e.data.url, true, true);
        }}
      }} catch (_) {{}}
    }});
  }}
  function isMediaContentType(ct) {{
    if (!ct) return false;
    const low = ct.toLowerCase();
    return low.startsWith('video/') || low.startsWith('audio/') || low.includes('mpegurl') || low.includes('dash+xml') || low.includes('application/pdf');
  }}
  function isManifestPeekUrl(u) {{
    try {{
      if (!u || typeof u !== 'string') return false;
      const low = u.toLowerCase();
      const path = low.split('?')[0].split('#')[0];
      if (!(path.includes('master') || path.includes('playlist') || path.includes('/hls/') || path.includes('/m3/'))) return false;
      if (/\.(js|mjs|css|map|woff2?|ttf|json|jpe?g|png|webp|gif|svg|ico)($|\?)/i.test(path)) return false;
      if (/(\/seg|\/segment|\/chunk|\/frag|\/init\.)/i.test(path)) return false;
      if (/_[0-9]{{2,}}\.[a-z0-9]{{1,5}}($|\?)|_[0-9]{{3,}}($|\?)/i.test(path)) return false;
      return true;
    }} catch (_) {{ return false; }}
  }}
  function peekManifestResponse(res, resUrl) {{
    try {{
      if (!res || !isManifestPeekUrl(resUrl)) return;
      if (res.body && typeof res.body.getReader === 'function') {{
        const reader = res.clone().body.getReader();
        reader.read().then((step) => {{
          try {{
            if (step && !step.done && step.value && step.value.length) {{
              const head = new TextDecoder().decode(step.value.slice(0, 256));
              if (/^\s*(#EXTM3U|<MPD\b)/i.test(head)) {{
                report(resUrl, true, true, '');
              }}
            }}
          }} catch (_) {{}}
          try {{ reader.cancel().catch(() => {{}}); }} catch (_) {{}}
        }}).catch(() => {{}});
      }}
    }} catch (_) {{}}
  }}
  function inspectManifestPayload(url, ct, txt) {{
    if (!txt || typeof txt !== 'string') return;
    const head = txt.slice(0, 256);
    if (/^\s*(#EXTM3U|<MPD\b)/i.test(head)) {{
      report(url, true, true, ct);
      return;
    }}
    if (ct && ct.toLowerCase().includes('json') && txt.length <= 65536) {{
      const matches = txt.match(/https?:\\?\/\\?\/[^\s"'<>\\]+(?:\.m3u8|\.mpd|\.mp4)(?:[^\s"'<>\\]*)/gi);
      if (matches) {{
        for (let i = 0; i < Math.min(matches.length, 8); i++) {{
          report(matches[i].replace(/\\\//g, '/'), true, true, ct);
        }}
      }}
    }}
  }}
  if (!IS_CHALLENGE_PAGE) {{
    // Block ad popups / popunders / redirects via window.open when Shields are active.
    // Ad/popup-network hosts are always blocked; blank popups are blocked unless they
    // come from a real user gesture (video players, OAuth flows), which are then
    // inspected natively by onCreateWindow. Non-ad URLs pass through untouched.
    const origWinOpen = window.open;
    window.open = function(u, name, features) {{
      try {{
        if (ACTIVE_SHIELDS) {{
          const raw = (u === undefined || u === null) ? '' : String(u).trim();
          const low = raw.toLowerCase();
          const userGesture = !!(navigator.userActivation && navigator.userActivation.isActive);
          if (!raw || low === 'about:blank' || low === 'javascript:void(0)' || low === 'javascript:;') {{
            if (!userGesture) {{
              sendShieldPing();
              return null;
            }}
          }} else if (isAd(raw)) {{
            sendShieldPing();
            return null;
          }}
        }}
      }} catch (_) {{}}
      return origWinOpen.apply(this, arguments);
    }};
    const origFetch = window.fetch;
    window.fetch = function(input, init) {{
      const u = typeof input === 'string' ? input : (input instanceof URL ? input.href : input?.url);
      if (u && u.startsWith("http://127.0.0.1:{port}/")) {{
        return origFetch.apply(this, arguments);
      }}
      if (ACTIVE_SHIELDS && u && isAd(u)) {{
        sendShieldPing();
        return Promise.reject(new Error("Blocked by ADM Shields"));
      }}
      report(u, false, false);
      return origFetch.apply(this, arguments).then((res) => {{
        try {{
          const ct = res && res.headers ? (res.headers.get('content-type') || '') : '';
          const resUrl = res.url || u;
          if (isManifestPeekUrl(resUrl)) {{
            peekManifestResponse(res, resUrl);
          }}
          if (isMediaContentType(ct)) {{
            report(resUrl, true, true, ct);
          }} else if (!ct || /text\/|octet-stream|xml|json/i.test(ct)) {{
            res.clone().text().then((txt) => inspectManifestPayload(resUrl, ct, txt)).catch(() => {{}});
          }}
        }} catch (_) {{}}
        return res;
      }});
    }};
    const origOpen = XMLHttpRequest.prototype.open;
    const origSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(method, u) {{
      if (ACTIVE_SHIELDS && u && isAd(u)) {{
        sendShieldPing();
        const args = Array.prototype.slice.call(arguments);
        args[1] = 'about:blank';
        return origOpen.apply(this, args);
      }}
      try {{ this.__admUrl = typeof u === 'string' ? u : (u?.href || ''); }} catch (_) {{}}
      report(u, false, false);
      return origOpen.apply(this, arguments);
    }};
    XMLHttpRequest.prototype.send = function() {{
      try {{
        this.addEventListener('load', function() {{
          try {{
            const ct = (this.getResponseHeader && this.getResponseHeader('content-type')) || '';
            const resUrl = this.responseURL || this.__admUrl;
            if (isManifestPeekUrl(resUrl)) {{
              let head = '';
              if ((!this.responseType || this.responseType === 'text') && typeof this.responseText === 'string') {{
                head = this.responseText.slice(0, 256);
              }} else if (this.responseType === 'arraybuffer' && this.response instanceof ArrayBuffer && this.response.byteLength > 0) {{
                head = new TextDecoder().decode(this.response.slice(0, 256));
              }}
              if (head && /^\s*(#EXTM3U|<MPD\b)/i.test(head)) report(resUrl, true, true, ct);
            }}
            if (isMediaContentType(ct)) {{
              report(resUrl, true, true, ct);
            }} else if ((!this.responseType || this.responseType === 'text') && typeof this.responseText === 'string') {{
              inspectManifestPayload(resUrl, ct, this.responseText);
            }} else if (this.responseType === 'arraybuffer' && this.response instanceof ArrayBuffer && this.response.byteLength > 0 && this.response.byteLength < 1048576) {{
              const txt = new TextDecoder().decode(this.response.slice(0, 256));
              inspectManifestPayload(resUrl, ct, txt);
            }}
          }} catch (_) {{}}
        }}, {{ once: true }});
      }} catch (_) {{}}
      return origSend.apply(this, arguments);
    }};
    // Block ad images and iframes (not just fetch/XHR)
    try {{
      const origImgSrc = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src');
      if (origImgSrc && origImgSrc.set && origImgSrc.get) {{
        Object.defineProperty(HTMLImageElement.prototype, 'src', {{
          configurable: true,
          enumerable: true,
          get: origImgSrc.get,
          set(u) {{
            if (ACTIVE_SHIELDS && typeof u === 'string' && isAd(u)) {{
              sendShieldPing();
              origImgSrc.set.call(this, 'about:blank');
              return;
            }}
            origImgSrc.set.call(this, u);
          }}
        }});
      }}
      const origIframeSrc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'src');
      if (origIframeSrc && origIframeSrc.set && origIframeSrc.get) {{
        Object.defineProperty(HTMLIFrameElement.prototype, 'src', {{
          configurable: true,
          enumerable: true,
          get: origIframeSrc.get,
          set(u) {{
            if (ACTIVE_SHIELDS && typeof u === 'string' && isAd(u)) {{
              sendShieldPing();
              origIframeSrc.set.call(this, 'about:blank');
              return;
            }}
            origIframeSrc.set.call(this, u);
          }}
        }});
      }}
    }} catch (_) {{}}
    // Hide common ad element selectors via CSS when Shields are active
    if (ACTIVE_SHIELDS) {{
      try {{
        const style = document.createElement('style');
        style.textContent = `
          [id*="ad-banner" i], [class*="ad-banner" i],
          [id*="ad-container" i], [class*="ad-container" i],
          [id*="ad-unit" i], [class*="ad-unit" i],
          [id*="ad-slot" i], [class*="ad-slot" i],
          [id*="ad-placeholder" i], [class*="ad-placeholder" i],
          [id*="doubleclick" i], [class*="doubleclick" i],
          [id*="googlesyndication" i], [class*="googlesyndication" i],
          [id*="taboola" i], [class*="taboola" i],
          [id*="outbrain" i], [class*="outbrain" i],
          [id*="amazon-adsystem" i], [class*="amazon-adsystem" i],
          .ad-banner, .ad-container, .ad-unit, .ad-slot, .ad-placeholder,
          .adbox, .adslot, .adsbygoogle, .google-ad, .ad-label, .ad-text,
          .advertisement-banner, .ad-network-banner, .ad-network
          {{ display: none !important; visibility: hidden !important; }}
        `;
        document.documentElement?.appendChild(style);
      }} catch (_) {{}}
    }}
    try {{
      if (performance.setResourceTimingBufferSize) performance.setResourceTimingBufferSize(1000);
      const po = new PerformanceObserver((list) => {{
        const entries = list.getEntries();
        for (let i = 0; i < entries.length; i++) report(entries[i].name, false, false);
      }});
      po.observe({{ type: 'resource' }});
    }} catch (_) {{}}
    // Capture video/audio only when actually played (ignoring tiny muted hover-preview thumbnails)
    function isRealMediaElement(el) {{
      if (!el) return false;
      if (el.tagName === 'AUDIO') return true;
      try {{
        const rect = el.getBoundingClientRect();
        if (el.muted && el.loop && (rect.width < 160 || rect.height < 100)) return false;
        if (rect.width > 0 && rect.width < 80 && rect.height > 0 && rect.height < 60) return false;
      }} catch (_) {{}}
      return true;
    }}
    try {{
      const origPlay = HTMLMediaElement.prototype.play;
      HTMLMediaElement.prototype.play = function() {{
        try {{
          if (isRealMediaElement(this)) {{
            report(this.currentSrc || this.src, true, true);
            if (this.querySelectorAll) {{
              this.querySelectorAll('source[src]').forEach((s) => report(s.src, true, true));
            }}
          }}
        }} catch (_) {{}}
        return origPlay.apply(this, arguments);
      }};
      ['play', 'playing'].forEach((ev) => {{
        document.addEventListener(ev, (e) => {{
          const el = e && e.target;
          if (el && (el.tagName === 'VIDEO' || el.tagName === 'AUDIO') && isRealMediaElement(el)) {{
            report(el.currentSrc || el.src, true, true);
            if (el.querySelectorAll) {{
              el.querySelectorAll('source[src]').forEach((s) => report(s.src, true, true));
            }}
          }}
        }}, true);
      }});
    }} catch (_) {{}}
  }}
  function scanPlayerData(data) {{
    try {{
      if (!data || typeof data !== 'object') return;
      if (data.streamingData) {{
        (data.streamingData.formats || []).forEach((f) => f && f.url && report(f.url, true, true));
        (data.streamingData.adaptiveFormats || []).forEach((f) => f && f.url && report(f.url, true, true));
      }}
      if (data.captions && data.captions.playerCaptionsTracklistRenderer) {{
        (data.captions.playerCaptionsTracklistRenderer.captionTracks || []).forEach((c) => c && c.baseUrl && report(c.baseUrl, true, false));
      }}
    }} catch (_) {{}}
  }}
  function scanDom(includeLinks) {{
    if (IS_CHALLENGE_PAGE) return;
    document.querySelectorAll('video, audio').forEach((el) => {{
      if (!el.paused && !el.ended) {{
        report(el.currentSrc || el.src, true, true);
        if (el.querySelectorAll) {{
          el.querySelectorAll('source[src]').forEach((s) => report(s.src, true, true));
        }}
      }}
    }});
    document.querySelectorAll('track[src]').forEach((el) => {{
      report(el.src, true, false);
    }});
    if (includeLinks) {{
      document.querySelectorAll('a[href]').forEach((el) => {{
        report(el.href, false, false);
      }});
    }}
    // Cross-origin safe iframe probing: fetch iframe HTML (with credentials) and scan for media
    document.querySelectorAll('iframe[src]').forEach((fr) => {{
      try {{
        const abs = new URL(fr.src, location.href).toString();
        const low = abs.toLowerCase();
        if (/^https?:\/\//i.test(abs) && !low.includes('cloudflare.com') && !low.includes('/cdn-cgi/') && !low.includes('recaptcha') && !low.includes('hcaptcha') && !seenFrames.has(abs)) {{
          seenFrames.add(abs);
          // Use fetch with credentials to get iframe content, then scan for media URLs
          // Pass the iframe's own URL as referer/origin so embedded media URLs are captured correctly
          const iframeOrigin = (() => {{ try {{ return new URL(abs).origin; }} catch {{ return ''; }} }})();
          let iframeHdrs = '&ref=' + encodeURIComponent(abs);
          if (iframeOrigin && iframeOrigin !== 'null') iframeHdrs += '&origin=' + encodeURIComponent(iframeOrigin);
          origFetchRef(ENDPOINT + encodeURIComponent(abs) + '&frame=1' + iframeHdrs).catch(() => {{}});
        }}
      }} catch (_) {{}}
    }});
    try {{
      const entries = performance.getEntriesByType('resource');
      entries.forEach((entry) => report(entry.name, false, false));
    }} catch (_) {{}}
    scanPlayerData(window.ytInitialPlayerResponse);
  }}

  // MutationObserver for dynamically added media elements (safe for cross-origin iframes).
  // Throttled (>=1000ms) and limited to VIDEO/AUDIO/SOURCE tags: node collection is the
  // only work in the observer callback, all real work happens in the debounced flush.
  let pendingMediaNodes = new Set();
  let mediaFlushTimer = null;
  function flushMediaNodes() {{
    mediaFlushTimer = null;
    const nodes = pendingMediaNodes;
    pendingMediaNodes = new Set();
    nodes.forEach((n) => {{
      try {{
        if (!n || n.nodeType !== 1) return;
        const tag = n.tagName.toUpperCase();
        if (tag === 'VIDEO' || tag === 'AUDIO') {{
          const el = n;
          const handlePlay = () => {{
            try {{
              if (isRealMediaElement(el)) {{
                report(el.currentSrc || el.src, true, true);
                if (el.querySelectorAll) {{
                  el.querySelectorAll('source[src]').forEach((s) => report(s.src, true, true));
                }}
              }}
            }} catch (_) {{}}
          }};
          el.addEventListener('play', handlePlay, {{ once: true }});
          el.addEventListener('playing', handlePlay, {{ once: true }});
        }} else if (tag === 'SOURCE') {{
          const parent = n.parentElement;
          if (parent && (parent.tagName === 'VIDEO' || parent.tagName === 'AUDIO')) {{
            const handlePlay = () => {{
              try {{
                if (n.src) report(n.src, true, true);
              }} catch (_) {{}}
            }};
            parent.addEventListener('play', handlePlay, {{ once: true }});
            parent.addEventListener('playing', handlePlay, {{ once: true }});
          }}
        }}
      }} catch (_) {{}}
    }});
  }}
  try {{
    const mediaObserver = new MutationObserver((records) => {{
      for (let i = 0; i < records.length; i++) {{
        const added = records[i].addedNodes;
        for (let j = 0; j < added.length; j++) {{
          const n = added[j];
          if (n && n.nodeType === 1) {{
            const tag = n.tagName;
            if (tag === 'VIDEO' || tag === 'AUDIO' || tag === 'SOURCE') {{
              pendingMediaNodes.add(n);
            }}
          }}
        }}
      }}
      if (pendingMediaNodes.size > 0 && !mediaFlushTimer) {{
        mediaFlushTimer = setTimeout(flushMediaNodes, 1000);
      }}
    }});
    mediaObserver.observe(document.documentElement || document, {{ childList: true, subtree: true }});
  }} catch (_) {{}}
  let onCountChange = null;
  function applyCapturedList(items) {{
    if (!Array.isArray(items)) return;
    items.forEach((it) => it && it.url && addCapturedItem(it.url, true, it));
    if (onCountChange) onCountChange();
  }}
  if (window === window.top) {{
    window.__admReceiveCapturedList = applyCapturedList;
  }}
  function syncFromBridge() {{
    try {{
      if (window.AdmBridge && typeof window.AdmBridge.getCapturedListJson === 'function') {{
        const raw = window.AdmBridge.getCapturedListJson();
        if (raw) applyCapturedList(JSON.parse(raw));
        return;
      }}
    }} catch (err) {{
      if (!window.__admListErrLogged) {{
        window.__admListErrLogged = true;
        console.warn('[capture] AdmBridge list failed:', err);
      }}
    }}
    if (postNative({{ type: 'list' }})) return;
    origFetchRef(LIST_ENDPOINT)
      .then((r) => r.ok ? r.json() : [])
      .then((items) => applyCapturedList(items))
      .catch((err) => {{
        if (!window.__admListErrLogged) {{
          window.__admListErrLogged = true;
          console.warn('[capture] list fetch failed:', err);
        }}
      }});
  }}
  let lastHref = location.href;
  function handleSpaNav() {{
    if (location.href === lastHref) return;
    lastHref = location.href;
    seen.clear();
    captured.length = 0;
    if (window === window.top) sendClear();
    if (onCountChange) onCountChange();
    setTimeout(() => scanDom(true), 600);
  }}
  try {{
    const origPush = history.pushState;
    history.pushState = function() {{
      const r = origPush.apply(this, arguments);
      handleSpaNav();
      return r;
    }};
    const origReplace = history.replaceState;
    history.replaceState = function() {{
      const r = origReplace.apply(this, arguments);
      handleSpaNav();
      return r;
    }};
    window.addEventListener('popstate', handleSpaNav);
  }} catch (_) {{}}
  function mountBar() {{
    if (window !== window.top) return;
    // Android uses the native toolbar + right-side drawer (MainActivity.kt);
    // never mount the overlapping floating pill there. Desktop is unchanged.
    if (window.AdmBridge) return;
    if (/Android/i.test(navigator.userAgent || '')) return;
    if (window.__admBarMounted || !document.documentElement) return;
    window.__admBarMounted = true;
    const host = document.createElement('div');
    host.id = '__adm-browser-bar-host';
    host.style.cssText = 'position:fixed;bottom:64px;right:10px;z-index:2147483647;pointer-events:none;';
    const shadow = host.attachShadow({{ mode: 'open' }});
    const admBtn = HOME_URL ? '<button id="adm" class="adm" title="Back to ADM">← ADM</button>' : '';
    shadow.innerHTML = `
      <style>
        .wrap {{ display:flex; flex-direction:column; align-items:flex-end; gap:8px; font-family:system-ui,sans-serif; pointer-events:none; }}
        .pill-dock {{ display:flex; align-items:center; gap:6px; padding:5px 7px; border-radius:999px; background:rgba(10,10,10,0.92); backdrop-filter:blur(10px); border:1px solid #333; box-shadow:0 8px 24px rgba(0,0,0,0.65); pointer-events:auto; }}
        .nav-bar {{ display:none; align-items:center; gap:5px; width:min(94vw, 440px); padding:6px 8px; border-radius:12px; background:rgba(10,10,10,0.96); backdrop-filter:blur(10px); border:1px solid #333; box-shadow:0 10px 28px rgba(0,0,0,0.75); pointer-events:auto; box-sizing:border-box; }}
        .nav-bar.open {{ display:flex; }}
        button {{ background:#171717; color:#e5e5e5; border:1px solid #333; border-radius:999px; padding:6px 10px; font-size:12px; cursor:pointer; flex-shrink:0; }}
        button:hover {{ background:#262626; }}
        .adm {{ background:#059669; color:#fff; border-color:#10b981; font-weight:700; }}
        input {{ flex:1; min-width:0; background:#000; color:#fafafa; border:1px solid #333; border-radius:8px; padding:6px 10px; font-size:12px; outline:none; }}
        input:focus {{ border-color:#10b981; }}
        .media {{ font-size:12px; padding:6px 11px; border-radius:999px; background:#262626; color:#d4d4d4; border:1px solid #404040; font-weight:700; white-space:nowrap; cursor:pointer; flex-shrink:0; }}
        .media.has {{ background:#059669; color:#fff; border-color:#10b981; }}
        .drawer {{ display:none; width:min(94vw, 440px); max-height:52vh; overflow:auto; background:#111; border:1px solid #333; border-radius:12px; padding:10px; box-shadow:0 12px 32px rgba(0,0,0,.85); pointer-events:auto; box-sizing:border-box; }}
        .drawer.open {{ display:block; }}
        .row {{ display:flex; align-items:center; justify-content:space-between; gap:8px; padding:7px 0; border-bottom:1px solid #222; font-size:12px; color:#e5e5e5; }}
        .row span {{ overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }}
        .dl {{ background:#10b981; color:#fff; border:none; border-radius:6px; padding:5px 10px; font-size:11px; font-weight:700; cursor:pointer; flex-shrink:0; }}
        .dl.tor {{ background:#9333ea; }}
        .dl:disabled {{ opacity:.65; cursor:default; }}
        .err {{ color:#f87171; font-size:11px; padding:0 0 6px; word-break:break-word; line-height:1.35; }}
      </style>
      <div class="wrap">
        <div class="drawer" id="d"></div>
        <div class="nav-bar" id="nav">
          <button id="b" title="Back">←</button>
          <button id="f" title="Forward">→</button>
          <button id="r" title="Reload">↻</button>
          <input id="u" type="text" placeholder="Search Google, type URL, or magnet:?..." />
        </div>
        <div class="pill-dock">
          ${{admBtn}}
          <button id="menu" title="Address Bar & Navigation">☰</button>
          <button class="media" id="m">⬇ 0</button>
        </div>
      </div>
    `;
    const u = shadow.getElementById('u');
    const m = shadow.getElementById('m');
    const d = shadow.getElementById('d');
    const nav = shadow.getElementById('nav');
    const menu = shadow.getElementById('menu');
    u.value = location.href;
    if (HOME_URL) {{
      shadow.getElementById('adm').onclick = () => {{ location.href = HOME_URL; }};
    }}
    menu.onclick = () => {{
      nav.classList.toggle('open');
      if (nav.classList.contains('open')) u.focus();
    }};
    shadow.getElementById('b').onclick = () => history.back();
    shadow.getElementById('f').onclick = () => history.forward();
    shadow.getElementById('r').onclick = () => location.reload();
    const pendingDlCallbacks = new Map();
    let dlSeq = 0;
    window.__admOnDlResult = (reqId, ok) => {{
      const cb = pendingDlCallbacks.get(reqId);
      if (cb) {{
        pendingDlCallbacks.delete(reqId);
        cb(!!ok);
      }}
    }};
    function triggerDownload(item, btn, errEl) {{
      if (btn.disabled) return;
      btn.disabled = true;
      btn.textContent = 'Opening...';
      if (errEl) {{ errEl.textContent = ''; errEl.style.display = 'none'; }}
      const finish = (ok, error) => {{
        btn.disabled = false;
        if (ok) {{
          btn.textContent = item.isTorrent ? 'Added ✓' : 'Opened ✓';
        }} else {{
          btn.textContent = 'Retry';
          if (errEl) {{
            errEl.textContent = error || 'Could not open the download dialog';
            errEl.style.display = 'block';
          }}
        }}
      }};
      if (HAS_WV2) {{
        const reqId = 'open_' + (++dlSeq);
        let ck = '';
        try {{ if (document.cookie && document.cookie.length <= 2048) ck = document.cookie; }} catch (_) {{}}
        const orig = (location.origin && location.origin !== 'null') ? location.origin : '';
        let pageTitle = '';
        try {{ pageTitle = String(document.title || '').slice(0, 200); }} catch (_) {{}}
        nativePending.set(reqId, finish);
        const posted = postNative({{
          type: 'open',
          reqId,
          item: {{
            url: item.url,
            filename: item.filename || '',
            isTorrent: !!item.isTorrent,
            title: pageTitle,
            headers: {{
              Referer: location.href,
              Origin: orig,
              'User-Agent': navigator.userAgent || '',
              Cookie: ck
            }}
          }}
        }});
        if (posted) return;
        nativePending.delete(reqId);
      }}
      try {{
        if (window.AdmBridge && typeof window.AdmBridge.triggerDownload === 'function') {{
          let ck = '';
          try {{ if (document.cookie && document.cookie.length <= 2048) ck = document.cookie; }} catch (_) {{}}
          const orig = (location.origin && location.origin !== 'null') ? location.origin : '';
          const reqId = 'dl_' + (++dlSeq);
          pendingDlCallbacks.set(reqId, (ok) => finish(ok, ok ? '' : 'Native download bridge failed'));
          const dispatched = window.AdmBridge.triggerDownload(item.url, item.filename || '', location.href, orig, navigator.userAgent || '', ck, reqId);
          if (!dispatched) {{
            pendingDlCallbacks.delete(reqId);
            finish(false, 'Native download bridge is unavailable');
          }}
          return;
        }}
      }} catch (_) {{}}
      let target = DL_ENDPOINT + encodeURIComponent(item.url) + hdrQuery();
      if (item.filename) target += '&name=' + encodeURIComponent(item.filename);
      origFetchRef(target).then((r) => {{
        if (r.ok || r.status === 204) finish(true, '');
        else finish(false, 'Capture bridge returned HTTP ' + r.status);
      }}).catch((e) => {{
        finish(false, 'Capture bridge unreachable: ' + String((e && e.message) || e));
      }});
    }}
    function renderDrawer() {{
      if (!captured.length) {{
        d.innerHTML = '<div style="color:#a3a3a3;font-size:12px;padding:8px;">Play a video or open a file/subtitle link to capture it here.</div>';
        return;
      }}
      d.innerHTML = '';
      captured.slice(0, 40).forEach((item) => {{
        const wrap = document.createElement('div');
        const row = document.createElement('div');
        row.className = 'row';
        const lbl = document.createElement('span');
        lbl.textContent = item.label;
        const btn = document.createElement('button');
        btn.className = item.isTorrent ? 'dl tor' : 'dl';
        btn.textContent = item.isTorrent ? 'Add' : 'Download';
        const errEl = document.createElement('div');
        errEl.className = 'err';
        errEl.style.display = 'none';
        btn.onclick = () => triggerDownload(item, btn, errEl);
        row.appendChild(lbl);
        row.appendChild(btn);
        wrap.appendChild(row);
        wrap.appendChild(errEl);
        d.appendChild(wrap);
      }});
    }}
    let lastCount = -1;
    onCountChange = () => {{
      if (captured.length !== lastCount) {{
        lastCount = captured.length;
        m.textContent = '⬇ ' + captured.length;
        if (captured.length > 0) m.classList.add('has');
        else m.classList.remove('has');
        try {{
          if (window.AdmBridge && typeof window.AdmBridge.logPillCount === 'function') {{
            window.AdmBridge.logPillCount(captured.length);
          }}
        }} catch (_) {{}}
        if (d.classList.contains('open')) renderDrawer();
      }}
    }};
    m.onclick = () => {{
      scanDom(true);
      syncFromBridge();
      d.classList.toggle('open');
      if (d.classList.contains('open')) {{
        lastCount = captured.length;
        renderDrawer();
      }}
    }};
    u.addEventListener('keydown', (e) => {{
      if (e.key === 'Enter') {{
        const v = u.value.trim();
        if (!v) return;
        nav.classList.remove('open');
        if (/^magnet:\?/i.test(v)) {{
          try {{
            if (window.AdmBridge && typeof window.AdmBridge.triggerDownload === 'function') {{
              const orig = (location.origin && location.origin !== 'null') ? location.origin : '';
              if (window.AdmBridge.triggerDownload(v, '', location.href, orig, navigator.userAgent || '', '', '')) return;
            }}
          }} catch (_) {{}}
          if (HAS_WV2) {{
            const reqId = 'mag_' + (++dlSeq);
            let ck = '';
            try {{ if (document.cookie && document.cookie.length <= 2048) ck = document.cookie; }} catch (_) {{}}
            const orig = (location.origin && location.origin !== 'null') ? location.origin : '';
            if (postNative({{ type: 'open', reqId, item: {{ url: v, filename: '', isTorrent: true, title: '', headers: {{ Referer: location.href, Origin: orig, 'User-Agent': navigator.userAgent || '', Cookie: ck }} }} }})) return;
          }}
          origFetchRef(DL_ENDPOINT + encodeURIComponent(v) + hdrQuery()).catch(() => {{}});
          return;
        }}
        if (/^https?:\/\//i.test(v)) location.href = v;
        else if (/^[^\s]+\.[^\s]{{2,}}$/.test(v)) location.href = 'https://' + v;
        else location.href = 'https://www.google.com/search?q=' + encodeURIComponent(v);
      }}
    }});
    setInterval(() => {{
      scanDom(false);
      syncFromBridge();
      if (shadow.activeElement !== u) u.value = location.href;
      if (onCountChange) onCountChange();
    }}, 1500);
    document.documentElement.appendChild(host);
  }}
  let mutTimer = null;
  function scheduleScan() {{
    if (mutTimer) return;
    mutTimer = setTimeout(() => {{
      mutTimer = null;
      if (window.requestIdleCallback) {{
        requestIdleCallback(() => scanDom(false), {{ timeout: 1200 }});
      }} else {{
        scanDom(false);
      }}
    }}, 3000);
  }}
  const initCapture = () => {{
    mountBar();
    clearPromise.finally(() => {{
      scanDom(true);
      syncFromBridge();
    }});
  }};
  if (document.readyState === 'loading') {{
    window.addEventListener('DOMContentLoaded', initCapture);
  }} else {{
    initCapture();
  }}
  // Lightweight observation: only react when media/iframe elements are added.
  try {{
    new MutationObserver((records) => {{
      for (let i = 0; i < records.length; i++) {{
        const added = records[i].addedNodes;
        for (let j = 0; j < added.length; j++) {{
          const n = added[j];
          if (n.nodeType === 1 && /^(VIDEO|AUDIO|SOURCE)$/.test(n.tagName)) {{
            scheduleScan();
            return;
          }}
        }}
      }}
    }}).observe(document.documentElement || document, {{ childList: true, subtree: true }});
  }} catch (_) {{}}
}})();"#,
    )
}

fn sanitize_capture_title(raw: &str) -> Option<String> {
    let mut t = raw.trim().to_string();
    if t.is_empty() || t.eq_ignore_ascii_case("null") || t.eq_ignore_ascii_case("undefined") {
        return None;
    }
    for suffix in [
        " - YouTube",
        " | YouTube",
        " - Dailymotion",
        " - Vimeo",
        " - Facebook",
        " - Instagram",
        " - TikTok",
        " - Twitch",
    ] {
        if t.to_lowercase().ends_with(&suffix.to_lowercase()) {
            let cut = t.len().saturating_sub(suffix.len());
            if t.is_char_boundary(cut) {
                t = t[..cut].trim().to_string();
            }
        }
    }
    let cleaned: String = t
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    if cleaned.is_empty() {
        return None;
    }
    let max = 120usize;
    if cleaned.chars().count() > max {
        let short: String = cleaned.chars().take(max).collect();
        Some(short.trim().to_string())
    } else {
        Some(cleaned)
    }
}

fn desktop_capture_filename(url: &str, js_name: &str, title: &str, ct: Option<&str>) -> String {
    let low = url.to_ascii_lowercase();
    if low.starts_with("magnet:?") {
        return infer_capture_filename(url, None, None);
    }
    let inferred = infer_capture_filename(url, None, ct);
    if let Some(name) = sanitize_capture_title(js_name) {
        let has_ext = std::path::Path::new(&name).extension().is_some();
        if has_ext {
            return normalize_stream_filename(&name);
        }
        let ext = std::path::Path::new(&inferred)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp4");
        return format!("{name}.{ext}");
    }
    let stem = inferred.to_ascii_lowercase();
    let generic = matches!(
        stem.as_str(),
        "index.mp4"
            | "master.mp4"
            | "playlist.mp4"
            | "chunklist.mp4"
            | "manifest.mp4"
            | "video.mp4"
            | "stream.mp4"
            | "media.mp4"
            | "prog_index.mp4"
            | "output.mp4"
            | "file.mp4"
            | "index.mpd"
            | "manifest.mpd"
            | "captured_file"
            | "file.bin"
    ) || stem.starts_with("videoplayback");
    if generic {
        if let Some(t) = sanitize_capture_title(title) {
            let ext = std::path::Path::new(&inferred)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4");
            return format!("{t}.{ext}");
        }
    }
    inferred
}

#[cfg(target_os = "windows")]
fn post_to_browser_webview(app: &AppHandle, text: String) {
    use webview2_com::CoTaskMemPWSTR;
    if let Some(wv) = app.get_webview("adm-browser") {
        let _ = wv.with_webview(move |platform| {
            let controller = platform.controller();
            match unsafe { controller.CoreWebView2() } {
                Ok(core) => {
                    let holder = CoTaskMemPWSTR::from(text.as_str());
                    let r = holder.as_ref();
                    if let Err(e) = unsafe { core.PostWebMessageAsString(*r.as_pcwstr()) } {
                        eprintln!("[capture] post message to browser failed: {e}");
                    }
                }
                Err(e) => eprintln!("[capture] browser CoreWebView2 unavailable: {e}"),
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
fn post_to_browser_webview(_app: &AppHandle, _text: String) {}

fn post_bridge_result(app: &AppHandle, req_id: &str, ok: bool, error: &str) {
    let payload = serde_json::json!({
        "type": "result",
        "reqId": req_id,
        "ok": ok,
        "error": error,
    });
    post_to_browser_webview(app, format!("__adm__{payload}"));
}

fn handle_desktop_bridge_message(app: &AppHandle, msg: serde_json::Value) {
    let ty = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match ty {
        "capture" => {
            let url = msg
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if url.is_empty() {
                return;
            }
            let low = url.to_ascii_lowercase();
            let is_torrent = low.starts_with("magnet:?")
                || low
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .ends_with(".torrent");
            if !is_torrent && validate_download_url(&url).is_err() {
                return;
            }
            let text = |key: &str| -> String {
                msg.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            let ct = {
                let s = text("ct");
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            };
            let mut headers = HashMap::new();
            let referer = text("referer");
            if !referer.is_empty() {
                headers.insert("Referer".to_string(), referer);
            }
            let origin = text("origin");
            if !origin.is_empty() {
                headers.insert("Origin".to_string(), origin);
            }
            let ua = text("ua");
            if !ua.is_empty() {
                headers.insert("User-Agent".to_string(), ua);
            }
            let cookie = text("cookie");
            if !cookie.is_empty() && cookie.len() <= 4096 {
                headers.insert("Cookie".to_string(), cookie);
            }
            let mut kind = media_engine::classify_url(&url, ct.as_deref());
            if is_torrent {
                kind = MediaKind::Torrent;
            }
            let filename =
                desktop_capture_filename(&url, &text("filename"), &text("title"), ct.as_deref());
            let host = url::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            let item = CapturedMediaItem {
                url,
                kind,
                filename,
                content_type: ct,
                size_bytes: None,
                quality: None,
                host,
                headers,
            };
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                push_captured_item(&state.captured_items, &app, item).await;
            });
        }
        "clear" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                state.captured_items.lock().await.clear();
            });
        }
        "shield" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                let total_blocked = {
                    let mut guard = state.adblock_config.write().await;
                    guard.blocked_count = guard.blocked_count.saturating_add(1);
                    save_adblock_config(&state.data_dir, &guard);
                    guard.blocked_count
                };
                let _ = app.emit("browser-shield-blocked", total_blocked);
            });
        }
        "list" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let items = {
                    let state = app.state::<AppState>();
                    let guard = state.captured_items.lock().await;
                    guard.clone()
                };
                let payload = serde_json::json!({ "type": "list", "items": items });
                post_to_browser_webview(&app, format!("__adm__{payload}"));
            });
        }
        "open" => {
            let req_id = msg
                .get("reqId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let item_val = msg.get("item").cloned().unwrap_or(serde_json::Value::Null);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let url = item_val
                    .get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if url.is_empty() {
                    if !req_id.is_empty() {
                        post_bridge_result(&app, &req_id, false, "Captured item has no URL");
                    }
                    return;
                }
                let mut headers: HashMap<String, String> = HashMap::new();
                if let Some(obj) = item_val.get("headers").and_then(|v| v.as_object()) {
                    for (k, v) in obj {
                        if let Some(s) = v.as_str() {
                            let s = s.trim();
                            if !s.is_empty() {
                                headers.insert(k.clone(), s.to_string());
                            }
                        }
                    }
                }
                let is_torrent = item_val
                    .get("isTorrent")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || url.to_ascii_lowercase().starts_with("magnet:")
                    || url
                        .split(['?', '#'])
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .ends_with(".torrent");
                let existing = {
                    let state = app.state::<AppState>();
                    let guard = state.captured_items.lock().await;
                    guard.iter().find(|x| x.url == url).cloned()
                };
                let mut item = match existing {
                    Some(mut it) => {
                        for (k, v) in headers {
                            it.headers.entry(k).or_insert(v);
                        }
                        it
                    }
                    None => {
                        if !is_torrent && validate_download_url(&url).is_err() {
                            if !req_id.is_empty() {
                                post_bridge_result(
                                    &app,
                                    &req_id,
                                    false,
                                    "Unsupported or blocked URL",
                                );
                            }
                            return;
                        }
                        let kind = if is_torrent {
                            MediaKind::Torrent
                        } else {
                            media_engine::classify_url(&url, None)
                        };
                        let filename = desktop_capture_filename(
                            &url,
                            item_val
                                .get("filename")
                                .and_then(|v| v.as_str())
                                .unwrap_or(""),
                            item_val
                                .get("title")
                                .and_then(|v| v.as_str())
                                .unwrap_or(""),
                            None,
                        );
                        let host = url::Url::parse(&url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_string))
                            .unwrap_or_default();
                        CapturedMediaItem {
                            url: url.clone(),
                            kind,
                            filename,
                            content_type: None,
                            size_bytes: None,
                            quality: None,
                            host,
                            headers,
                        }
                    }
                };
                if is_torrent {
                    item.kind = MediaKind::Torrent;
                }
                if let Some(win) = app.get_window("main") {
                    let _ = win.is_minimized();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                match app.emit("browser-download-requested", item) {
                    Ok(()) => {
                        if !req_id.is_empty() {
                            post_bridge_result(&app, &req_id, true, "");
                        }
                    }
                    Err(e) => {
                        if !req_id.is_empty() {
                            post_bridge_result(
                                &app,
                                &req_id,
                                false,
                                &format!("Could not open Add Download dialog: {e}"),
                            );
                        }
                    }
                }
            });
        }
        _ => {}
    }
}

#[cfg(target_os = "windows")]
fn attach_desktop_capture_bridge(webview: &tauri::Webview, app: AppHandle) {
    use webview2_com::take_pwstr;
    use webview2_com::WebMessageReceivedEventHandler;
    use windows::core::PWSTR;
    let res = webview.with_webview(move |platform| {
        let controller = platform.controller();
        let core = match unsafe { controller.CoreWebView2() } {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[capture] WebView2 CoreWebView2 unavailable: {e}");
                return;
            }
        };
        let app_for_handler = app.clone();
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut raw = PWSTR::null();
            if unsafe { args.TryGetWebMessageAsString(&mut raw) }.is_err() {
                return Ok(());
            }
            let text = take_pwstr(raw);
            if let Some(payload) = text.strip_prefix("__adm__") {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(payload) {
                    handle_desktop_bridge_message(&app_for_handler, val);
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = unsafe { core.add_WebMessageReceived(&handler, &mut token) } {
            eprintln!("[capture] failed to register WebView2 message bridge: {e}");
        } else {
            eprintln!("[capture] WebView2 native message bridge attached (token={token})");
        }
    });
    if let Err(e) = res {
        eprintln!("[capture] with_webview failed: {e:?}");
    }
}

#[derive(serde::Deserialize)]
struct BrowserBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[tauri::command]
async fn open_live_browser(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    shields_enabled: Option<bool>,
    private_mode: Option<bool>,
    bounds: Option<BrowserBounds>,
) -> Result<(), String> {
    let trimmed_lower = url.trim().to_ascii_lowercase();
    if trimmed_lower.starts_with("magnet:?")
        || trimmed_lower.split(['?', '#']).next().unwrap_or("").ends_with(".torrent")
    {
        // Never auto-download: hand the magnet / .torrent URL to the UI so the
        // user can review name, location and press Add or Start in the modal.
        let _ = app.emit("browser-magnet-captured", url.trim().to_string());
        return Ok(());
    }
    let target = resolve_search_or_url(&url, "https://www.google.com/search?q=");
    let parsed = validate_download_url(&target).map_err(|e| e.to_string())?;
    let shields = shields_enabled.unwrap_or(true);
    let incognito = private_mode.unwrap_or(false);

    #[cfg(mobile)]
    {
        let _ = bounds;
        state
            .mobile_shields
            .store(shields, std::sync::atomic::Ordering::Relaxed);
        state
            .mobile_incognito
            .store(incognito, std::sync::atomic::Ordering::Relaxed);
        {
            let mut guard = state.adblock_config.write().await;
            if guard.shields_enabled != shields {
                guard.shields_enabled = shields;
                save_adblock_config(&state.data_dir, &guard);
            }
        }
        sync_android_bridge_from_state(&state).await;
        let Some(win) = app.get_webview_window("main") else {
            return Err("Main mobile webview is unavailable".into());
        };
        if let Ok(current) = win.url() {
            if is_local_app_url(&current) {
                if let Ok(mut home) = state.adm_home_url.lock() {
                    *home = Some(current.to_string());
                }
            }
        }
        win.navigate(parsed).map_err(|e| e.to_string())?;
        return Ok(());
    }

    #[cfg(not(mobile))]
    {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        use std::sync::atomic::{AtomicU64, Ordering};
        static LAST_MODE_HASH: AtomicU64 = AtomicU64::new(0);

        let b = bounds.unwrap_or(BrowserBounds {
            x: 16.0,
            y: 160.0,
            width: 1080.0,
            height: 540.0,
        });
        let w = b.width.max(120.0);
        let h = b.height.max(120.0);

        let mut cfg = state.adblock_config.read().await.clone();
        cfg.shields_enabled = shields;
        let mut hasher = DefaultHasher::new();
        shields.hash(&mut hasher);
        incognito.hash(&mut hasher);
        cfg.custom_domains.hash(&mut hasher);
        cfg.allowlisted_sites.hash(&mut hasher);
        let mode_hash = hasher.finish();

        if let Some(wv) = app.get_webview("adm-browser") {
            if LAST_MODE_HASH.load(Ordering::Relaxed) == mode_hash {
                let _ = wv.set_position(tauri::LogicalPosition::new(b.x, b.y));
                let _ = wv.set_size(tauri::LogicalSize::new(w, h));
                let _ = wv.show();
                let _ = wv.navigate(parsed);
                return Ok(());
            }
            let _ = wv.close();
            for _ in 0..15 {
                if app.get_webview("adm-browser").is_none() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        }
        LAST_MODE_HASH.store(mode_hash, Ordering::Relaxed);

        let Some(main_win) = app.get_window("main") else {
            return Err("Main window is unavailable".into());
        };

        let port = state.capture_port;
        let token = state.capture_token.clone();
        let init_js = build_browser_init_js(port, &token, &cfg, None);

        let app_nav = app.clone();
        let builder =
            tauri::webview::WebviewBuilder::new("adm-browser", tauri::WebviewUrl::External(parsed))
                .incognito(incognito)
                .initialization_script_for_all_frames(&init_js)
                .on_navigation(move |nav_url| {
                    let s = nav_url.as_str();
                    let low = s.to_ascii_lowercase();
                    if low.starts_with("magnet:?")
                        || low.split(['?', '#']).next().unwrap_or("").ends_with(".torrent")
                    {
                        // Block the navigation and let the ADM UI open the pre-filled
                        // AddDownloadModal. Never auto-add a torrent from a click.
                        let _ = app_nav.emit("browser-magnet-captured", s.to_string());
                        return false;
                    }
                    if s.starts_with("http://") || s.starts_with("https://") {
                        let _ = app_nav.emit("browser-navigated", s.to_string());
                    }
                    true
                });

        main_win
            .add_child(
                builder,
                tauri::LogicalPosition::new(b.x, b.y),
                tauri::LogicalSize::new(w, h),
            )
            .map_err(|e| e.to_string())?;

        #[cfg(target_os = "windows")]
        if let Some(wv) = app.get_webview("adm-browser") {
            attach_desktop_capture_bridge(&wv, app.clone());
        }

        Ok(())
    }
}

#[tauri::command]
async fn set_browser_bounds(
    app: AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
) -> Result<(), String> {
    #[cfg(mobile)]
    {
        let _ = (app, x, y, width, height, visible);
        Ok(())
    }
    #[cfg(not(mobile))]
    {
        let Some(wv) = app.get_webview("adm-browser") else {
            return Ok(());
        };
        if visible && width > 20.0 && height > 20.0 {
            let _ = wv.set_position(tauri::LogicalPosition::new(x, y));
            let _ = wv.set_size(tauri::LogicalSize::new(width, height));
            let _ = wv.show();
        } else {
            let _ = wv.hide();
        }
        Ok(())
    }
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Result<String, String> {
    #[cfg(target_os = "android")]
    return pick_folder_android(&app);
    #[cfg(target_os = "windows")]
    {
        let _ = &app;
        return pick_folder_windows();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = &app;
        return pick_folder_macos();
    }
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        let _ = &app;
        return pick_folder_linux();
    }
    #[cfg(not(any(target_os = "android", target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = &app;
        return Err("Folder picker not supported on this platform".to_string());
    }
}

#[cfg(target_os = "android")]
fn pick_folder_android(app: &AppHandle) -> Result<String, String> {
    // Ask the native Android bridge to launch the SAF folder picker. The result
    // arrives asynchronously through window.__admOnFolderPicked(uri).
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main webview is unavailable".to_string())?;
    win.eval(
        "(function(){try{if(window.AdmBridge&&typeof window.AdmBridge.pickFolder==='function'){window.AdmBridge.pickFolder();}}catch(_){}})()",
    )
    .map_err(|e| e.to_string())?;
    Ok("pending".to_string())
}

#[cfg(target_os = "windows")]
fn pick_folder_windows() -> Result<String, String> {
    use std::process::Command;
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Add-Type -AssemblyName System.Windows.Forms; $dialog = New-Object System.Windows.Forms.FolderBrowserDialog; $dialog.Description = 'Select Download Folder'; $dialog.ShowNewFolderButton = $true; if ($dialog.ShowDialog() -eq 'OK') { $dialog.SelectedPath }"
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err("No folder selected".to_string());
    }
    Ok(path)
}

#[cfg(target_os = "macos")]
fn pick_folder_macos() -> Result<String, String> {
    use std::process::Command;
    // Use osascript with proper escaping
    let script = "tell application \"System Events\" to set folderPath to choose folder with prompt \"Select Download Folder\"\nPOSIX path of folderPath";
    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| e.to_string())?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err("No folder selected".to_string());
    }
    Ok(path)
}

#[cfg(all(target_os = "linux", not(target_os = "android")))]
fn pick_folder_linux() -> Result<String, String> {
    use std::process::Command;
    // Try zenity first, then kdialog
    let output = Command::new("zenity")
        .args(["--file-selection", "--directory", "--title=Select Download Folder"])
        .output();
    let path = if let Ok(out) = output {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        let out = Command::new("kdialog")
            .args(["--getexistingdirectory", "--title", "Select Download Folder"])
            .output()
            .map_err(|e| e.to_string())?;
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    if path.is_empty() {
        return Err("No folder selected".to_string());
    }
    Ok(path)
}

#[tauri::command]
async fn resolve_folder_uri(uri: String) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        return Ok("android_saf".to_string());
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(uri)
    }
}

#[tauri::command]
async fn start_qr_scan(app: AppHandle) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        // Ask the native Android bridge to launch the QR scanner.
        // The result arrives asynchronously through window.__admOnQrScanned(data).
        let win = app
            .get_webview_window("main")
            .ok_or_else(|| "Main webview is unavailable".to_string())?;
        win.eval(
            "(function(){try{if(window.AdmBridge&&typeof window.AdmBridge.startQrScan==='function'){window.AdmBridge.startQrScan();}}catch(_){}})()",
        )
        .map_err(|e| e.to_string())?;
        Ok("pending".to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("QR scanner is only available on Android".to_string())
    }
}

#[tauri::command]
async fn browser_control(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<(), String> {
    #[cfg(mobile)]
    {
        let Some(win) = app.get_webview_window("main") else {
            return Err("Main mobile webview is unavailable".into());
        };
        return match action.as_str() {
            "back" => win.eval("history.back()").map_err(|e| e.to_string()),
            "forward" => win.eval("history.forward()").map_err(|e| e.to_string()),
            "reload" => win.eval("location.reload()").map_err(|e| e.to_string()),
            "zoom_in" => win
                .eval("document.body.style.zoom = (parseFloat(document.body.style.zoom || '1') + 0.1).toFixed(2)")
                .map_err(|e| e.to_string()),
            "zoom_out" => win
                .eval("document.body.style.zoom = Math.max(0.5, parseFloat(document.body.style.zoom || '1') - 0.1).toFixed(2)")
                .map_err(|e| e.to_string()),
            "zoom_reset" => win.eval("document.body.style.zoom = '1'").map_err(|e| e.to_string()),
            "close" => {
                let home = state
                    .adm_home_url
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .unwrap_or_else(|| "http://tauri.localhost/".to_string());
                if let Ok(u) = url::Url::parse(&home) {
                    win.navigate(u).map_err(|e| e.to_string())
                } else {
                    Ok(())
                }
            }
            "desktop_on" => win
                .eval("window.AdmBridge && window.AdmBridge.setDesktopMode(true)")
                .map_err(|e| e.to_string()),
            "desktop_off" => win
                .eval("window.AdmBridge && window.AdmBridge.setDesktopMode(false)")
                .map_err(|e| e.to_string()),
            _ => Ok(()),
        };
    }
    #[cfg(not(mobile))]
    {
        let _ = state;
        let Some(wv) = app.get_webview("adm-browser") else {
            return Ok(());
        };
        match action.as_str() {
            "back" => wv.eval("history.back()").map_err(|e| e.to_string()),
            "forward" => wv.eval("history.forward()").map_err(|e| e.to_string()),
            "reload" => wv.eval("location.reload()").map_err(|e| e.to_string()),
            "zoom_in" => wv
                .eval("document.body.style.zoom = (parseFloat(document.body.style.zoom || '1') + 0.1).toFixed(2)")
                .map_err(|e| e.to_string()),
            "zoom_out" => wv
                .eval("document.body.style.zoom = Math.max(0.5, parseFloat(document.body.style.zoom || '1') - 0.1).toFixed(2)")
                .map_err(|e| e.to_string()),
            "zoom_reset" => wv.eval("document.body.style.zoom = '1'").map_err(|e| e.to_string()),
            "close" => {
                let _ = wv.eval("document.querySelectorAll('video,audio').forEach(function(m){try{m.pause()}catch(_){}})");
                wv.hide().map_err(|e| e.to_string())
            }
            "desktop_on" | "desktop_off" => Ok(()),
            _ => Ok(()),
        }
    }
}

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<(), String> {
    let dest_path = Path::new(&settings.default_destination);
    if !dest_path.exists() {
        tokio::fs::create_dir_all(dest_path).await.map_err(|e| {
            format!(
                "Cannot create destination folder '{}': {}. Make sure the path is valid and you have write permission.",
                settings.default_destination, e
            )
        })?;
    } else if !dest_path.is_dir() {
        return Err(format!(
            "Destination path '{}' is not a folder",
            settings.default_destination
        ));
    }
    state
        .engine
        .set_proxy(settings.proxy_url.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    state
        .engine
        .storage
        .save_settings(&settings)
        .await
        .map_err(|e| e.to_string())?;
    state
        .engine
        .set_global_speed_limit(settings.global_speed_limit_bps);
    state
        .engine
        .set_max_concurrent(settings.max_concurrent_downloads)
        .await;
    state
        .torrents
        .set_output_dir(PathBuf::from(&settings.default_destination))
        .await;
    pump_download_queue(
        app,
        Arc::clone(&state.engine),
        state.data_dir.clone(),
        state.default_dest.clone(),
        Arc::clone(&state.download_meta),
        Arc::clone(&state.media_pause_flags),
    )
    .await;
    Ok(())
}

#[cfg(target_os = "android")]
fn init_android_tls_verifier() {
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm().cast::<jni::sys::JavaVM>();
    let ctx_ptr = ctx.context() as jni::sys::jobject;
    if vm_ptr.is_null() || ctx_ptr.is_null() {
        eprintln!("[adm] ndk_context missing vm/context; rustls-platform-verifier not initialized");
        return;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
    if let Err(e) = vm.attach_current_thread_for_scope(|env| -> Result<(), jni::errors::Error> {
        let context = unsafe { jni::objects::JObject::from_raw(env, ctx_ptr) };
        rustls_platform_verifier::android::init_with_env(env, context)
    }) {
        eprintln!("[adm] rustls_platform_verifier::android::init_with_env failed: {e}");
    } else {
        eprintln!("[adm] rustls-platform-verifier initialized for Android");
    }
}

/// Starts (or restarts) the Android foreground service so ColorOS/other OEMs do
/// not freeze the process while a magnet is still INITIALIZING (librqbit is
/// resolving metadata and has not produced a torrent handle yet).
#[cfg(target_os = "android")]
fn start_android_foreground_service() {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm().cast::<jni::sys::JavaVM>();
    let ctx_ptr = ctx.context() as jni::sys::jobject;
    if vm_ptr.is_null() || ctx_ptr.is_null() {
        return;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
    let res = vm.attach_current_thread_for_scope(|env| -> Result<(), jni::errors::Error> {
        let context = unsafe { jni::objects::JObject::from_raw(env, ctx_ptr) };
        // Resolve the service class through the app's own ClassLoader: FindClass on an
        // attached native thread only sees the boot classpath.
        let loader = env
            .call_method(
                &context,
                jni_str!("getClassLoader"),
                jni_sig!("()Ljava/lang/ClassLoader;"),
                &[],
            )?
            .l()?;
        let class_name = env.new_string("com.adm.desktop.DownloadForegroundService")?;
        let svc_class = env
            .call_method(
                &loader,
                jni_str!("loadClass"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                &[JValue::from(&class_name)],
            )?
            .l()?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/Class;)V"),
            &[JValue::from(&context), JValue::from(&svc_class)],
        )?;
        let started = env.call_method(
            &context,
            jni_str!("startForegroundService"),
            jni_sig!("(Landroid/content/Intent;)Landroid/content/ComponentName;"),
            &[JValue::from(&intent)],
        );
        if started.is_err() {
            // API < 26 has no startForegroundService; clear any pending exception
            // before falling back to startService.
            if env.exception_check() {
                env.exception_clear();
            }
            env.call_method(
                &context,
                jni_str!("startService"),
                jni_sig!("(Landroid/content/Intent;)Landroid/content/ComponentName;"),
                &[JValue::from(&intent)],
            )?;
        }
        Ok(())
    });
    if let Err(e) = res {
        eprintln!("[adm] start_android_foreground_service failed: {e}");
    }
}

#[cfg(not(target_os = "android"))]
fn start_android_foreground_service() {}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(target_os = "android")]
            init_android_tls_verifier();

            {
                let live = live_progress_map().clone();
                let _ = app.listen("download-progress", move |event| {
                    if let Ok(job) = serde_json::from_str::<DownloadProgress>(event.payload()) {
                        if let Ok(mut map) = live.lock() {
                            map.insert(job.id.clone(), job);
                        }
                    }
                });
            }

            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("adm-data"));
            let writable_fallback = data_dir.join("downloads");
            let mut download_dir = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| writable_fallback.clone());
            let probe = |dir: &Path| -> bool {
                if std::fs::create_dir_all(dir).is_err() {
                    return false;
                }
                let p = dir.join(".adm_write_probe");
                if std::fs::write(&p, b"ok").is_ok() {
                    let _ = std::fs::remove_file(&p);
                    true
                } else {
                    false
                }
            };
            if !probe(&download_dir) {
                let _ = std::fs::create_dir_all(&writable_fallback);
                download_dir = writable_fallback;
            }
            let db_path = data_dir.join("adm.db");

            let default_dest = download_dir.to_string_lossy().to_string();
            let repo = tauri::async_runtime::block_on(StorageRepository::connect(&db_path))?;
            let _ = tauri::async_runtime::block_on(repo.reset_interrupted_downloads());
            let mut settings = tauri::async_runtime::block_on(repo.get_settings(&default_dest))?;
            if !probe(Path::new(&settings.default_destination)) {
                settings.default_destination = default_dest.clone();
                let _ = tauri::async_runtime::block_on(repo.save_settings(&settings));
            }

            let engine = Arc::new(DownloadEngine::new(repo)?);
            engine.set_global_speed_limit(settings.global_speed_limit_bps);
            tauri::async_runtime::block_on(async {
                engine
                    .set_max_concurrent(settings.max_concurrent_downloads)
                    .await;
                let _ = engine.set_proxy(settings.proxy_url.as_deref()).await;
            });
            let dht_dir = app.path().app_data_dir().ok().map(|d| d.join("dht"));
            let torrents = Arc::new(TorrentEngine::with_dht_dir(
                PathBuf::from(&settings.default_destination),
                dht_dir,
            ));
            let engine_restore = Arc::clone(&engine);
            let torrents_restore = Arc::clone(&torrents);
            tauri::async_runtime::spawn(async move {
                if let Ok(saved) = engine_restore.storage.list_saved_torrents().await {
                    let restore_sem = Arc::new(tokio::sync::Semaphore::new(2));
                    for t in saved {
                        if t.status.eq_ignore_ascii_case("paused") {
                            continue;
                        }
                        let tr = Arc::clone(&torrents_restore);
                        let sem = Arc::clone(&restore_sem);
                        tokio::spawn(async move {
                            let Ok(_permit) = sem.acquire_owned().await else {
                                return;
                            };
                            let _ = tr.add_torrent_to_dir(&t.source, Some(&t.destination)).await;
                        });
                    }
                }
            });

            let adblock_cfg = load_adblock_config(&data_dir);
            let captured_items: Arc<tokio::sync::Mutex<Vec<CapturedMediaItem>>> =
                Arc::new(tokio::sync::Mutex::new(Vec::new()));
            let capture_token = uuid::Uuid::new_v4().to_string();
            let capture_port = tauri::async_runtime::block_on(start_capture_bridge(
                app.handle().clone(),
                capture_token.clone(),
                Arc::clone(&captured_items),
            ));

            let download_meta = Arc::new(tokio::sync::RwLock::new(load_download_meta(&data_dir)));
            let media_pause_flags: Arc<
                tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>,
            > = Arc::new(tokio::sync::Mutex::new(HashMap::new()));

            let app_handle_resume = app.handle().clone();
            let engine_resume = Arc::clone(&engine);
            let data_dir_resume = data_dir.clone();
            let default_dest_resume = default_dest.clone();
            let meta_resume = Arc::clone(&download_meta);
            let flags_resume = Arc::clone(&media_pause_flags);
            tauri::async_runtime::spawn(async move {
                pump_download_queue(
                    app_handle_resume,
                    engine_resume,
                    data_dir_resume,
                    default_dest_resume,
                    meta_resume,
                    flags_resume,
                )
                .await;
            });

            let initial_usage = Arc::new(tokio::sync::RwLock::new(load_data_usage(&data_dir)));
            {
                let torrents_u = Arc::clone(&torrents);
                let data_dir_u = data_dir.clone();
                let usage_u = Arc::clone(&initial_usage);
                tauri::async_runtime::spawn(async move {
                    let mut last_bytes = HashMap::<String, u64>::new();
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
                        let mut delta: u64 = 0;
                        let live_dls = live_downloads_snapshot();
                        let present_dl: std::collections::HashSet<String> =
                            live_dls.iter().map(|d| d.id.clone()).collect();
                        for d in &live_dls {
                            if let Some(prev) =
                                last_bytes.insert(d.id.clone(), d.downloaded_bytes)
                            {
                                if d.downloaded_bytes > prev {
                                    delta = delta.saturating_add(d.downloaded_bytes - prev);
                                }
                            }
                        }
                        let mut present_tor: std::collections::HashSet<String> =
                            std::collections::HashSet::new();
                        if let Ok(ts) = torrents_u.list_torrents().await {
                            for t in ts {
                                let k = format!("tor:{}", t.info_hash);
                                present_tor.insert(k.clone());
                                if let Some(prev) = last_bytes.insert(k, t.downloaded_bytes) {
                                    if t.downloaded_bytes > prev {
                                        delta = delta.saturating_add(t.downloaded_bytes - prev);
                                    }
                                }
                            }
                        }
                        last_bytes.retain(|k, _| {
                            if k.starts_with("tor:") {
                                present_tor.contains(k)
                            } else {
                                present_dl.contains(k)
                            }
                        });
                        if delta > 0 {
                            let on_wifi = is_on_wifi(&data_dir_u);
                            let mut guard = usage_u.write().await;
                            let (dk, mk) = current_day_month_keys();
                            if guard.day_key != dk {
                                guard.wifi_bytes_today = 0;
                                guard.cellular_bytes_today = 0;
                                guard.day_key = dk;
                            }
                            if guard.month_key != mk {
                                guard.wifi_bytes_month = 0;
                                guard.cellular_bytes_month = 0;
                                guard.month_key = mk;
                            }
                            if on_wifi {
                                guard.wifi_bytes_today =
                                    guard.wifi_bytes_today.saturating_add(delta);
                                guard.wifi_bytes_month =
                                    guard.wifi_bytes_month.saturating_add(delta);
                            } else {
                                guard.cellular_bytes_today =
                                    guard.cellular_bytes_today.saturating_add(delta);
                                guard.cellular_bytes_month =
                                    guard.cellular_bytes_month.saturating_add(delta);
                            }
                            save_data_usage(&data_dir_u, &guard);
                        }
                    }
                });
            }

            if cfg!(target_os = "android") {
                sync_android_bridge_file_with(
                    &data_dir,
                    capture_port,
                    &capture_token,
                    false,
                    &adblock_cfg,
                );
                let engine_notify = Arc::clone(&engine);
                let torrents_notify = Arc::clone(&torrents);
                let default_dest_notify = default_dest.clone();
                let data_dir_notify = data_dir.clone();
                let meta_notify = Arc::clone(&download_meta);
                let flags_notify = Arc::clone(&media_pause_flags);
                let app_notify = app.handle().clone();
                let notify_path = data_dir.join("adm_notify_status.json");
                let notify_tmp = data_dir.join("adm_notify_status.json.tmp");
                let mediastore_queue_path = data_dir.join("adm_mediastore_queue.txt");
                let mediastore_exported_path = data_dir.join("adm_mediastore_exported.txt");
                let mediastore_exported_proc = data_dir.join("adm_mediastore_exported.processing");
                let pending_intents_path = data_dir.join("adm_pending_intents.txt");
                let pending_intents_proc = data_dir.join("adm_pending_intents.processing");
                let mediastore_ack_path = data_dir.join("adm_mediastore_ack.txt");
                tauri::async_runtime::spawn(async move {
                    let mut known_completed = std::collections::HashSet::<String>::new();
                    let mut seeded_completed = false;
                    let mut known_completed_torrents = std::collections::HashSet::<String>::new();
                    // Preserve completion across restarts: saved torrents that were already
                    // marked completed/seeding must not raise a duplicate alert when their
                    // restored session finishes verification and transitions to seeding.
                    if let Ok(saved) = engine_notify.storage.list_saved_torrents().await {
                        for t in saved {
                            let s = t.status.to_ascii_lowercase();
                            if s == "completed" || s == "seeding" {
                                known_completed_torrents.insert(t.info_hash);
                            }
                        }
                    }
                    let mut completed_events: Vec<serde_json::Value> = Vec::new();
                    let mut was_wifi = true;
                    let mut was_online = true;
                    let mut offline_paused = std::collections::HashSet::<String>::new();
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;

                        let now_wifi = is_on_wifi(&data_dir_notify);
                        let now_online = read_network_online(&data_dir_notify);

                        if was_wifi && !now_wifi {
                            let global_wifi = engine_notify
                                .storage
                                .get_settings(&default_dest_notify)
                                .await
                                .map(|s| s.wifi_only)
                                .unwrap_or(false);
                            if let Ok(dls) = engine_notify.storage.list_downloads().await {
                                let meta_snap = meta_notify.read().await.clone();
                                for mut d in dls {
                                    if matches!(
                                        d.status,
                                        DownloadStatus::Downloading | DownloadStatus::Connecting
                                    ) {
                                        let item_wifi = meta_snap
                                            .get(&d.id)
                                            .map(|m| m.wifi_only)
                                            .unwrap_or(false);
                                        if global_wifi || item_wifi {
                                            if let Some(flag) =
                                                flags_notify.lock().await.get(&d.id).cloned()
                                            {
                                                flag.store(
                                                    true,
                                                    std::sync::atomic::Ordering::SeqCst,
                                                );
                                            }
                                            let _ = engine_notify.pause_download(&d.id).await;
                                            d.status = DownloadStatus::Queued;
                                            d.speed_bytes_per_second = 0;
                                            d.eta_seconds = None;
                                            d.error = Some("Waiting for Wi-Fi".to_string());
                                            let _ = engine_notify.storage.upsert_download(&d).await;
                                            let meta = meta_snap.get(&d.id);
                                            let _ = app_notify.emit(
                                                "download-progress",
                                                enrich_download(d, meta),
                                            );
                                        }
                                    }
                                }
                            }
                        }

                        if was_online && !now_online {
                            if let Ok(dls) = engine_notify.storage.list_downloads().await {
                                let meta_snap = meta_notify.read().await.clone();
                                for mut d in dls {
                                    if matches!(
                                        d.status,
                                        DownloadStatus::Downloading | DownloadStatus::Connecting
                                    ) {
                                        offline_paused.insert(d.id.clone());
                                        if let Some(flag) =
                                            flags_notify.lock().await.get(&d.id).cloned()
                                        {
                                            flag.store(true, std::sync::atomic::Ordering::SeqCst);
                                        }
                                        let _ = engine_notify.pause_download(&d.id).await;
                                        d.status = DownloadStatus::Paused;
                                        d.speed_bytes_per_second = 0;
                                        d.eta_seconds = None;
                                        d.error = Some("Reconnecting (offline)...".to_string());
                                        let _ = engine_notify.storage.upsert_download(&d).await;
                                        let meta = meta_snap.get(&d.id);
                                        let _ = app_notify
                                            .emit("download-progress", enrich_download(d, meta));
                                    }
                                }
                            }
                        }

                        if now_online && !was_online && !offline_paused.is_empty() {
                            if let Ok(dls) = engine_notify.storage.list_downloads().await {
                                for mut d in dls {
                                    if offline_paused.remove(&d.id)
                                        && d.status == DownloadStatus::Paused
                                    {
                                        d.status = DownloadStatus::Queued;
                                        d.error = None;
                                        let _ = engine_notify.storage.upsert_download(&d).await;
                                    }
                                }
                            }
                        }

                        if (now_wifi && !was_wifi) || (now_online && !was_online) {
                            pump_download_queue(
                                app_notify.clone(),
                                Arc::clone(&engine_notify),
                                data_dir_notify.clone(),
                                default_dest_notify.clone(),
                                Arc::clone(&meta_notify),
                                Arc::clone(&flags_notify),
                            )
                            .await;
                        }
                        was_wifi = now_wifi;
                        was_online = now_online;

                        // Drain MediaStore exported public paths back into SQLite
                        if tokio::fs::try_exists(&mediastore_exported_path)
                            .await
                            .unwrap_or(false)
                            && tokio::fs::rename(
                                &mediastore_exported_path,
                                &mediastore_exported_proc,
                            )
                            .await
                            .is_ok()
                        {
                            if let Ok(raw) =
                                tokio::fs::read_to_string(&mediastore_exported_proc).await
                            {
                                let _ = tokio::fs::remove_file(&mediastore_exported_proc).await;
                                let mut ack_lines: Vec<String> = Vec::new();
                                for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                    if let Some((dl_id, public_dest)) = line.split_once('|') {
                                        let id_clean = dl_id.trim();
                                        let new_dest = public_dest.trim().to_string();
                                        if let Ok(Some(mut job)) =
                                            engine_notify.storage.get_download(id_clean).await
                                        {
                                            let previous_dest = job.destination.clone();
                                            job.destination = new_dest.clone();
                                            if engine_notify.storage.upsert_download(&job).await.is_ok() {
                                                if !previous_dest.is_empty() {
                                                    ack_lines.push(format!(
                                                        "{id_clean}|{previous_dest}\n"
                                                    ));
                                                }
                                                let m =
                                                    meta_notify.read().await.get(&job.id).cloned();
                                                let _ = app_notify.emit(
                                                    "download-progress",
                                                    enrich_download(job, m.as_ref()),
                                                );
                                            }
                                        }
                                    }
                                }
                                if !ack_lines.is_empty() {
                                    use tokio::io::AsyncWriteExt;
                                    if let Ok(mut ack) = tokio::fs::OpenOptions::new()
                                        .create(true)
                                        .append(true)
                                        .open(&mediastore_ack_path)
                                        .await
                                    {
                                        for line in ack_lines {
                                            let _ = ack.write_all(line.as_bytes()).await;
                                        }
                                    }
                                }
                            }
                        }

                        // Drain "Open with ADM" magnet / .torrent intents
                        if tokio::fs::try_exists(&pending_intents_path)
                            .await
                            .unwrap_or(false)
                            && tokio::fs::rename(&pending_intents_path, &pending_intents_proc)
                                .await
                                .is_ok()
                        {
                            if let Ok(raw) = tokio::fs::read_to_string(&pending_intents_proc).await
                            {
                                let _ = tokio::fs::remove_file(&pending_intents_proc).await;
                                let dest_dir = engine_notify
                                    .storage
                                    .get_settings(&default_dest_notify)
                                    .await
                                    .map(|s| s.default_destination)
                                    .unwrap_or_else(|_| default_dest_notify.clone());
                                for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                    let src = line.to_string();
                                    let t_ref = Arc::clone(&torrents_notify);
                                    let st_ref = engine_notify.storage.clone();
                                    let d_ref = dest_dir.clone();
                                    let a_ref = app_notify.clone();
                                    tokio::spawn(async move {
                                        match t_ref.add_torrent_to_dir(&src, Some(&d_ref)).await {
                                            Ok(progress) => {
                                                let _ = st_ref
                                                    .upsert_saved_torrent(&SavedTorrent {
                                                        info_hash: progress.info_hash,
                                                        source: src.clone(),
                                                        name: progress.name,
                                                        destination: d_ref,
                                                        status: progress.status,
                                                    })
                                                    .await;
                                                let _ = a_ref.emit("browser-magnet-captured", src);
                                            }
                                            Err(e) => {
                                                let _ = a_ref.emit("torrent-error", e.to_string());
                                            }
                                        }
                                    });
                                }
                            }
                        }

                        let mut active = 0usize;
                        let mut total_speed: u64 = 0;
                        let mut sum_pct: f64 = 0.0;
                        let mut pct_count: usize = 0;
                        let mut first_name = String::new();
                        let mut newly_completed_paths = Vec::<(String, String)>::new();
                        // Background notification state comes from the live progress
                        // map fed by `download-progress` events, not lagging SQLite rows.
                        {
                            let dls = live_downloads_snapshot();
                            let present_dl_ids: std::collections::HashSet<String> =
                                dls.iter().map(|d| d.id.clone()).collect();
                            known_completed.retain(|id| present_dl_ids.contains(id));
                            for d in dls {
                                if d.status == DownloadStatus::Completed {
                                    if !seeded_completed {
                                        known_completed.insert(d.id.clone());
                                    } else if known_completed.insert(d.id.clone()) {
                                        newly_completed_paths
                                            .push((d.id.clone(), d.destination.clone()));
                                        completed_events.push(serde_json::json!({
                                            "id": format!("dl:{}", d.id),
                                            "title": "Download Complete",
                                            "text": d.filename,
                                        }));
                                    }
                                } else if matches!(
                                    d.status,
                                    DownloadStatus::Downloading
                                        | DownloadStatus::Connecting
                                        | DownloadStatus::Queued
                                ) {
                                    active += 1;
                                    total_speed += d.speed_bytes_per_second;
                                    if let Some(p) = d.percentage {
                                        sum_pct += p;
                                        pct_count += 1;
                                    }
                                    if first_name.is_empty() {
                                        first_name = d.filename;
                                    }
                                }
                            }
                            seeded_completed = true;
                        }
                        if !newly_completed_paths.is_empty() {
                            if let Ok(mut f) = tokio::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&mediastore_queue_path)
                                .await
                            {
                                use tokio::io::AsyncWriteExt;
                                for (id, p) in newly_completed_paths {
                                    let _ = f.write_all(format!("{id}|{p}\n").as_bytes()).await;
                                }
                            }
                        }
                        if let Ok(ts) = torrents_notify.list_torrents().await {
                            for t in ts {
                                let s = t.status.to_ascii_lowercase();
                                if s == "seeding" || s == "completed" || s == "finished" {
                                    // Fire exactly once on the first transition into a
                                    // completed state. Pre-seeded saved torrents are already
                                    // in `known_completed_torrents`, so they do not re-alert.
                                    if known_completed_torrents.insert(t.info_hash.clone()) {
                                        completed_events.push(serde_json::json!({
                                            "id": format!("tor:{}", t.info_hash),
                                            "title": "Torrent Complete",
                                            "text": t.name,
                                        }));
                                    }
                                    active += 1;
                                    total_speed += t.speed_bytes_per_second;
                                    sum_pct += t.percentage;
                                    pct_count += 1;
                                    if first_name.is_empty() {
                                        first_name = t.name;
                                    }
                                } else if s == "live"
                                    || s == "downloading"
                                    || s == "initializing"
                                    || s == "queued"
                                    || s == "checking"
                                {
                                    active += 1;
                                    total_speed += t.speed_bytes_per_second;
                                    sum_pct += t.percentage;
                                    pct_count += 1;
                                    if first_name.is_empty() {
                                        first_name = t.name;
                                    }
                                }
                            }
                        }
                        // Pending (INITIALIZING) torrents are not in librqbit's engine list yet,
                        // so count them here to keep the foreground service alive while metadata
                        // is still being discovered.
                        {
                            let st = app_notify.state::<AppState>();
                            let pend = st.pending_torrents.lock().await;
                            if !pend.is_empty() {
                                active += pend.len();
                                if first_name.is_empty() {
                                    if let Some(p) = pend.last() {
                                        first_name = p.name.clone();
                                    }
                                }
                            }
                        }
                        // Device Transfer activity keeps the Android foreground service alive.
                        let xfer_active = ACTIVE_SEND_TRANSFERS
                            .load(std::sync::atomic::Ordering::Relaxed)
                            + ACTIVE_RECEIVE_TRANSFERS
                                .load(std::sync::atomic::Ordering::Relaxed);
                        let downloads_active = active;
                        if xfer_active > 0 {
                            active += xfer_active;
                            if first_name.is_empty() {
                                first_name = "Device Transfer".to_string();
                            }
                        }
                        if completed_events.len() > 20 {
                            let drain_n = completed_events.len() - 20;
                            completed_events.drain(0..drain_n);
                        }
                        let (bg_enabled, live_notifs, done_notifs) = engine_notify
                            .storage
                            .get_settings(&default_dest_notify)
                            .await
                            .map(|s| {
                                (
                                    s.background_downloads_enabled,
                                    s.live_progress_notifications,
                                    s.completion_notifications,
                                )
                            })
                            .unwrap_or((true, true, true));
                        let avg_pct = if pct_count > 0 {
                            (sum_pct / pct_count as f64).round() as u64
                        } else {
                            0
                        };
                        let speed_mb = total_speed as f64 / (1024.0 * 1024.0);
                        let payload = serde_json::json!({
                            "active": active,
                            "title": if active == 0 {
                                "ADM Ready".to_string()
                            } else if active == 1 && !first_name.is_empty() {
                                first_name
                            } else {
                                format!("{active} active downloads")
                            },
                            "text": if active == 0 {
                                "No active downloads".to_string()
                            } else if downloads_active == 0 && xfer_active > 0 {
                                if xfer_active == 1 {
                                    "Transferring files…".to_string()
                                } else {
                                    format!("Transferring files • {xfer_active} active")
                                }
                            } else {
                                format!("{avg_pct}% • {speed_mb:.2} MB/s")
                            },
                            "backgroundDownloadsEnabled": bg_enabled,
                            "liveProgressNotifications": live_notifs,
                            "completionNotifications": done_notifs,
                            "completedEvents": completed_events,
                        });
                        if tokio::fs::write(&notify_tmp, payload.to_string())
                            .await
                            .is_ok()
                        {
                            let _ = tokio::fs::rename(&notify_tmp, &notify_path).await;
                        }
                    }
                });
            }

            let initial_shields = adblock_cfg.shields_enabled;
            // Generate a zero-padded 6-digit numeric PIN (000000-999999)
            let handoff_token = std::sync::Mutex::new(format!("{:06}", rand::random::<u32>() % 1_000_000));
            app.manage(AppState {
                engine,
                torrents,
                default_dest,
                data_dir,
                capture_port,
                capture_token,
                adm_home_url: std::sync::Mutex::new(None),
                mobile_shields: std::sync::atomic::AtomicBool::new(initial_shields),
                mobile_incognito: std::sync::atomic::AtomicBool::new(false),
                adblock_config: Arc::new(tokio::sync::RwLock::new(adblock_cfg)),
                captured_items,
                pending_torrents: Arc::new(tokio::sync::Mutex::new(Vec::new())),
                pending_next_id: std::sync::atomic::AtomicUsize::new(PENDING_TORRENT_ID_START),
                download_meta,
                media_pause_flags,
                handoff_enabled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                handoff_token,
                handoff_port: 47832,
                handoff_task: Arc::new(tokio::sync::Mutex::new(None)),
                pending_transfer_sessions: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                active_transfer_sessions: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                send_sessions: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                send_uploads: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                data_usage: initial_usage,
            });
            // Kick off the filter-list cache refresh in the background (instant startup:
            // stale/missing cache is updated here while the WebView loads).
            spawn_adblock_updater(app.handle().clone());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if payload.event() != tauri::webview::PageLoadEvent::Finished {
                return;
            }
            if webview.label() != "main" {
                return;
            }
            let url = payload.url();
            if is_local_app_url(url) || !matches!(url.scheme(), "http" | "https") {
                return;
            }
            let app = webview.app_handle();
            let state = app.state::<AppState>();
            let mut cfg = state
                .adblock_config
                .try_read()
                .map(|g| g.clone())
                .unwrap_or_default();
            cfg.shields_enabled = state
                .mobile_shields
                .load(std::sync::atomic::Ordering::Relaxed);
            let home_url = state
                .adm_home_url
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| "http://tauri.localhost/".to_string());
            let js = build_browser_init_js(
                state.capture_port,
                &state.capture_token,
                &cfg,
                Some(&home_url),
            );
            let _ = webview.eval(&js);
            let _ = app.emit("browser-navigated", url.to_string());
        })
        .invoke_handler(tauri::generate_handler![
            create_download,
            queue_download_from_sheet,
            pause_download,
            resume_download,
            retry_failed_downloads,
            set_download_wifi_only,
            cancel_download,
            list_downloads,
            delete_download,
            open_completed_file,
            compute_file_checksums,
            get_storage_stats,
            clean_temp_files,
            get_data_usage,
            reset_data_usage,
            record_data_usage,
            get_handoff_status,
            set_handoff_enabled,
            set_handoff_token,
            send_to_pc_handoff,
            send_files_to_pc,
            transfer_ping,
            transfer_offer_request,
            transfer_upload_begin,
            transfer_upload_chunk,
            transfer_upload_file_done,
            transfer_finish,
            transfer_abort,
            transfer_start_send,
            pick_transfer_send_files,
            pick_transfer_send_folder,
            respond_transfer_offer,
            transfer_saf_import_done,
            transfer_accept,
            transfer_decline,
            transfer_cancel,
            transfer_status,
            pause_all_transfers,
            resume_all_transfers,
            clear_completed_downloads,
            list_bookmarks,
            add_bookmark,
            remove_bookmark,
            list_history,
            add_history,
            clear_history,
            open_external_url,
            analyze_media,
            download_media,
            scan_page_media,
            search_or_browse,
            open_live_browser,
            set_browser_bounds,
            browser_control,
            get_adblock_state,
            set_shields_enabled,
            toggle_site_allowlist,
            add_custom_ad_domain,
            remove_custom_ad_domain,
            reset_adblock_stats,
            update_adblock_blocklist,
            list_captured_media,
            clear_captured_media,
            download_captured_item,
            add_torrent,
            list_torrents,
            pause_torrent,
            resume_torrent,
            delete_torrent,
            list_torrent_files,
            set_torrent_selected_files,
            get_torrent_details,
            get_settings,
            save_settings,
            pick_folder,
            resolve_folder_uri,
            start_qr_scan
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
