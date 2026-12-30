use futures_util::StreamExt;
use network_engine::{backoff_duration, is_retryable_status, NetworkClient, SpeedLimiter};
use reqwest::StatusCode;
use security::{safe_destination_path, validate_download_url};
use shared_types::{
    infer_category, DownloadPriority, DownloadProgress, DownloadRequest, DownloadStatus,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use storage::{SegmentRecord, StorageRepository};
use thiserror::Error;
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::{mpsc, watch, Mutex, Notify, RwLock};
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("security error: {0}")]
    Security(#[from] security::SecurityError),
    #[error("storage error: {0}")]
    Storage(#[from] storage::StorageError),
    #[error("network error: {0}")]
    Network(#[from] network_engine::NetworkError),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("download job not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlSignal {
    Running,
    Pause,
    Cancel,
}

/// Compute byte ranges for N connections: ChunkSize = ceil(S / N)
pub fn split_byte_ranges(total_size: u64, connections: u8) -> Vec<(u64, u64)> {
    let n = (connections.max(1)) as u64;
    if total_size == 0 {
        return vec![];
    }
    let chunk_size = total_size.div_ceil(n);
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < total_size {
        let end = (start + chunk_size - 1).min(total_size - 1);
        ranges.push((start, end));
        start = end + 1;
    }
    ranges
}

/// Splits an active `[start_byte, end_byte]` range in half if at least `min_steal_bytes * 2`
/// remain past `downloaded_bytes`. Returns `(victim_new_end, stolen_start, stolen_end)`.
pub fn try_steal_range(
    start_byte: u64,
    downloaded_bytes: u64,
    end_byte: u64,
    min_steal_bytes: u64,
) -> Option<(u64, u64, u64)> {
    let cur_pos = start_byte.saturating_add(downloaded_bytes);
    if cur_pos > end_byte {
        return None;
    }
    let remaining = end_byte - cur_pos + 1;
    if min_steal_bytes == 0 || remaining < min_steal_bytes.saturating_mul(2) {
        return None;
    }
    let mid = cur_pos + remaining / 2;
    if mid <= cur_pos || mid > end_byte {
        return None;
    }
    Some((mid - 1, mid, end_byte))
}

pub struct DownloadEngine {
    pub storage: StorageRepository,
    network: Arc<RwLock<NetworkClient>>,
    pub speed_limiter: SpeedLimiter,
    controls: Arc<Mutex<HashMap<String, watch::Sender<ControlSignal>>>>,
    active_done: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
    job_headers: Arc<Mutex<HashMap<String, HashMap<String, String>>>>,
    max_concurrent: Arc<AtomicUsize>,
    active_count: Arc<AtomicUsize>,
    slot_notify: Arc<Notify>,
}

struct SlotGuard {
    active_count: Arc<AtomicUsize>,
    slot_notify: Arc<Notify>,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.active_count.fetch_sub(1, Ordering::AcqRel);
        self.slot_notify.notify_waiters();
    }
}

impl DownloadEngine {
    pub fn new(storage: StorageRepository) -> Result<Self, DownloadError> {
        let network = NetworkClient::new()?;
        Ok(Self {
            storage,
            network: Arc::new(RwLock::new(network)),
            speed_limiter: SpeedLimiter::new(0),
            controls: Arc::new(Mutex::new(HashMap::new())),
            active_done: Arc::new(Mutex::new(HashMap::new())),
            job_headers: Arc::new(Mutex::new(HashMap::new())),
            max_concurrent: Arc::new(AtomicUsize::new(3)),
            active_count: Arc::new(AtomicUsize::new(0)),
            slot_notify: Arc::new(Notify::new()),
        })
    }

    pub async fn network_client(&self) -> NetworkClient {
        self.network.read().await.clone()
    }

    pub async fn set_proxy(&self, proxy_url: Option<&str>) -> Result<(), DownloadError> {
        let next = NetworkClient::with_proxy(proxy_url)?;
        *self.network.write().await = next;
        Ok(())
    }

    pub async fn set_max_concurrent(&self, max: u8) {
        self.max_concurrent
            .store((max.max(1)) as usize, Ordering::Release);
        self.slot_notify.notify_waiters();
    }

    pub fn set_global_speed_limit(&self, bps: u64) {
        self.speed_limiter.set_limit_bps(bps);
    }

    pub async fn create_job(
        &self,
        req: DownloadRequest,
        default_dest: &str,
        default_connections: u8,
    ) -> Result<DownloadProgress, DownloadError> {
        let parsed = validate_download_url(&req.url)?;
        let raw_name = req.filename.unwrap_or_else(|| {
            parsed
                .path_segments()
                .and_then(|mut s| s.next_back())
                .filter(|s| !s.is_empty())
                .unwrap_or("download.bin")
                .to_string()
        });
        let dest_dir = req.destination.unwrap_or_else(|| default_dest.to_string());
        fs::create_dir_all(&dest_dir).await?;
        let base_dest = safe_destination_path(Path::new(&dest_dir), &raw_name)?;
        let mut dest_path = base_dest.clone();
        let mut counter = 1u32;
        while fs::try_exists(&dest_path).await.unwrap_or(false)
            || fs::try_exists(part_path(&dest_path.to_string_lossy(), 0))
                .await
                .unwrap_or(false)
        {
            let stem = base_dest
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "download".to_string());
            let ext = base_dest
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            dest_path = Path::new(&dest_dir).join(format!("{stem} ({counter}){ext}"));
            counter += 1;
        }

        let filename = dest_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download.bin".to_string());
        let category = infer_category(&filename);

        let job = DownloadProgress {
            id: Uuid::new_v4().to_string(),
            url: parsed.to_string(),
            filename,
            destination: dest_path.to_string_lossy().to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bytes_per_second: 0,
            eta_seconds: None,
            percentage: None,
            connections: req.connections.unwrap_or(default_connections).clamp(1, 32),
            priority: req.priority.unwrap_or(DownloadPriority::Normal),
            category,
            status: DownloadStatus::Queued,
            error: None,
            media_type: None,
            parts_done: None,
            parts_total: None,
            duration_secs: None,
            resolution: None,
            source_page: req.source_page.clone(),
            date_added: None,
            wifi_only: req.wifi_only,
            can_resume: None,
        };

        self.storage.upsert_download(&job).await?;
        if let Some(hdrs) = req.headers {
            if !hdrs.is_empty() {
                if let Ok(json) = serde_json::to_string(&hdrs) {
                    let _ = self.storage.save_download_headers(&job.id, &json).await;
                }
                self.job_headers.lock().await.insert(job.id.clone(), hdrs);
            }
        }
        Ok(job)
    }

    pub async fn pause_download(&self, id: &str) -> Result<(), DownloadError> {
        let guard = self.controls.lock().await;
        if let Some(tx) = guard.get(id) {
            let _ = tx.send(ControlSignal::Pause);
        } else if let Some(mut job) = self.storage.get_download(id).await? {
            if matches!(
                job.status,
                DownloadStatus::Queued | DownloadStatus::Connecting | DownloadStatus::Downloading
            ) {
                job.status = DownloadStatus::Paused;
                job.speed_bytes_per_second = 0;
                job.eta_seconds = None;
                self.storage.upsert_download(&job).await?;
            }
        }
        Ok(())
    }

    pub async fn cancel_download(&self, id: &str) -> Result<(), DownloadError> {
        let done_notify = {
            let guard = self.controls.lock().await;
            if let Some(tx) = guard.get(id) {
                let _ = tx.send(ControlSignal::Cancel);
                self.active_done.lock().await.get(id).cloned()
            } else {
                None
            }
        };
        if let Some(notify) = done_notify {
            let _ =
                tokio::time::timeout(std::time::Duration::from_secs(5), notify.notified()).await;
            return Ok(());
        }
        if let Some(mut job) = self.storage.get_download(id).await? {
            let segs = self.storage.list_segments(id).await?;
            cleanup_part_files(&job.destination, &segs).await;
            job.status = DownloadStatus::Cancelled;
            job.speed_bytes_per_second = 0;
            job.eta_seconds = None;
            self.storage.upsert_download(&job).await?;
        }
        Ok(())
    }

    pub async fn delete_download(&self, id: &str) -> Result<(), DownloadError> {
        let _ = self.cancel_download(id).await;
        if let Some(job) = self.storage.get_download(id).await? {
            if let Ok(segs) = self.storage.list_segments(id).await {
                cleanup_part_files(&job.destination, &segs).await;
            }
        }
        self.job_headers.lock().await.remove(id);
        self.storage.delete_download(id).await?;
        Ok(())
    }

    pub async fn pause_all(&self) -> Result<(), DownloadError> {
        let list = self.storage.list_downloads().await?;
        for job in list {
            if matches!(
                job.status,
                DownloadStatus::Queued | DownloadStatus::Connecting | DownloadStatus::Downloading
            ) {
                let _ = self.pause_download(&job.id).await;
            }
        }
        Ok(())
    }

    pub async fn clear_completed(&self) -> Result<(), DownloadError> {
        let list = self.storage.list_downloads().await?;
        for job in list {
            if matches!(
                job.status,
                DownloadStatus::Completed | DownloadStatus::Cancelled
            ) {
                let _ = self.delete_download(&job.id).await;
            }
        }
        Ok(())
    }

    /// Executes or resumes a download job, streaming live progress updates if `progress_tx` is provided.
    pub async fn run_download(
        &self,
        id: &str,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<DownloadProgress, DownloadError> {
        let mut job = self
            .storage
            .get_download(id)
            .await?
            .ok_or_else(|| DownloadError::NotFound(id.to_string()))?;

        if matches!(
            job.status,
            DownloadStatus::Completed | DownloadStatus::Cancelled
        ) {
            return Ok(job);
        }

        let (ctrl_tx, ctrl_rx) = watch::channel(ControlSignal::Running);
        let done_notify = Arc::new(Notify::new());
        {
            let mut guard = self.controls.lock().await;
            if guard.contains_key(id) {
                return Ok(job); // already running or queued in run_download
            }
            guard.insert(id.to_string(), ctrl_tx);
            self.active_done
                .lock()
                .await
                .insert(id.to_string(), Arc::clone(&done_notify));
        }

        let mut ctrl_rx_wait = ctrl_rx.clone();
        // Acquire concurrency slot without deadlocking duplicate run_download calls
        let _slot_guard = loop {
            let sig = *ctrl_rx_wait.borrow();
            if sig != ControlSignal::Running {
                let mut guard = self.controls.lock().await;
                guard.remove(id);
                self.active_done.lock().await.remove(id);
                done_notify.notify_waiters();
                if sig == ControlSignal::Pause {
                    job.status = DownloadStatus::Paused;
                    if self.storage.get_download(id).await?.is_some() {
                        let _ = self.storage.upsert_download(&job).await;
                    }
                    emit_progress(&progress_tx, &job);
                } else if sig == ControlSignal::Cancel {
                    let segs = self.storage.list_segments(id).await.unwrap_or_default();
                    cleanup_part_files(&job.destination, &segs).await;
                    job.status = DownloadStatus::Cancelled;
                    if self.storage.get_download(id).await?.is_some() {
                        let _ = self.storage.upsert_download(&job).await;
                    }
                    emit_progress(&progress_tx, &job);
                }
                return Ok(job);
            }
            let max = self.max_concurrent.load(Ordering::Acquire).max(1);
            let cur = self.active_count.load(Ordering::Acquire);
            if cur < max
                && self
                    .active_count
                    .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                break SlotGuard {
                    active_count: Arc::clone(&self.active_count),
                    slot_notify: Arc::clone(&self.slot_notify),
                };
            }
            tokio::select! {
                _ = self.slot_notify.notified() => {}
                _ = ctrl_rx_wait.changed() => {}
            }
        };

        job = match self.storage.get_download(id).await? {
            Some(j) => j,
            None => {
                self.controls.lock().await.remove(id);
                self.active_done.lock().await.remove(id);
                done_notify.notify_waiters();
                return Err(DownloadError::NotFound(id.to_string()));
            }
        };
        if matches!(
            job.status,
            DownloadStatus::Completed | DownloadStatus::Cancelled
        ) {
            let mut guard = self.controls.lock().await;
            guard.remove(id);
            self.active_done.lock().await.remove(id);
            done_notify.notify_waiters();
            return Ok(job);
        }

        let result = self
            .execute_download_inner(&mut job, ctrl_rx, progress_tx.as_ref())
            .await;

        {
            let mut guard = self.controls.lock().await;
            guard.remove(id);
            self.active_done.lock().await.remove(id);
            done_notify.notify_waiters();
        }

        if let Err(err) = result {
            job.status = DownloadStatus::Failed;
            job.speed_bytes_per_second = 0;
            job.error = Some(err.to_string());
            if self.storage.get_download(id).await.ok().flatten().is_some() {
                let _ = self.storage.upsert_download(&job).await;
            }
            emit_progress(&progress_tx, &job);
            return Err(err);
        }

        Ok(job)
    }

    async fn execute_download_inner(
        &self,
        job: &mut DownloadProgress,
        mut ctrl_rx: watch::Receiver<ControlSignal>,
        progress_tx: Option<&mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<(), DownloadError> {
        job.status = DownloadStatus::Connecting;
        job.error = None;
        self.storage.upsert_download(job).await?;
        emit_progress_opt(progress_tx, job);

        let client = self.network_client().await;
        let mut custom_headers = self.job_headers.lock().await.get(&job.id).cloned();
        if custom_headers.is_none() {
            if let Ok(Some(json)) = self.storage.get_download_headers(&job.id).await {
                if let Ok(parsed) = serde_json::from_str::<HashMap<String, String>>(&json) {
                    custom_headers = Some(parsed);
                }
            }
        }

        let probe = tokio::select! {
            _ = ctrl_rx.changed() => {
                let sig = *ctrl_rx.borrow();
                if sig == ControlSignal::Pause {
                    job.status = DownloadStatus::Paused;
                    self.storage.upsert_download(job).await?;
                    emit_progress_opt(progress_tx, job);
                    return Ok(());
                } else if sig == ControlSignal::Cancel {
                    let segs = self.storage.list_segments(&job.id).await.unwrap_or_default();
                    cleanup_part_files(&job.destination, &segs).await;
                    job.status = DownloadStatus::Cancelled;
                    self.storage.upsert_download(job).await?;
                    emit_progress_opt(progress_tx, job);
                    return Ok(());
                }
                client.probe_with_headers(&job.url, custom_headers.as_ref()).await?
            }
            res = client.probe_with_headers(&job.url, custom_headers.as_ref()) => res?,
        };
        let mut segments = self.storage.list_segments(&job.id).await?;

        if !segments.is_empty() {
            // Revalidate ETag / Last-Modified / Content-Length before resuming
            let prev = self.storage.get_validators(&job.id).await?;
            let etag_changed = prev.etag.is_some() && prev.etag != probe.etag;
            let lm_changed =
                prev.last_modified.is_some() && prev.last_modified != probe.last_modified;
            let len_changed = job.total_bytes.is_some()
                && probe.content_length.is_some()
                && job.total_bytes != probe.content_length;

            if etag_changed || lm_changed || len_changed {
                return Err(DownloadError::Other(
                    "Remote file changed (ETag/Last-Modified/length mismatch); cannot safely resume"
                        .into(),
                ));
            }
        } else {
            if job.filename == "download.bin" || !job.filename.contains('.') {
                if let Some(suggested) = probe.suggested_filename.as_deref() {
                    if let Some(parent) = Path::new(&job.destination).parent() {
                        if let Ok(new_dest) = safe_destination_path(parent, suggested) {
                            let new_dest_str = new_dest.to_string_lossy().to_string();
                            let dest_exists = fs::try_exists(&new_dest).await.unwrap_or(false);
                            let part_exists = fs::try_exists(part_path(&new_dest_str, 0))
                                .await
                                .unwrap_or(false);
                            if !dest_exists && !part_exists {
                                if let Some(name) = new_dest.file_name() {
                                    job.filename = name.to_string_lossy().to_string();
                                    job.category = infer_category(&job.filename);
                                    job.destination = new_dest_str;
                                }
                            }
                        }
                    }
                }
            }
            job.total_bytes = probe.content_length;
            self.storage
                .set_validators(
                    &job.id,
                    probe.etag.as_deref(),
                    probe.last_modified.as_deref(),
                )
                .await?;

            if probe.accepts_ranges {
                if let Some(total) = probe.content_length {
                    if total > 0 && job.connections > 1 {
                        let ranges = split_byte_ranges(total, job.connections);
                        segments = ranges
                            .into_iter()
                            .enumerate()
                            .map(|(i, (s, e))| SegmentRecord {
                                segment_index: i as i64,
                                start_byte: s,
                                end_byte: Some(e),
                                downloaded_bytes: 0,
                                done: false,
                            })
                            .collect();
                    }
                }
            }

            if segments.is_empty() {
                // Single-connection fallback
                job.connections = 1;
                segments = vec![SegmentRecord {
                    segment_index: 0,
                    start_byte: 0,
                    end_byte: if probe.accepts_ranges {
                        probe.content_length.and_then(|t| t.checked_sub(1))
                    } else {
                        None
                    },
                    downloaded_bytes: 0,
                    done: false,
                }];
            }

            self.storage.replace_segments(&job.id, &segments).await?;
        }

        // Sync existing .part file sizes on disk
        let mut initial_total_downloaded = 0u64;
        for seg in &mut segments {
            let part = part_path(&job.destination, seg.segment_index);
            if let Ok(meta) = fs::metadata(&part).await {
                seg.downloaded_bytes = meta.len();
                if let Some(end) = seg.end_byte {
                    let expected_len = end - seg.start_byte + 1;
                    if seg.downloaded_bytes < expected_len {
                        seg.done = false;
                    }
                }
            } else {
                seg.downloaded_bytes = 0;
                seg.done = false;
            }
            initial_total_downloaded += seg.downloaded_bytes;
        }

        job.status = DownloadStatus::Downloading;
        job.downloaded_bytes = initial_total_downloaded;
        job.percentage = calc_percentage(initial_total_downloaded, job.total_bytes);
        self.storage.upsert_download(job).await?;
        emit_progress_opt(progress_tx, job);

        #[derive(Clone)]
        struct ActiveRange {
            start: u64,
            downloaded: Arc<AtomicU64>,
            end: Arc<AtomicU64>,
        }

        let total_counter = Arc::new(AtomicU64::new(initial_total_downloaded));
        let pending: std::collections::VecDeque<SegmentRecord> =
            segments.iter().filter(|s| !s.done).cloned().collect();
        let pending_count = pending.len();
        let worker_count = if pending_count == 0 {
            0
        } else {
            (job.connections as usize).max(1)
        };
        let queue = Arc::new(tokio::sync::Mutex::new(pending));
        let active_ranges: Arc<tokio::sync::Mutex<HashMap<i64, ActiveRange>>> =
            Arc::new(tokio::sync::Mutex::new(HashMap::new()));
        let next_seg_idx = Arc::new(std::sync::atomic::AtomicI64::new(
            segments.iter().map(|s| s.segment_index).max().unwrap_or(0) + 1,
        ));
        let mut handles = Vec::with_capacity(worker_count);

        for worker_idx in 0..worker_count {
            let network = client.clone();
            let storage = self.storage.clone();
            let speed_limiter = self.speed_limiter.clone();
            let url = job.url.clone();
            let download_id = job.id.clone();
            let dest = job.destination.clone();
            let hdrs = custom_headers.clone();
            let counter = Arc::clone(&total_counter);
            let q = Arc::clone(&queue);
            let active_map = Arc::clone(&active_ranges);
            let idx_gen = Arc::clone(&next_seg_idx);
            let mut rx = ctrl_rx.clone();

            handles.push(tokio::spawn(async move {
                if worker_idx >= pending_count {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                loop {
                    if *rx.borrow() != ControlSignal::Running {
                        break;
                    }
                    let next_seg = {
                        let mut guard = q.lock().await;
                        guard.pop_front()
                    };
                    let seg = match next_seg {
                        Some(s) => s,
                        None => {
                            let stolen_pair = {
                                struct StealCandidate {
                                    v_idx: i64,
                                    v_start: u64,
                                    v_dl: u64,
                                    v_end: u64,
                                    s_start: u64,
                                    s_end: u64,
                                    end_atom: Arc<AtomicU64>,
                                }
                                let guard = active_map.lock().await;
                                let mut best: Option<StealCandidate> = None;
                                let mut best_rem = 0u64;
                                for (k, ar) in guard.iter() {
                                    let end = ar.end.load(Ordering::SeqCst);
                                    let dl = ar.downloaded.load(Ordering::SeqCst);
                                    let cur = ar.start.saturating_add(dl);
                                    if cur <= end {
                                        let rem = end - cur + 1;
                                        if rem > best_rem {
                                            if let Some((v_end, s_start, s_end)) =
                                                try_steal_range(ar.start, dl, end, 256 * 1024)
                                            {
                                                best_rem = rem;
                                                best = Some(StealCandidate {
                                                    v_idx: *k,
                                                    v_start: ar.start,
                                                    v_dl: dl,
                                                    v_end,
                                                    s_start,
                                                    s_end,
                                                    end_atom: Arc::clone(&ar.end),
                                                });
                                            }
                                        }
                                    }
                                }
                                if let Some(cand) = best {
                                    cand.end_atom.store(cand.v_end, Ordering::SeqCst);
                                    let new_idx = idx_gen.fetch_add(1, Ordering::Relaxed);
                                    let victim_seg = SegmentRecord {
                                        segment_index: cand.v_idx,
                                        start_byte: cand.v_start,
                                        end_byte: Some(cand.v_end),
                                        downloaded_bytes: cand.v_dl,
                                        done: false,
                                    };
                                    let stolen_seg = SegmentRecord {
                                        segment_index: new_idx,
                                        start_byte: cand.s_start,
                                        end_byte: Some(cand.s_end),
                                        downloaded_bytes: 0,
                                        done: false,
                                    };
                                    Some((victim_seg, stolen_seg))
                                } else {
                                    None
                                }
                            };
                            let Some((victim_seg, stolen_seg)) = stolen_pair else {
                                break;
                            };
                            storage.upsert_segment(&download_id, &victim_seg).await?;
                            storage.upsert_segment(&download_id, &stolen_seg).await?;
                            stolen_seg
                        }
                    };
                    let seg_idx = seg.segment_index;
                    let shared_dl = Arc::new(AtomicU64::new(seg.downloaded_bytes));
                    let shared_end = seg.end_byte.map(|e| Arc::new(AtomicU64::new(e)));
                    if let Some(ref end_atom) = shared_end {
                        active_map.lock().await.insert(
                            seg_idx,
                            ActiveRange {
                                start: seg.start_byte,
                                downloaded: Arc::clone(&shared_dl),
                                end: Arc::clone(end_atom),
                            },
                        );
                    }
                    let res = download_segment(
                        network.clone(),
                        storage.clone(),
                        speed_limiter.clone(),
                        url.clone(),
                        download_id.clone(),
                        dest.clone(),
                        hdrs.clone(),
                        seg,
                        Arc::clone(&counter),
                        shared_end,
                        Some(shared_dl),
                        &mut rx,
                    )
                    .await;
                    active_map.lock().await.remove(&seg_idx);
                    res?;
                }
                Ok::<(), DownloadError>(())
            }));
        }

        // Background speed & progress reporter
        let mut last_bytes = initial_total_downloaded;
        let mut last_tick = std::time::Instant::now();
        let mut smoothed_speed: f64 = 0.0;
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(250));
        let mut all_done = false;

        while !all_done {
            ticker.tick().await;
            let cur = total_counter.load(Ordering::Relaxed);
            let elapsed = last_tick.elapsed().as_secs_f64();
            if elapsed >= 0.25 {
                let instant_speed = (cur.saturating_sub(last_bytes)) as f64 / elapsed;
                smoothed_speed = if smoothed_speed <= 0.0 {
                    instant_speed
                } else {
                    0.35 * instant_speed + 0.65 * smoothed_speed
                };
                job.speed_bytes_per_second = smoothed_speed.round() as u64;
                last_bytes = cur;
                last_tick = std::time::Instant::now();
            }
            job.downloaded_bytes = cur;
            job.percentage = calc_percentage(cur, job.total_bytes);
            job.eta_seconds = calc_eta(cur, job.total_bytes, job.speed_bytes_per_second);
            emit_progress_opt(progress_tx, job);

            if handles.iter().all(|h| h.is_finished()) {
                all_done = true;
            }
        }

        for h in handles {
            h.await.map_err(|e| DownloadError::Other(e.to_string()))??;
        }

        let signal = *ctrl_rx.borrow();
        job.downloaded_bytes = total_counter.load(Ordering::Relaxed);
        job.speed_bytes_per_second = 0;
        job.eta_seconds = None;
        job.percentage = calc_percentage(job.downloaded_bytes, job.total_bytes);

        match signal {
            ControlSignal::Pause => {
                job.status = DownloadStatus::Paused;
                self.storage.upsert_download(job).await?;
                emit_progress_opt(progress_tx, job);
                return Ok(());
            }
            ControlSignal::Cancel => {
                let latest_segs = self.storage.list_segments(&job.id).await?;
                cleanup_part_files(&job.destination, &latest_segs).await;
                job.status = DownloadStatus::Cancelled;
                self.storage.upsert_download(job).await?;
                emit_progress_opt(progress_tx, job);
                return Ok(());
            }
            ControlSignal::Running => {}
        }

        // Merge .part files into final destination
        let latest_segs = self.storage.list_segments(&job.id).await?;
        merge_part_files(&job.destination, &latest_segs).await?;

        let meta = fs::metadata(&job.destination).await?;
        let actual_len = meta.len();
        if let Some(expected) = job.total_bytes {
            if expected > 0 && actual_len != expected {
                return Err(DownloadError::Other(format!(
                    "Integrity check failed: expected {expected} bytes, got {actual_len} bytes"
                )));
            }
        }
        cleanup_part_files(&job.destination, &latest_segs).await;
        job.total_bytes = Some(actual_len);
        job.downloaded_bytes = actual_len;
        job.eta_seconds = Some(0);
        job.percentage = Some(100.0);
        job.status = DownloadStatus::Completed;
        self.storage.upsert_download(job).await?;
        emit_progress_opt(progress_tx, job);
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_segment(
    network: NetworkClient,
    storage: StorageRepository,
    speed_limiter: SpeedLimiter,
    url: String,
    download_id: String,
    dest: String,
    custom_headers: Option<HashMap<String, String>>,
    mut seg: SegmentRecord,
    total_counter: Arc<AtomicU64>,
    shared_end: Option<Arc<AtomicU64>>,
    shared_downloaded: Option<Arc<AtomicU64>>,
    ctrl_rx: &mut watch::Receiver<ControlSignal>,
) -> Result<(), DownloadError> {
    const MAX_RETRIES: u32 = 3;

    for attempt in 0..=MAX_RETRIES {
        if *ctrl_rx.borrow() != ControlSignal::Running {
            return Ok(());
        }

        match download_segment_once(
            &network,
            &storage,
            &speed_limiter,
            &url,
            &download_id,
            &dest,
            custom_headers.as_ref(),
            &mut seg,
            &total_counter,
            shared_end.as_ref(),
            shared_downloaded.as_ref(),
            ctrl_rx,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(DownloadError::Network(network_engine::NetworkError::UnexpectedStatus(st)))
                if is_retryable_status(st) && attempt < MAX_RETRIES =>
            {
                tokio::select! {
                    _ = tokio::time::sleep(backoff_duration(attempt)) => {}
                    _ = ctrl_rx.changed() => {
                        if *ctrl_rx.borrow() != ControlSignal::Running {
                            return Ok(());
                        }
                    }
                }
            }
            Err(DownloadError::Network(network_engine::NetworkError::Http(_)))
                if attempt < MAX_RETRIES =>
            {
                tokio::select! {
                    _ = tokio::time::sleep(backoff_duration(attempt)) => {}
                    _ = ctrl_rx.changed() => {
                        if *ctrl_rx.borrow() != ControlSignal::Running {
                            return Ok(());
                        }
                    }
                }
            }
            Err(DownloadError::Other(ref msg))
                if msg.starts_with("Premature EOF") && attempt < MAX_RETRIES =>
            {
                tokio::select! {
                    _ = tokio::time::sleep(backoff_duration(attempt)) => {}
                    _ = ctrl_rx.changed() => {
                        if *ctrl_rx.borrow() != ControlSignal::Running {
                            return Ok(());
                        }
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn download_segment_once(
    network: &NetworkClient,
    storage: &StorageRepository,
    speed_limiter: &SpeedLimiter,
    url: &str,
    download_id: &str,
    dest: &str,
    custom_headers: Option<&HashMap<String, String>>,
    seg: &mut SegmentRecord,
    total_counter: &Arc<AtomicU64>,
    shared_end: Option<&Arc<AtomicU64>>,
    shared_downloaded: Option<&Arc<AtomicU64>>,
    ctrl_rx: &mut watch::Receiver<ControlSignal>,
) -> Result<(), DownloadError> {
    let ppath = part_path(dest, seg.segment_index);
    if let Some(end) = seg.end_byte {
        let expected_len = end - seg.start_byte + 1;
        if seg.downloaded_bytes >= expected_len {
            if seg.downloaded_bytes > expected_len {
                if let Ok(f) = OpenOptions::new().write(true).open(&ppath).await {
                    let _ = f.set_len(expected_len).await;
                }
                total_counter.fetch_sub(seg.downloaded_bytes - expected_len, Ordering::Relaxed);
                seg.downloaded_bytes = expected_len;
            }
            seg.done = true;
            storage
                .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, true)
                .await?;
            return Ok(());
        }
    }

    let range_start = seg.start_byte + seg.downloaded_bytes;
    let range_opt = if seg.end_byte.is_some() || range_start > 0 {
        Some((range_start, seg.end_byte))
    } else {
        None
    };

    let resp = network
        .get_range_with_headers(url, range_opt, custom_headers)
        .await?;
    let status = resp.status();
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return Err(DownloadError::Network(
            network_engine::NetworkError::UnexpectedStatus(status),
        ));
    }
    if seg.start_byte > 0 && status != StatusCode::PARTIAL_CONTENT {
        return Err(DownloadError::Other(
            "Server ignored Range header on multi-part segment".into(),
        ));
    }

    let append = status == StatusCode::PARTIAL_CONTENT && seg.downloaded_bytes > 0;
    if !append && seg.downloaded_bytes > 0 {
        total_counter.fetch_sub(seg.downloaded_bytes, Ordering::Relaxed);
        seg.downloaded_bytes = 0;
    }

    let raw_file = if append {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&ppath)
            .await?
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&ppath)
            .await?
    };
    let mut file = BufWriter::with_capacity(1024 * 1024, raw_file);

    let mut stream = resp.bytes_stream();
    let mut since_flush = 0u64;

    loop {
        if *ctrl_rx.borrow() != ControlSignal::Running {
            file.flush().await?;
            storage
                .update_segment_progress(
                    download_id,
                    seg.segment_index,
                    seg.downloaded_bytes,
                    false,
                )
                .await?;
            return Ok(());
        }

        tokio::select! {
            _ = ctrl_rx.changed() => {
                if *ctrl_rx.borrow() != ControlSignal::Running {
                    file.flush().await?;
                    storage
                        .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, false)
                        .await?;
                    return Ok(());
                }
            }
            chunk_opt = stream.next() => {
                match chunk_opt {
                    Some(Ok(bytes)) => {
                        let mut slice = &bytes[..];
                        let mut hit_end = false;
                        if let Some(end_atom) = shared_end {
                            seg.end_byte = Some(end_atom.load(Ordering::SeqCst));
                        }
                        if let Some(end) = seg.end_byte {
                            let expected_len = end - seg.start_byte + 1;
                            let remaining = expected_len.saturating_sub(seg.downloaded_bytes);
                            if remaining == 0 {
                                break;
                            }
                            if (slice.len() as u64) >= remaining {
                                slice = &slice[..remaining as usize];
                                hit_end = true;
                            }
                        }
                        tokio::select! {
                            _ = ctrl_rx.changed() => {
                                if *ctrl_rx.borrow() != ControlSignal::Running {
                                    file.flush().await?;
                                    if let Some(end_atom) = shared_end {
                                        seg.end_byte = Some(end_atom.load(Ordering::SeqCst));
                                    }
                                    storage
                                        .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, false)
                                        .await?;
                                    return Ok(());
                                }
                            }
                            _ = speed_limiter.acquire(slice.len()) => {}
                        }
                        file.write_all(slice).await?;
                        let len = slice.len() as u64;
                        seg.downloaded_bytes += len;
                        if let Some(dl_atom) = shared_downloaded {
                            dl_atom.store(seg.downloaded_bytes, Ordering::Relaxed);
                        }
                        since_flush += len;
                        total_counter.fetch_add(len, Ordering::Relaxed);

                        if hit_end {
                            break;
                        }
                        if since_flush >= 2 * 1024 * 1024 {
                            since_flush = 0;
                            storage
                                .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, false)
                                .await?;
                        }
                    }
                    Some(Err(e)) => {
                        file.flush().await?;
                        storage
                            .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, false)
                            .await?;
                        return Err(DownloadError::Network(network_engine::NetworkError::Http(e)));
                    }
                    None => break,
                }
            }
        }
    }

    file.flush().await?;
    if let Some(end_atom) = shared_end {
        let dyn_end = end_atom.load(Ordering::SeqCst);
        if seg.end_byte != Some(dyn_end) {
            seg.end_byte = Some(dyn_end);
        }
    }
    if let Some(end) = seg.end_byte {
        let expected_len = end - seg.start_byte + 1;
        if seg.downloaded_bytes > expected_len {
            file.get_mut().set_len(expected_len).await?;
            seg.downloaded_bytes = expected_len;
        }
        if seg.downloaded_bytes < expected_len {
            storage.upsert_segment(download_id, seg).await?;
            return Err(DownloadError::Other(format!(
                "Premature EOF on segment {}: got {} of {} bytes",
                seg.segment_index, seg.downloaded_bytes, expected_len
            )));
        }
    }
    seg.done = true;
    storage.upsert_segment(download_id, seg).await?;
    Ok(())
}

fn part_path(dest: &str, segment_index: i64) -> PathBuf {
    PathBuf::from(format!("{dest}.part{segment_index}"))
}

async fn merge_part_files(dest: &str, segments: &[SegmentRecord]) -> Result<(), std::io::Error> {
    if segments.len() == 1 {
        let single = part_path(dest, segments[0].segment_index);
        if !fs::try_exists(&single).await.unwrap_or(false) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("missing segment file: {}", single.display()),
            ));
        }
        if fs::try_exists(dest).await.unwrap_or(false) {
            let _ = fs::remove_file(dest).await;
        }
        if fs::rename(&single, dest).await.is_err() {
            fs::copy(&single, dest).await?;
            let _ = fs::remove_file(&single).await;
        }
        return Ok(());
    }

    let staging = format!("{dest}.adm_merge");
    let raw_out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&staging)
        .await?;

    let mut ordered = segments.to_vec();
    ordered.sort_by_key(|s| s.start_byte);

    let total_expected: u64 = ordered
        .iter()
        .filter_map(|s| s.end_byte.map(|e| e.saturating_sub(s.start_byte) + 1))
        .sum();
    if total_expected > 0 {
        let _ = raw_out.set_len(total_expected).await;
    }
    let mut out = BufWriter::with_capacity(2 * 1024 * 1024, raw_out);

    for seg in &ordered {
        let p = part_path(dest, seg.segment_index);
        let mut inp = match fs::File::open(&p).await {
            Ok(f) => BufReader::with_capacity(2 * 1024 * 1024, f),
            Err(e) => {
                let _ = fs::remove_file(&staging).await;
                return Err(e);
            }
        };
        if let Err(e) = tokio::io::copy(&mut inp, &mut out).await {
            let _ = fs::remove_file(&staging).await;
            return Err(e);
        }
    }
    out.flush().await?;
    drop(out);
    if fs::try_exists(dest).await.unwrap_or(false) {
        let _ = fs::remove_file(dest).await;
    }
    if fs::rename(&staging, dest).await.is_err() {
        fs::copy(&staging, dest).await?;
        let _ = fs::remove_file(&staging).await;
    }
    Ok(())
}

