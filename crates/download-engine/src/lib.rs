use futures_util::StreamExt;
use network_engine::{backoff_duration, is_retryable_status, NetworkClient, SpeedLimiter};
use reqwest::StatusCode;
use security::{safe_destination_path, validate_download_url};
use shared_types::{
    infer_category, DownloadPriority, DownloadProgress, DownloadRequest, DownloadStatus,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use storage::{SegmentRecord, StorageRepository};
use thiserror::Error;
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::{mpsc, watch, Mutex, RwLock, Semaphore};
use uuid::Uuid;

fn infer_extension_from_content_type(content_type: &str) -> Option<&'static str> {
    let ct = content_type.to_lowercase();
    if ct.contains("video/mp4") || ct.contains("application/mp4") {
        return Some(".mp4");
    }
    if ct.contains("video/webm") {
        return Some(".webm");
    }
    if ct.contains("video/x-matroska") || ct.contains("video/mkv") {
        return Some(".mkv");
    }
    if ct.contains("video/quicktime") {
        return Some(".mov");
    }
    if ct.contains("video/x-msvideo") {
        return Some(".avi");
    }
    if ct.contains("audio/mpeg") || ct.contains("audio/mp3") {
        return Some(".mp3");
    }
    if ct.contains("audio/mp4") || ct.contains("audio/m4a") {
        return Some(".m4a");
    }
    if ct.contains("audio/aac") {
        return Some(".aac");
    }
    if ct.contains("audio/flac") {
        return Some(".flac");
    }
    if ct.contains("audio/wav") || ct.contains("audio/x-wav") {
        return Some(".wav");
    }
    if ct.contains("audio/ogg") {
        return Some(".ogg");
    }
    if ct.contains("audio/opus") {
        return Some(".opus");
    }
    if ct.contains("application/octet-stream") {
        return Some(".bin");
    }
    if ct.contains("application/zip") {
        return Some(".zip");
    }
    if ct.contains("application/pdf") {
        return Some(".pdf");
    }
    None
}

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

pub struct DownloadEngine {
    pub storage: StorageRepository,
    network: Arc<RwLock<NetworkClient>>,
    pub speed_limiter: SpeedLimiter,
    controls: Arc<Mutex<HashMap<String, watch::Sender<ControlSignal>>>>,
    shutdown: Arc<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>>,
    job_headers: Arc<Mutex<HashMap<String, HashMap<String, String>>>>,
    concurrency_sem: Arc<RwLock<Arc<Semaphore>>>,
}