async fn cleanup_part_files(dest: &str, segments: &[SegmentRecord]) {
    for seg in segments {
        let p = part_path(dest, seg.segment_index);
        let _ = fs::remove_file(p).await;
    }
}

fn calc_percentage(downloaded: u64, total: Option<u64>) -> Option<f64> {
    total.and_then(|t| {
        if t > 0 {
            Some(((downloaded as f64 / t as f64) * 100.0).min(100.0))
        } else {
            None
        }
    })
}

fn calc_eta(downloaded: u64, total: Option<u64>, speed_bps: u64) -> Option<u64> {
    if speed_bps == 0 {
        return None;
    }
    total.map(|t| t.saturating_sub(downloaded) / speed_bps)
}

fn emit_progress(tx: &Option<mpsc::UnboundedSender<DownloadProgress>>, item: &DownloadProgress) {
    if let Some(sender) = tx {
        let _ = sender.send(item.clone());
    }
}

fn emit_progress_opt(
    tx: Option<&mpsc::UnboundedSender<DownloadProgress>>,
    item: &DownloadProgress,
) {
    if let Some(sender) = tx {
        let _ = sender.send(item.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_test_server(
        payload: Arc<Vec<u8>>,
        support_range: bool,
        etag: Arc<Mutex<String>>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let payload = Arc::clone(&payload);
                let etag = Arc::clone(&etag);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let is_head = first_line.starts_with("HEAD ");
                    let range_hdr = req
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                        .and_then(|l| l.split(':').nth(1))
                        .map(|v| v.trim().to_string());

                    let cur_etag = etag.lock().await.clone();

                    if support_range {
                        if let Some(r) = range_hdr {
                            if let Some(spec) = r.strip_prefix("bytes=") {
                                let mut parts = spec.split('-');
                                let start: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
                                let end: usize = parts
                                    .next()
                                    .and_then(|s| if s.is_empty() { None } else { s.parse().ok() })
                                    .unwrap_or(payload.len().saturating_sub(1))
                                    .min(payload.len().saturating_sub(1));
                                let slice = &payload[start..=end];
                                let hdr = format!(
                                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: {}\r\nConnection: close\r\n\r\n",
                                    slice.len(),
                                    start,
                                    end,
                                    payload.len(),
                                    cur_etag
                                );
                                let _ = socket.write_all(hdr.as_bytes()).await;
                                if !is_head {
                                    let _ = socket.write_all(slice).await;
                                }
                                return;
                            }
                        }
                    }

                    let accept = if support_range { "bytes" } else { "none" };
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: {}\r\nETag: {}\r\nConnection: close\r\n\r\n",
                        payload.len(),
                        accept,
                        cur_etag
                    );
                    let _ = socket.write_all(hdr.as_bytes()).await;
                    if !is_head {
                        let _ = socket.write_all(&payload).await;
                    }
                });
            }
        });

        format!("http://127.0.0.1:{}/test.bin", addr.port())
    }

    #[test]
    fn splits_ranges_accurately() {
        let ranges = split_byte_ranges(100, 3);
        assert_eq!(ranges, vec![(0, 33), (34, 67), (68, 99)]);
    }

    #[tokio::test]
    async fn downloads_multipart_and_verifies_bytes() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-dl-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let db_path = tmp_dir.join("test.db");
        let repo = StorageRepository::connect(&db_path).await.unwrap();
        let engine = DownloadEngine::new(repo).unwrap();

        let payload: Vec<u8> = (0..(512 * 1024)).map(|i| (i % 251) as u8).collect();
        let url = spawn_test_server(
            Arc::new(payload.clone()),
            true,
            Arc::new(Mutex::new("\"etag-1\"".into())),
        )
        .await;

        let job = engine
            .create_job(
                DownloadRequest {
                    url,
                    filename: Some("multi.bin".into()),
                    destination: Some(tmp_dir.to_string_lossy().to_string()),
                    connections: Some(4),
                    priority: None,
                    headers: None,
                    ..Default::default()
                },
                &tmp_dir.to_string_lossy(),
                4,
            )
            .await
            .unwrap();

        let done = engine.run_download(&job.id, None).await.unwrap();
        assert_eq!(done.status, DownloadStatus::Completed);
        assert_eq!(done.downloaded_bytes, payload.len() as u64);
        let actual = fs::read(&done.destination).await.unwrap();
        assert_eq!(actual, payload);

        let _ = fs::remove_dir_all(&tmp_dir).await;
    }

    #[tokio::test]
    async fn falls_back_to_single_connection_without_range() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-single-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let db_path = tmp_dir.join("test.db");
        let repo = StorageRepository::connect(&db_path).await.unwrap();
        let engine = DownloadEngine::new(repo).unwrap();

        let payload: Vec<u8> = (0..(128 * 1024)).map(|i| (i % 199) as u8).collect();
        let url = spawn_test_server(
            Arc::new(payload.clone()),
            false,
            Arc::new(Mutex::new("\"etag-single\"".into())),
        )
        .await;

        let job = engine
            .create_job(
                DownloadRequest {
                    url,
                    filename: Some("single.bin".into()),
                    destination: Some(tmp_dir.to_string_lossy().to_string()),
                    connections: Some(8),
                    priority: None,
                    headers: None,
                    ..Default::default()
                },
                &tmp_dir.to_string_lossy(),
                8,
            )
            .await
            .unwrap();

        let done = engine.run_download(&job.id, None).await.unwrap();
        assert_eq!(done.status, DownloadStatus::Completed);
        assert_eq!(done.connections, 1);
        let actual = fs::read(&done.destination).await.unwrap();
        assert_eq!(actual, payload);

        let _ = fs::remove_dir_all(&tmp_dir).await;
    }

    #[tokio::test]
    async fn rejects_unsafe_resume_when_etag_changes() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-etag-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let db_path = tmp_dir.join("test.db");
        let repo = StorageRepository::connect(&db_path).await.unwrap();
        let engine = DownloadEngine::new(repo.clone()).unwrap();

        let payload: Vec<u8> = vec![42u8; 64 * 1024];
        let etag = Arc::new(Mutex::new("\"v1\"".into()));
        let url = spawn_test_server(Arc::new(payload), true, Arc::clone(&etag)).await;

        let mut job = engine
            .create_job(
                DownloadRequest {
                    url,
                    filename: Some("etag.bin".into()),
                    destination: Some(tmp_dir.to_string_lossy().to_string()),
                    connections: Some(2),
                    priority: None,
                    headers: None,
                    ..Default::default()
                },
                &tmp_dir.to_string_lossy(),
                2,
            )
            .await
            .unwrap();

        job.status = DownloadStatus::Paused;
        repo.upsert_download(&job).await.unwrap();
        repo.set_validators(&job.id, Some("\"v1\""), None)
            .await
            .unwrap();
        repo.replace_segments(
            &job.id,
            &[SegmentRecord {
                segment_index: 0,
                start_byte: 0,
                end_byte: Some(65535),
                downloaded_bytes: 1024,
                done: false,
            }],
        )
        .await
        .unwrap();

        // Simulate remote file changing on server
        *etag.lock().await = "\"v2\"".into();

        let res = engine.run_download(&job.id, None).await;
        assert!(res.is_err());
        let failed = repo.get_download(&job.id).await.unwrap().unwrap();
        assert_eq!(failed.status, DownloadStatus::Failed);

        let _ = fs::remove_dir_all(&tmp_dir).await;
    }

    #[tokio::test]
    async fn prevents_silent_overwrite_on_filename_collision() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-collide-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let db_path = tmp_dir.join("test.db");
        let repo = StorageRepository::connect(&db_path).await.unwrap();
        let engine = DownloadEngine::new(repo).unwrap();

        fs::write(tmp_dir.join("report.pdf"), b"existing")
            .await
            .unwrap();

        let job = engine
            .create_job(
                DownloadRequest {
                    url: "https://example.com/report.pdf".into(),
                    filename: Some("report.pdf".into()),
                    destination: Some(tmp_dir.to_string_lossy().to_string()),
                    connections: Some(4),
                    priority: None,
                    headers: None,
                    ..Default::default()
                },
                &tmp_dir.to_string_lossy(),
                4,
            )
            .await
            .unwrap();

        assert_eq!(job.filename, "report (1).pdf");
        assert_eq!(
            fs::read(tmp_dir.join("report.pdf")).await.unwrap(),
            b"existing"
        );

        let _ = fs::remove_dir_all(&tmp_dir).await;
    }

    #[tokio::test]
    async fn rejects_non_http_urls_before_network() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-badurl-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let db_path = tmp_dir.join("test.db");
        let repo = StorageRepository::connect(&db_path).await.unwrap();
        let engine = DownloadEngine::new(repo).unwrap();

        let res = engine
            .create_job(
                DownloadRequest {
                    url: "file:///etc/passwd".into(),
                    filename: None,
                    destination: Some(tmp_dir.to_string_lossy().to_string()),
                    connections: Some(4),
                    priority: None,
                    headers: None,
                    ..Default::default()
                },
                &tmp_dir.to_string_lossy(),
                4,
            )
            .await;

        assert!(res.is_err());
        let _ = fs::remove_dir_all(&tmp_dir).await;
    }

    #[test]
    fn try_steal_range_splits_cleanly_without_overlap_or_gap() {
        let (v_end, s_start, s_end) = try_steal_range(0, 100, 999, 200).unwrap();
        assert_eq!(v_end + 1, s_start);
        assert_eq!(s_end, 999);
        assert_eq!(v_end, 549);
        assert_eq!(s_start, 550);
        // Too small to steal returns None
        assert!(try_steal_range(0, 700, 999, 200).is_none());
        assert!(try_steal_range(0, 1000, 999, 200).is_none());
    }

    #[tokio::test]
    async fn merge_part_files_orders_stolen_segments_by_start_byte() {
        let tmp_dir = std::env::temp_dir().join(format!("adm-steal-merge-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).await.unwrap();
        let dest = tmp_dir.join("out.bin");
        let dest_str = dest.to_string_lossy().to_string();

        // Simulate seg 0 split into seg 0 [0..4] and stolen seg 2 [5..9], before seg 1 [10..14]
        fs::write(part_path(&dest_str, 0), b"AAAAA").await.unwrap();
        fs::write(part_path(&dest_str, 2), b"BBBBB").await.unwrap();
        fs::write(part_path(&dest_str, 1), b"CCCCC").await.unwrap();

        let segs = vec![
            SegmentRecord {
                segment_index: 0,
                start_byte: 0,
                end_byte: Some(4),
                downloaded_bytes: 5,
                done: true,
            },
            SegmentRecord {
                segment_index: 1,
                start_byte: 10,
                end_byte: Some(14),
                downloaded_bytes: 5,
                done: true,
            },
            SegmentRecord {
                segment_index: 2,
                start_byte: 5,
                end_byte: Some(9),
                downloaded_bytes: 5,
                done: true,
            },
        ];

        merge_part_files(&dest_str, &segs).await.unwrap();
        assert_eq!(fs::read(&dest).await.unwrap(), b"AAAAABBBBBCCCCC");
        let _ = fs::remove_dir_all(&tmp_dir).await;
    }
}