impl DownloadEngine {
    pub fn new(storage: StorageRepository) -> Result<Self, DownloadError> {
        let network = NetworkClient::new()?;
        Ok(Self {
            storage,
            network: Arc::new(RwLock::new(network)),
            speed_limiter: SpeedLimiter::new(0),
            controls: Arc::new(Mutex::new(HashMap::new())),
            shutdown: Arc::new(Mutex::new(HashMap::new())),
            job_headers: Arc::new(Mutex::new(HashMap::new())),
            concurrency_sem: Arc::new(RwLock::new(Arc::new(Semaphore::new(3)))),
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
        let permits = (max.max(1)) as usize;
        *self.concurrency_sem.write().await = Arc::new(Semaphore::new(permits));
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
        };

        self.storage.upsert_download(&job).await?;
        if let Some(hdrs) = req.headers {
            if !hdrs.is_empty() {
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
                self.storage.upsert_download(&job).await?;
            }
        }
        Ok(())
    }

    pub async fn cancel_download(&self, id: &str) -> Result<(), DownloadError> {
        {
            let guard = self.controls.lock().await;
            if let Some(tx) = guard.get(id) {
                let _ = tx.send(ControlSignal::Cancel);
                // Wait for the worker to fully stop before returning, so
                // callers (e.g. delete_download) won't race with live workers.
                if let Some(n) = self.shutdown.lock().await.get(id) {
                    n.notified().await;
                }
                return Ok(());
            }
        }
        if let Some(mut job) = self.storage.get_download(id).await? {
            let segs = self.storage.list_segments(id).await?;
            cleanup_part_files(&job.destination, &segs).await;
            job.status = DownloadStatus::Cancelled;
            job.speed_bytes_per_second = 0;
            self.storage.upsert_download(&job).await?;
        }
        Ok(())
    }

    /// Executes or resumes a download job, streaming live progress updates if `progress_tx` is provided.
    pub async fn run_download(
        &self,
        id: &str,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<DownloadProgress, DownloadError> {
        let sem = self.concurrency_sem.read().await.clone();
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|e| DownloadError::Other(e.to_string()))?;

        let mut job = self
            .storage
            .get_download(id)
            .await?
            .ok_or_else(|| DownloadError::NotFound(id.to_string()))?;

        if job.status == DownloadStatus::Completed {
            return Ok(job);
        }

        let (ctrl_tx, ctrl_rx) = watch::channel(ControlSignal::Running);
        let shutdown = Arc::new(tokio::sync::Notify::new());
        {
            let mut guard = self.controls.lock().await;
            if guard.contains_key(id) {
                return Ok(job); // already running
            }
            guard.insert(id.to_string(), ctrl_tx.clone());
        }
        {
            let mut guard = self.shutdown.lock().await;
            guard.insert(id.to_string(), Arc::clone(&shutdown));
        }

        let result = self
            .execute_download_inner(&mut job, ctrl_tx.clone(), ctrl_rx, progress_tx.as_ref())
            .await;

        {
            let mut guard = self.controls.lock().await;
            guard.remove(id);
        }
        {
            let mut guard = self.shutdown.lock().await;
            guard.remove(id);
        }
        shutdown.notify_waiters();

        if let Err(err) = result {
            job.status = DownloadStatus::Failed;
            job.speed_bytes_per_second = 0;
            job.error = Some(err.to_string());
            let _ = self.storage.upsert_download(&job).await;
            emit_progress(&progress_tx, &job);
            return Err(err);
        }

        Ok(job)
    }

    async fn execute_download_inner(
        &self,
        job: &mut DownloadProgress,
        ctrl_tx: watch::Sender<ControlSignal>,
        mut ctrl_rx: watch::Receiver<ControlSignal>,
        progress_tx: Option<&mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<(), DownloadError> {
        job.status = DownloadStatus::Connecting;
        job.error = None;
        self.storage.upsert_download(job).await?;
        emit_progress_opt(progress_tx, job);

        let client = self.network_client().await;
        let custom_headers = self.job_headers.lock().await.get(&job.id).cloned();
        let probe = client
            .probe_with_headers(&job.url, custom_headers.as_ref())
            .await?;

        // Infer extension from Content-Type for extensionless URLs (e.g. /videoplayback)
        if probe.content_type.is_some() {
            let needs_ext = job.filename == "download.bin" || !job.filename.contains('.');
            if needs_ext {
                if let Some(ext) =
                    infer_extension_from_content_type(probe.content_type.as_deref().unwrap_or(""))
                {
                    if !job.filename.ends_with(ext) {
                        job.filename.push_str(ext);
                        // Update destination path to match new filename
                        let dest_dir = std::path::Path::new(&job.destination)
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| job.destination.clone());
                        job.destination = std::path::Path::new(&dest_dir)
                            .join(&job.filename)
                            .to_string_lossy()
                            .to_string();
                    }
                }
            }
        }
        let mut segments = self.storage.list_segments(&job.id).await?;

        if !segments.is_empty() {
            // Revalidate ETag / Last-Modified before resuming
            let prev = self.storage.get_validators(&job.id).await?;
            let etag_changed =
                prev.etag.is_some() && probe.etag.is_some() && prev.etag != probe.etag;
            let etag_vanished = prev.etag.is_some() && probe.etag.is_none();
            let lm_changed = prev.last_modified.is_some()
                && probe.last_modified.is_some()
                && prev.last_modified != probe.last_modified;
            let lm_vanished = prev.last_modified.is_some() && probe.last_modified.is_none();

            // If we had validators before but the server no longer provides them,
            // we cannot safely verify the file hasn't changed.
            if etag_changed || etag_vanished || lm_changed || lm_vanished {
                return Err(DownloadError::Other(
                    "Remote file changed (ETag/Last-Modified mismatch); cannot safely resume"
                        .into(),
                ));
            }

            // If we have no validators at all, content_length must match what we expect.
            if prev.etag.is_none() && prev.last_modified.is_none() {
                if let (Some(prev_total), Some(probe_total)) =
                    (job.total_bytes, probe.content_length)
                {
                    if prev_total != probe_total {
                        return Err(DownloadError::Other(
                            "Remote file length changed; cannot safely resume".into(),
                        ));
                    }
                }
            }
        } else {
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
                    end_byte: probe.content_length.and_then(|t| t.checked_sub(1)),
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
            let expected_len = seg
                .end_byte
                .map(|e| e.saturating_sub(seg.start_byte).saturating_add(1))
                .unwrap_or(0);
            if let Ok(meta) = fs::metadata(&part).await {
                let on_disk = meta.len();
                if seg.done && on_disk < expected_len {
                    // .part marked done but truncated on disk: re-download it.
                    seg.done = false;
                    seg.downloaded_bytes = 0;
                    let _ = fs::remove_file(&part).await;
                } else {
                    seg.downloaded_bytes = on_disk;
                }
            } else if !seg.done {
                seg.downloaded_bytes = 0;
            }
            initial_total_downloaded += seg.downloaded_bytes;
        }

        job.status = DownloadStatus::Downloading;
        job.downloaded_bytes = initial_total_downloaded;
        job.percentage = calc_percentage(initial_total_downloaded, job.total_bytes);
        self.storage.upsert_download(job).await?;
        emit_progress_opt(progress_tx, job);

        let total_counter = Arc::new(AtomicU64::new(initial_total_downloaded));
        let mut handles = Vec::with_capacity(segments.len());

        for seg in segments.clone() {
            if seg.done {
                continue;
            }
            let network = client.clone();
            let storage = self.storage.clone();
            let speed_limiter = self.speed_limiter.clone();
            let url = job.url.clone();
            let download_id = job.id.clone();
            let dest = job.destination.clone();
            let hdrs = custom_headers.clone();
            let counter = Arc::clone(&total_counter);
            let mut rx = ctrl_rx.clone();

            handles.push(tokio::spawn(async move {
                download_segment(
                    network,
                    storage,
                    speed_limiter,
                    url,
                    download_id,
                    dest,
                    hdrs,
                    seg,
                    counter,
                    &mut rx,
                )
                .await
            }));
        }

        // Background speed & progress reporter (smoothed moving average)
        let mut last_bytes = initial_total_downloaded;
        let mut last_tick = std::time::Instant::now();
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(250));
        let mut speed_ema: Option<f64> = None;
        let mut all_done = false;

        while !all_done {
            tokio::select! {
                _ = ticker.tick() => {
                    let cur = total_counter.load(Ordering::Relaxed);
                    let elapsed = last_tick.elapsed().as_secs_f64().max(0.001);
                    let instant_bps = ((cur.saturating_sub(last_bytes)) as f64 / elapsed) as u64;
                    last_bytes = cur;
                    last_tick = std::time::Instant::now();
                    // Exponential moving average (alpha = 0.3) for smoother speed reporting
                    speed_ema = Some(match speed_ema {
                        Some(prev) => 0.3 * instant_bps as f64 + 0.7 * prev,
                        None => instant_bps as f64,
                    });
                    job.speed_bytes_per_second = speed_ema.unwrap_or(0.0) as u64;
                    job.downloaded_bytes = cur;
                    job.percentage = calc_percentage(cur, job.total_bytes);
                    job.eta_seconds = calc_eta(cur, job.total_bytes, job.speed_bytes_per_second);
                    emit_progress_opt(progress_tx, job);

                    if handles.iter().all(|h| h.is_finished()) {
                        all_done = true;
                    }
                }
                _ = ctrl_rx.changed() => {
                    match *ctrl_rx.borrow() {
                        ControlSignal::Pause | ControlSignal::Cancel => {
                            all_done = true;
                        }
                        ControlSignal::Running => {}
                    }
                }
            }
        }

        // Wait for all segments; on first error, cancel the rest.
        let mut first_error: Option<DownloadError> = None;
        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                    // Signal cancel to remaining workers
                    let _ = ctrl_tx.send(ControlSignal::Cancel);
                }
                Err(e) => {
                    if first_error.is_none() {
                        first_error = Some(DownloadError::Other(e.to_string()));
                    }
                    let _ = ctrl_tx.send(ControlSignal::Cancel);
                }
            }
        }
        if let Some(e) = first_error {
            return Err(e);
        }

        let signal = *ctrl_rx.borrow();
        job.downloaded_bytes = total_counter.load(Ordering::Relaxed);
        job.speed_bytes_per_second = 0;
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

        // Merge .part files into final destination, but verify integrity
        // BEFORE deleting .part files so we can recover on mismatch.
        let latest_segs = self.storage.list_segments(&job.id).await?;
        let actual_len = merge_part_files(&job.destination, &latest_segs).await?;
        if let Some(expected) = job.total_bytes {
            if expected > 0 && actual_len != expected {
                // Integrity failed: keep .part files for recovery, report error.
                return Err(DownloadError::Other(format!(
                    "Integrity check failed: expected {expected} bytes, got {actual_len} bytes"
                )));
            }
        }
        // Integrity OK: now clean up .part files.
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
            ctrl_rx,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(DownloadError::Network(network_engine::NetworkError::UnexpectedStatus(st)))
                if is_retryable_status(st) && attempt < MAX_RETRIES =>
            {
                tokio::time::sleep(backoff_duration(attempt)).await;
            }
            Err(DownloadError::Network(network_engine::NetworkError::Http(_)))
                if attempt < MAX_RETRIES =>
            {
                tokio::time::sleep(backoff_duration(attempt + 1)).await;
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
    ctrl_rx: &mut watch::Receiver<ControlSignal>,
) -> Result<(), DownloadError> {
    if let Some(end) = seg.end_byte {
        if seg.start_byte + seg.downloaded_bytes > end {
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

    // Validate Content-Range start byte on 206 responses
    if status == StatusCode::PARTIAL_CONTENT {
        if let Some(cr) = resp.headers().get(reqwest::header::CONTENT_RANGE) {
            if let Ok(cr_str) = cr.to_str() {
                // Format: "bytes start-end/total" or "bytes start-*/total"
                if let Some(rest) = cr_str.strip_prefix("bytes ") {
                    if let Some(dash) = rest.find('-') {
                        let start_str = &rest[..dash];
                        if let Ok(cr_start) = start_str.trim().parse::<u64>() {
                            if cr_start != range_start {
                                return Err(DownloadError::Other(format!(
                                    "Content-Range start mismatch: expected {range_start}, got {cr_start}"
                                )));
                            }
                        }
                    }
                }
            }
        }
    }

    let append = status == StatusCode::PARTIAL_CONTENT && seg.downloaded_bytes > 0;
    if !append && seg.downloaded_bytes > 0 {
        total_counter.fetch_sub(seg.downloaded_bytes, Ordering::Relaxed);
        seg.downloaded_bytes = 0;
    }

    let ppath = part_path(dest, seg.segment_index);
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
                        // Make speed limiting responsive to pause/cancel
                        tokio::select! {
                            _ = speed_limiter.acquire(bytes.len()) => {}
                            _ = ctrl_rx.changed() => {
                                if *ctrl_rx.borrow() != ControlSignal::Running {
                                    file.flush().await?;
                                    storage
                                        .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, false)
                                        .await?;
                                    return Ok(());
                                }
                            }
                        }
                        file.write_all(&bytes).await?;
                        let len = bytes.len() as u64;
                        seg.downloaded_bytes += len;
                        since_flush += len;
                        total_counter.fetch_add(len, Ordering::Relaxed);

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
    // On premature EOF (stream ended before reaching end_byte), do NOT mark done:
    // the segment is incomplete and must be re-downloaded on resume.
    if let Some(end) = seg.end_byte {
        let expected_end = end + 1;
        let actual_end = seg.start_byte + seg.downloaded_bytes;
        if actual_end < expected_end {
            storage
                .update_segment_progress(
                    download_id,
                    seg.segment_index,
                    seg.downloaded_bytes,
                    false,
                )
                .await?;
            return Err(DownloadError::Other(format!(
                "Premature EOF: expected {expected_end} bytes, got {actual_end} bytes"
            )));
        }
    }
    storage
        .update_segment_progress(download_id, seg.segment_index, seg.downloaded_bytes, true)
        .await?;
    Ok(())
}

fn part_path(dest: &str, segment_index: i64) -> PathBuf {
    PathBuf::from(format!("{dest}.part{segment_index}"))
}

async fn merge_part_files(dest: &str, segments: &[SegmentRecord]) -> Result<u64, std::io::Error> {
    if segments.len() == 1 {
        let single = part_path(dest, segments[0].segment_index);
        if fs::try_exists(&single).await.unwrap_or(false) {
            let meta = fs::metadata(&single).await?;
            let len = meta.len();
            fs::rename(&single, dest).await?;
            return Ok(len);
        }
        return Ok(0);
    }

    let raw_out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(dest)
        .await?;
    let mut out = BufWriter::with_capacity(2 * 1024 * 1024, raw_out);
    let mut total_len: u64 = 0;

    for seg in segments {
        let p = part_path(dest, seg.segment_index);
        let mut inp = BufReader::with_capacity(2 * 1024 * 1024, fs::File::open(&p).await?);
        let n = tokio::io::copy(&mut inp, &mut out).await?;
        total_len += n;
    }
    out.flush().await?;

    Ok(total_len)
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

    fn init_test_env() {
        std::env::set_var("ADM_ALLOW_LOCALHOST", "1");
    }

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
        init_test_env();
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
        init_test_env();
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
        init_test_env();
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
                },
                &tmp_dir.to_string_lossy(),
                4,
            )
            .await;

        assert!(res.is_err());
        let _ = fs::remove_dir_all(&tmp_dir).await;
    }
}
