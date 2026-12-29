use download_engine::DownloadEngine;
#[cfg(not(target_os = "android"))]
use media_engine::download_and_mux_with_ffmpeg;
use media_engine::{
    analyze_media_url, download_dash_to_file, download_hls_to_file, extract_browse_result,
    scan_page_links, BrowsePageResult, MediaAnalysis, MediaKind, ProtectionStatus, ScannedLink,
};
use security::{safe_destination_path, validate_download_url};
use shared_types::{
    infer_category, AppSettings, DownloadPriority, DownloadProgress, DownloadRequest,
    DownloadStatus, TorrentProgress,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use storage::{SavedTorrent, StorageRepository};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc;
use torrent_engine::TorrentEngine;

const PENDING_TORRENT_ID_START: usize = (u32::MAX as usize) - 10_000;

struct AppState {
    engine: Arc<DownloadEngine>,
    torrents: Arc<TorrentEngine>,
    default_dest: String,
    capture_port: u16,
    capture_token: String,
    adm_home_url: std::sync::Mutex<Option<String>>,
    mobile_shields: std::sync::atomic::AtomicBool,
    pending_torrents: Arc<tokio::sync::Mutex<Vec<(usize, String)>>>,
    pending_next_id: std::sync::atomic::AtomicUsize,
}

fn spawn_download_task(app: AppHandle, engine: Arc<DownloadEngine>, id: String) {
    let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();
    let app_events = app.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(progress) = rx.recv().await {
            let _ = app_events.emit("download-progress", progress);
        }
    });

    tauri::async_runtime::spawn(async move {
        let _ = engine.run_download(&id, Some(tx)).await;
    });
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

    let job = state
        .engine
        .create_job(
            request,
            &settings.default_destination,
            settings.default_connections,
        )
        .await
        .map_err(|e| e.to_string())?;

    spawn_download_task(app, Arc::clone(&state.engine), job.id.clone());
    Ok(job)
}

#[tauri::command]
async fn pause_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .engine
        .pause_download(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resume_download(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    spawn_download_task(app, Arc::clone(&state.engine), id);
    Ok(())
}

#[tauri::command]
async fn cancel_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .engine
        .cancel_download(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadProgress>, String> {
    state
        .engine
        .storage
        .list_downloads()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .engine
        .delete_download(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pause_all_transfers(state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.engine.pause_all().await;
    let _ = state.torrents.pause_all().await;
    Ok(())
}

#[tauri::command]
async fn resume_all_transfers(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(list) = state.engine.storage.list_downloads().await {
        for job in list {
            if matches!(job.status, DownloadStatus::Paused | DownloadStatus::Failed) {
                spawn_download_task(app.clone(), Arc::clone(&state.engine), job.id);
            }
        }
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
        .map_err(|e| e.to_string())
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
    state
        .engine
        .storage
        .add_bookmark(&url, &title)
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

#[tauri::command]
async fn list_history(state: State<'_, AppState>) -> Result<Vec<(String, String)>, String> {
    state
        .engine
        .storage
        .list_history()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_history(state: State<'_, AppState>, url: String, title: String) -> Result<(), String> {
    state
        .engine
        .storage
        .add_history(&url, &title)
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

#[tauri::command]
async fn analyze_media(state: State<'_, AppState>, url: String) -> Result<MediaAnalysis, String> {
    validate_download_url(&url).map_err(|e| e.to_string())?;
    let client = state.engine.network_client().await;
    analyze_media_url(&client, &url)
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
) -> Result<String, String> {
    validate_download_url(&video_url).map_err(|e| e.to_string())?;
    if let Some(ref aud) = audio_url {
        validate_download_url(aud).map_err(|e| e.to_string())?;
    }
    if matches!(
        protection_status,
        ProtectionStatus::DrmProtectedMedia | ProtectionStatus::EncryptedMedia
    ) {
        return Err(
            "Stream contains encryption/DRM signaling; only unencrypted authorized media is supported."
                .into(),
        );
    }

    let settings = state
        .engine
        .storage
        .get_settings(&state.default_dest)
        .await
        .map_err(|e| e.to_string())?;

    let dest = safe_destination_path(Path::new(&settings.default_destination), &filename)
        .map_err(|e| e.to_string())?;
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
    };

    state
        .engine
        .storage
        .upsert_download(&job)
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.emit("download-progress", job.clone());

    let storage = state.engine.storage.clone();
    let engine_ref = Arc::clone(&state.engine);
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        #[cfg(target_os = "android")]
        {
            let _ = audio_url;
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
            let res = if lower_v.contains(".mpd") {
                download_dash_to_file(&client, &video_url, &dest, |bytes, done, total| {
                    if last_emit.elapsed().as_millis() >= 400 || done == total {
                        last_emit = std::time::Instant::now();
                        let secs = start_time.elapsed().as_secs_f64().max(0.2);
                        job.downloaded_bytes = bytes;
                        job.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                        job.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                        let _ = app_bg.emit("download-progress", job.clone());
                    }
                })
                .await
            } else {
                download_hls_to_file(&client, &video_url, &dest, |bytes, done, total| {
                    if last_emit.elapsed().as_millis() >= 400 || done == total {
                        last_emit = std::time::Instant::now();
                        let secs = start_time.elapsed().as_secs_f64().max(0.2);
                        job.downloaded_bytes = bytes;
                        job.speed_bytes_per_second = (bytes as f64 / secs) as u64;
                        job.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                        let _ = app_bg.emit("download-progress", job.clone());
                    }
                })
                .await
            };
            match res {
                Ok(total_bytes) => {
                    job.total_bytes = Some(total_bytes);
                    job.downloaded_bytes = total_bytes;
                    job.percentage = Some(100.0);
                    job.status = DownloadStatus::Completed;
                }
                Err(e) => {
                    job.status = DownloadStatus::Failed;
                    job.error = Some(e.to_string());
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = engine_ref;
            match download_and_mux_with_ffmpeg(
                &video_url,
                audio_url.as_deref(),
                &dest,
                protection_status,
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
    {
        let mut p = state.pending_torrents.lock().await;
        p.push((pending_id, "Fetching torrent metadata...".into()));
    }
    let src_bg = source.clone();
    let dest_bg = dest.clone();
    let app_bg = app.clone();

    let pending_ref_outer = Arc::clone(&pending_ref);
    let app_outer = app.clone();
    tauri::async_runtime::spawn(async move {
        let inner = tauri::async_runtime::spawn(async move {
            let res = torrents.add_torrent_to_dir(&src_bg, Some(&dest_bg)).await;
            let still_pending = {
                let mut p = pending_ref.lock().await;
                let existed = p.iter().any(|(k, _)| *k == pending_id);
                p.retain(|(k, _)| *k != pending_id);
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
                p.retain(|(k, _)| *k != pending_id);
            }
            let _ = app_outer.emit(
                "torrent-error",
                format!("Torrent background task panicked: {join_err}"),
            );
        }
    });

    Ok(TorrentProgress {
        id: pending_id,
        name: "Fetching torrent metadata...".into(),
        info_hash: String::new(),
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bytes_per_second: 0,
        upload_speed_bytes_per_second: 0,
        peers_connected: 0,
        percentage: 0.0,
        status: "initializing".into(),
        error: None,
    })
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
    for (id, name) in pending.iter().rev() {
        list.insert(
            0,
            TorrentProgress {
                id: *id,
                name: name.clone(),
                info_hash: String::new(),
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bytes_per_second: 0,
                upload_speed_bytes_per_second: 0,
                peers_connected: 0,
                percentage: 0.0,
                status: "initializing".into(),
                error: None,
            },
        );
    }
    Ok(list)
}

#[tauri::command]
async fn pause_torrent(state: State<'_, AppState>, id: f64) -> Result<(), String> {
    let id = id as usize;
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
    let id = id as usize;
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
    let id = id as usize;
    if is_pending_torrent_id(id) {
        let pending = state.pending_torrents.lock().await;
        let name = pending
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, n)| n.clone())
            .ok_or_else(|| format!("torrent {id} not found"))?;
        return Ok(shared_types::TorrentDetails {
            id,
            name,
            info_hash: String::new(),
            source: None,
            output_folder: state.default_dest.to_string_lossy().to_string(),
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
            file_count: 0,
            files: Vec::new(),
            trackers: Vec::new(),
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
    let id = id as usize;
    if is_pending_torrent_id(id) {
        let mut pending = state.pending_torrents.lock().await;
        pending.retain(|(k, _)| *k != id);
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
    let id = id as usize;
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
    let id = id as usize;
    if is_pending_torrent_id(id) {
        return Ok(());
    }
    state
        .torrents
        .set_torrent_selected_files(id, indices)
        .await
        .map_err(|e| e.to_string())
}

async fn push_captured_item(
    captured_items: &tokio::sync::Mutex<Vec<ScannedLink>>,
    app: &AppHandle,
    item: ScannedLink,
) {
    let inserted = {
        let mut guard = captured_items.lock().await;
        if !guard.iter().any(|x| x.url == item.url) {
            guard.insert(0, item.clone());
            if guard.len() > 80 {
                guard.truncate(80);
            }
            true
        } else {
            false
        }
    };
    if inserted {
        let _ = app.emit("browser-media-captured", item);
    }
}

async fn start_capture_bridge(app: AppHandle, expected_token: String) -> u16 {
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
        return 0;
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let captured_items: Arc<tokio::sync::Mutex<Vec<ScannedLink>>> =
        Arc::new(tokio::sync::Mutex::new(Vec::new()));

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
                    let Ok(n) = socket.read(&mut tmp).await else {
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
                    let mut custom_name = None;
                    let mut ref_hdr = None;
                    let mut origin_hdr = None;
                    let mut ua_hdr = None;
                    let mut blocked_flag = false;
                    let mut dl_flag = false;
                    let mut frame_flag = false;
                    for (k, v) in parsed.query_pairs() {
                        if k == "token" {
                            req_token = Some(v.into_owned());
                        } else if k == "url" {
                            captured_url = Some(v.into_owned());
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
                        } else if k == "blocked" && v == "1" {
                            blocked_flag = true;
                        } else if k == "dl" && v == "1" {
                            dl_flag = true;
                        } else if k == "frame" && v == "1" {
                            frame_flag = true;
                        }
                    }
                    if req_token.as_deref() != Some(token.as_str()) {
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
                    } else if blocked_flag {
                        let _ = app.emit("browser-shield-blocked", 1u32);
                    } else if let Some(target) = captured_url {
                        let low_src = target.to_lowercase();
                        let is_torrent_src = low_src.starts_with("magnet:?")
                            || low_src.ends_with(".torrent")
                            || low_src.contains(".torrent?");
                        if is_torrent_src || validate_download_url(&target).is_ok() {
                            let kind = media_engine::classify_url(&target, None);
                            let mut fwd_headers = std::collections::HashMap::new();
                            if let Some(r) = ref_hdr.clone() {
                                fwd_headers.insert("Referer".to_string(), r);
                            }
                            if let Some(o) = origin_hdr.clone() {
                                fwd_headers.insert("Origin".to_string(), o);
                            }
                            if let Some(u) = ua_hdr.clone() {
                                fwd_headers.insert("User-Agent".to_string(), u);
                            }
                            let fwd_headers_opt = if fwd_headers.is_empty() {
                                None
                            } else {
                                Some(fwd_headers)
                            };
                            if dl_flag {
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
                                        let display = name_dl.clone().unwrap_or_else(|| {
                                            "Fetching torrent metadata...".into()
                                        });
                                        let pending_id = state
                                            .pending_next_id
                                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                        {
                                            let mut pending = state.pending_torrents.lock().await;
                                            pending.push((pending_id, display));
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
                                                .add_torrent_to_dir(&url_bg, Some(&dest_bg))
                                                .await;
                                            let still_pending = {
                                                let mut pending = pending_ref.lock().await;
                                                let existed =
                                                    pending.iter().any(|(k, _)| *k == pending_id);
                                                pending.retain(|(k, _)| *k != pending_id);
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
                                                pending.retain(|(k, _)| *k != pending_id);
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
                                        let base_name = name_dl.unwrap_or_else(|| {
                                            format!(
                                                "video_{}.mp4",
                                                uuid::Uuid::new_v4()
                                                    .to_string()
                                                    .chars()
                                                    .take(8)
                                                    .collect::<String>()
                                            )
                                        });
                                        let Ok(dest) = safe_destination_path(
                                            Path::new(&settings.default_destination),
                                            &base_name,
                                        ) else {
                                            return;
                                        };
                                        let final_name = dest
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or(base_name);
                                        let mut job = DownloadProgress {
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
                                            status: DownloadStatus::Downloading,
                                            error: None,
                                        };
                                        let _ = state.engine.storage.upsert_download(&job).await;
                                        let _ = app_dl.emit("download-progress", job.clone());
                                        let client = state.engine.network_client().await;
                                        let app_prog = app_dl.clone();
                                        let storage_prog = state.engine.storage.clone();
                                        let mut last_emit = std::time::Instant::now();
                                        let start_time = std::time::Instant::now();
                                        let res = if is_dash {
                                            download_dash_to_file(
                                                &client,
                                                &url_dl,
                                                &dest,
                                                |bytes, done, total| {
                                                    if last_emit.elapsed().as_millis() >= 400
                                                        || done == total
                                                    {
                                                        last_emit = std::time::Instant::now();
                                                        let secs = start_time
                                                            .elapsed()
                                                            .as_secs_f64()
                                                            .max(0.2);
                                                        job.downloaded_bytes = bytes;
                                                        job.speed_bytes_per_second =
                                                            (bytes as f64 / secs) as u64;
                                                        job.percentage = Some(
                                                            (done as f64 / total.max(1) as f64)
                                                                * 100.0,
                                                        );
                                                        let _ = app_prog
                                                            .emit("download-progress", job.clone());
                                                    }
                                                },
                                            )
                                            .await
                                        } else {
                                            download_hls_to_file(
                                                &client,
                                                &url_dl,
                                                &dest,
                                                |bytes, done, total| {
                                                    if last_emit.elapsed().as_millis() >= 400
                                                        || done == total
                                                    {
                                                        last_emit = std::time::Instant::now();
                                                        let secs = start_time
                                                            .elapsed()
                                                            .as_secs_f64()
                                                            .max(0.2);
                                                        job.downloaded_bytes = bytes;
                                                        job.speed_bytes_per_second =
                                                            (bytes as f64 / secs) as u64;
                                                        job.percentage = Some(
                                                            (done as f64 / total.max(1) as f64)
                                                                * 100.0,
                                                        );
                                                        let _ = app_prog
                                                            .emit("download-progress", job.clone());
                                                    }
                                                },
                                            )
                                            .await
                                        };
                                        match res {
                                            Ok(total_bytes) => {
                                                job.downloaded_bytes = total_bytes;
                                                job.total_bytes = Some(total_bytes);
                                                job.percentage = Some(100.0);
                                                job.status = DownloadStatus::Completed;
                                            }
                                            Err(e) => {
                                                job.status = DownloadStatus::Failed;
                                                job.error = Some(e.to_string());
                                            }
                                        }
                                        let _ = storage_prog.upsert_download(&job).await;
                                        let _ = app_prog.emit("download-progress", job);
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
                                            spawn_download_task(
                                                app_dl.clone(),
                                                Arc::clone(&state.engine),
                                                job.id,
                                            );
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
                                tauri::async_runtime::spawn(async move {
                                    let state = app_fr.state::<AppState>();
                                    let client = state.engine.network_client().await;
                                    if let Ok(html) = client.get_text(&frame_url).await {
                                        for found in scan_page_links(&html, &frame_url) {
                                            push_captured_item(&items_fr, &app_fr, found).await;
                                        }
                                    }
                                });
                            } else {
                                push_captured_item(&items, &app, ScannedLink { url: target, kind })
                                    .await;
                            }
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

fn build_browser_init_js(port: u16, token: &str, shields: bool, home_url: Option<&str>) -> String {
    if port == 0 {
        return String::new();
    }
    let home_json = serde_json::to_string(&home_url).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(function() {{
  if (!document.documentElement || window.__admInitDone) return;
  window.__admInitDone = true;
  const ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&url=";
  const LIST_ENDPOINT = "http://127.0.0.1:{port}/list?token={token}";
  const CLEAR_ENDPOINT = "http://127.0.0.1:{port}/clear?token={token}";
  const DL_ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&dl=1&url=";
  const SHIELD_PING = "http://127.0.0.1:{port}/capture?token={token}&blocked=1";
  const SHIELDS = {shields};
  const HOME_URL = {home_json};
  const AD_HOSTS = ["doubleclick.net","googlesyndication.com","googleadservices.com","google-analytics.com","adnxs.com","criteo.com","taboola.com","outbrain.com","popads.net","popcash.net","propellerads.com","amazon-adsystem.com","scorecardresearch.com","moatads.com","adform.net","adtechus.com","advertising.com","aolsvc.com","appnexus.com","atdmt.com","bidswitch.net","buysellads.com","casalemedia.com","connexity.com","contextweb.com","demandbase.com","doubleverify.com","emxdgt.com","exoclick.com","eyeota.com","flite.com","gumgum.com","imdb.com","imrworldwide.com","juicyads.com","liveramp.com","lotame.com","media.net","medianet.com","microad.com","mookie1.com","nexacore.com","nexstar.com","nr-data.net","omnitagjs.com","openx.com","outbrain.com","pingdom.com","pubmatic.com","quantserve.com","rubiconproject.com","rudderstack.com","segment.com","servedby-pulseapp.com","simpla.fyi","smartadserver.com","sovrn.com","statcounter.com","tapad.com","themojito.com","tracked.com","turn.com","underarmour.com","yieldbot.com","yieldmo.com","yieldmanager.com","z5x.net","zedo.com","zonos.com","adition.com","adk2x.com","adledge.com","admixer.co","adsafeprotected.com","adtelligent.com","advertserve.com","amazon-adsystem.com","analytics.google.com","applovin.com","appnext.com","appsflyer.com","analytics.yahoo.com","appdynamics.com","atlassian.net","audience1st.com","auditoriummedia.com","bidswitch.com","binari.com","bizographics.com","bluecava.com","bnrate.com","britecore.com","chartbeat.com","choicestream.com","clickagy.com","clickcease.com","clickfunnels.com","cloudflareinsights.com","criteo.com","crowdcontrolharmony.com","cruxdata.io","datadoghq.com","dataxu.com","decisionmark.com","drip.com","emsdvr.com","everestjs.com","extole.com","facebook.com","fbcdn.net","flashtalking.com","fortune.com","ga.js","geotrust.com","gigya.com","googleadservices.com","googletagservices.com","heapanalytics.com","hotjar.com","hs-analytics.net","ibillboard.com","ifachina.com","imworldwide.com","improvedigital.com","inner-active.com","inspectlet.com","integralads.com","ipredictive.com","jivan.io","kawanza.com","kissmetrics.com","liverail.com","lomadee.com","mashable.com","media6degrees.com","mediaplex.com","mobileadnetwork.com","mopub.com","nativepxl.com","nielsen.com","omniture.com","one.all.com","one.all.com","one.all.com","openadstream.com","optimove.net","pangle.com","partnerads.com","permutive.com","pinterest.com","pingdom.io","pixel.adsafeprotected.com","pixel.quantserve.com","plist.com","pmdstatic.com","popin.cc","pubexchange.com","pubmine.com","pubnub.com","pushcrew.com","quantummetric.com","qubit.com","reactful.com","reddit.com","retargetly.com","revcontent.com","richmetrics.com","rtbidder.com","rubiconproject.com","salesforce.com","samsungads.com","sharethis.com","simple-reach.com","siteheart.com","smaato.com","snapchat.com","spreadshirt.com","stackadapt.com","statcounter.com","steelhousemedia.com","stumbleupon.com","taboola.com","tapad.com","teads.tv","tealiumiq.com","tinypulse.com","tmg.com","track.adform.net","track.criteo.com","tracking.google.com","trackjs.com","trafficjunky.com","trafficfactory.com","tripadvisor.com","truste.com","twitch.tv","twitter.com","unbxd.com","upworthy.com","usertracking.com","veinteractive.com","verisign.com","versus.com","vft.com","vwcdn.com","webengage.com","webmasterprofi.com","webtrends.com","wemakeprice.com","wired.com","wpxyz.com","xaxis.com","xmlsocial.com","xonomy.com","yahoo.com","yimg.com","yotpo.com","youtube.com","zeotap.com","zscaler.com"];
  const VIDEO_HOSTS = ["googlevideo.com","youtube.com","ytimg.com","vimeo.com","dailymotion.com","netflix.com","twitch.tv","facebook.com","instagram.com","tiktok.com","akamaihd.net","cloudfront.net","azureedge.net","fastly.net","jwpltx.com","vimeocdn.com","brightcove.com","brightcove.net"];
  function isAd(u) {{
    try {{
      const h = new URL(u, location.href).hostname.toLowerCase();
      if (VIDEO_HOSTS.some((d) => h === d || h.endsWith("." + d))) return false;
      return AD_HOSTS.some((d) => h === d || h.endsWith("." + d));
    }} catch (_) {{ return false; }}
  }}
  const IS_CHALLENGE_PAGE = /cloudflare\.com$/i.test(location.hostname) || location.pathname.startsWith('/cdn-cgi/');
  const origFetchRef = window.fetch.bind(window);
  const clearPromise = window === window.top
    ? origFetchRef(CLEAR_ENDPOINT).catch(() => {{}})
    : Promise.resolve();
  const seen = new Set();
  const seenFrames = new Set();
  const captured = [];
  const MEDIA_RE = /\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v|m4s|ts|m2ts|flv|vob|3gp|ogv|mp3|m4a|aac|flac|wav|ogg|opus|m4b|wma|amr|vtt|srt|ass|ssa|sub|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\.gz|iso|exe|msi|apk|torrent)(\?|$)/i;
  function isMediaUrl(abs) {{
    if (MEDIA_RE.test(abs)) return true;
    const low = abs.toLowerCase();
    return low.includes('/videoplayback') || low.includes('googlevideo.com') || low.includes('/api/timedtext') || low.includes('mime=video') || low.includes('mime%3dvideo') || low.includes('mime=audio') || low.includes('mime%3daudio') || low.includes('.m3u8') || low.includes('.mpd');
  }}
  function normalizeAndDescribe(abs) {{
    try {{
      if (abs.toLowerCase().startsWith('magnet:?')) {{
        const dn = new URL(abs).searchParams.get('dn') || 'Torrent Magnet';
        return {{ url: abs, key: abs, label: '🧲 ' + dn, filename: '' }};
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
        return {{ url: u.toString(), key, label, filename }};
      }}
      if (u.pathname.includes('/api/timedtext')) {{
        const lang = u.searchParams.get('lang') || 'sub';
        return {{ url: abs, key: abs, label: '📝 Subtitle (' + lang + ')', filename: 'subtitle_' + lang + '.vtt' }};
      }}
      const tail = u.pathname.split('/').pop() || u.hostname;
      let icon = '⬇ ';
      if (/\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v)(\?|$)/i.test(abs)) icon = '🎬 ';
      else if (/\.(mp3|m4a|aac|flac|wav|ogg|opus)(\?|$)/i.test(abs)) icon = '🔊 ';
      else if (/\.(vtt|srt|ass|ssa|sub)(\?|$)/i.test(abs)) icon = '📝 ';
      else if (/\.(pdf|doc|docx|ppt|pptx|xls|xlsx|epub)(\?|$)/i.test(abs)) icon = '📄 ';
      else if (/\.(zip|rar|7z|iso|apk|exe|torrent)(\?|$)/i.test(abs)) icon = '📦 ';
      return {{ url: abs, key: abs, label: icon + tail, filename: '' }};
    }} catch (_) {{
      return {{ url: abs, key: abs, label: abs, filename: '' }};
    }}
  }}
  const NON_MEDIA_EXT_RE = /\.(js|mjs|css|png|jpe?g|gif|svg|webp|ico|woff2?|ttf|eot|otf|json|html?|xml|wasm)(\?|$)/i;
  function addCapturedItem(abs, force) {{
    if (!force && !isMediaUrl(abs)) return;
    if (force && NON_MEDIA_EXT_RE.test(abs)) return;
    const info = normalizeAndDescribe(abs);
    if (seen.has(info.key)) return;
    seen.add(info.key);
    captured.unshift(info);
    return info;
  }}
  function hdrQuery() {{
    let q = '&ref=' + encodeURIComponent(location.href);
    if (location.origin && location.origin !== 'null') q += '&origin=' + encodeURIComponent(location.origin);
    if (navigator.userAgent) q += '&ua=' + encodeURIComponent(navigator.userAgent);
    return q;
  }}
  function report(u, force) {{
    try {{
      if (u && typeof u === 'object' && typeof u.href === 'string') u = u.href;
      if (!u || typeof u !== 'string') return;
      if (u.startsWith("http://127.0.0.1:{port}/")) return;
      const abs = u.toLowerCase().startsWith('magnet:?') ? u : new URL(u, location.href).toString();
      if (abs.startsWith("http://127.0.0.1:{port}/")) return;
      if (!/^(https?:\/\/|magnet:\?)/i.test(abs)) return;
      if (isAd(abs)) return;
      if (abs.toLowerCase().startsWith('magnet:?') || /\.torrent(\?|$)/i.test(abs)) {{
        origFetchRef(DL_ENDPOINT + encodeURIComponent(abs) + hdrQuery()).catch(() => {{}});
        return;
      }}
      const info = addCapturedItem(abs, !!force);
      if (info) {{
        if (window !== window.top) {{
          try {{ window.top.postMessage({{ __admCapture: true, url: info.url }}, '*'); }} catch (_) {{}}
        }}
        origFetchRef(ENDPOINT + encodeURIComponent(info.url) + hdrQuery()).catch(() => {{}});
      }}
    }} catch (_) {{}}
  }}
  if (window === window.top) {{
    window.addEventListener('message', (e) => {{
      try {{
        if (e && e.data && e.data.__admCapture && e.data.url) {{
          report(e.data.url, true);
        }}
      }} catch (_) {{}}
    }});
  }}
  function isMediaContentType(ct) {{
    if (!ct) return false;
    const low = ct.toLowerCase();
    return low.startsWith('video/') || low.startsWith('audio/') || low.includes('mpegurl') || low.includes('dash+xml');
  }}
  function inspectManifestPayload(url, ct, txt) {{
    if (!txt || typeof txt !== 'string') return;
    const head = txt.slice(0, 256);
    if (/^\s*(#EXTM3U|<MPD\b)/i.test(head)) {{
      report(url, true);
      return;
    }}
    if (ct && ct.toLowerCase().includes('json') && txt.length <= 65536) {{
      const matches = txt.match(/https?:\\?\/\\?\/[^\s"'<>\\]+(?:\.m3u8|\.mpd|\.mp4)(?:[^\s"'<>\\]*)/gi);
      if (matches) {{
        for (let i = 0; i < Math.min(matches.length, 8); i++) {{
          report(matches[i].replace(/\\\//g, '/'), true);
        }}
      }}
    }}
  }}
  if (!IS_CHALLENGE_PAGE) {{
    const origFetch = window.fetch;
    window.fetch = function(input, init) {{
      const u = typeof input === 'string' ? input : (input instanceof URL ? input.href : input?.url);
      if (u && u.startsWith("http://127.0.0.1:{port}/")) {{
        return origFetch.apply(this, arguments);
      }}
      if (SHIELDS && u && isAd(u)) {{
        origFetchRef(SHIELD_PING).catch(() => {{}});
        return Promise.reject(new Error("Blocked by ADM Shields"));
      }}
      report(u, false);
      return origFetch.apply(this, arguments).then((res) => {{
        try {{
          const ct = res && res.headers ? (res.headers.get('content-type') || '') : '';
          const resUrl = res.url || u;
          if (isMediaContentType(ct)) {{
            report(resUrl, true);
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
      if (SHIELDS && u && isAd(u)) {{
        origFetchRef(SHIELD_PING).catch(() => {{}});
        const args = Array.prototype.slice.call(arguments);
        args[1] = 'about:blank';
        return origOpen.apply(this, args);
      }}
      try {{ this.__admUrl = typeof u === 'string' ? u : (u?.href || ''); }} catch (_) {{}}
      report(u, false);
      return origOpen.apply(this, arguments);
    }};
    XMLHttpRequest.prototype.send = function() {{
      try {{
        this.addEventListener('load', function() {{
          try {{
            const ct = (this.getResponseHeader && this.getResponseHeader('content-type')) || '';
            const resUrl = this.responseURL || this.__admUrl;
            if (isMediaContentType(ct)) {{
              report(resUrl, true);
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
            if (SHIELDS && typeof u === 'string' && isAd(u)) {{
              origFetchRef(SHIELD_PING).catch(() => {{}});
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
            if (SHIELDS && typeof u === 'string' && isAd(u)) {{
              origFetchRef(SHIELD_PING).catch(() => {{}});
              origIframeSrc.set.call(this, 'about:blank');
              return;
            }}
            origIframeSrc.set.call(this, u);
          }}
        }});
      }}
    }} catch (_) {{}}
    // Hide common ad element selectors via CSS (specific enough to avoid non-ad content)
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
    try {{
      if (performance.setResourceTimingBufferSize) performance.setResourceTimingBufferSize(1000);
      const po = new PerformanceObserver((list) => {{
        const entries = list.getEntries();
        for (let i = 0; i < entries.length; i++) report(entries[i].name);
      }});
      po.observe({{ type: 'resource' }});
    }} catch (_) {{}}
    // Capture media exactly when a video/audio element starts playing.
    // This is lightweight, passive, and works for streamed/HLS/DASH media too.
    try {{
      const origPlay = HTMLMediaElement.prototype.play;
      HTMLMediaElement.prototype.play = function() {{
        try {{
          report(this.currentSrc || this.src, true);
          if (this.querySelectorAll) {{
            this.querySelectorAll('source[src]').forEach((s) => report(s.src, true));
          }}
        }} catch (_) {{}}
        return origPlay.apply(this, arguments);
      }};
      const origLoad = HTMLMediaElement.prototype.load;
      HTMLMediaElement.prototype.load = function() {{
        try {{
          report(this.currentSrc || this.src, true);
          if (this.querySelectorAll) {{
            this.querySelectorAll('source[src]').forEach((s) => report(s.src, true));
          }}
        }} catch (_) {{}}
        return origLoad.apply(this, arguments);
      }};
      const origMediaSrc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'src');
      if (origMediaSrc && origMediaSrc.set && origMediaSrc.get) {{
        Object.defineProperty(HTMLMediaElement.prototype, 'src', {{
          configurable: true,
          enumerable: true,
          get: origMediaSrc.get,
          set(u) {{
            try {{ report(u, true); }} catch (_) {{}}
            origMediaSrc.set.call(this, u);
          }}
        }});
      }}
      ['play', 'playing', 'loadedmetadata', 'loadstart'].forEach((ev) => {{
        document.addEventListener(ev, (e) => {{
          const el = e && e.target;
          if (el && (el.tagName === 'VIDEO' || el.tagName === 'AUDIO')) {{
            report(el.currentSrc || el.src, true);
            if (el.querySelectorAll) {{
              el.querySelectorAll('source[src]').forEach((s) => report(s.src, true));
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
        (data.streamingData.formats || []).forEach((f) => f && f.url && report(f.url, true));
        (data.streamingData.adaptiveFormats || []).forEach((f) => f && f.url && report(f.url, true));
      }}
      if (data.captions && data.captions.playerCaptionsTracklistRenderer) {{
        (data.captions.playerCaptionsTracklistRenderer.captionTracks || []).forEach((c) => c && c.baseUrl && report(c.baseUrl, true));
      }}
    }} catch (_) {{}}
  }}
  function scanDom(includeLinks) {{
    if (IS_CHALLENGE_PAGE) return;
    document.querySelectorAll('video, audio, source, track').forEach((el) => {{
      report(el.currentSrc || el.src || el.href, true);
    }});
    if (includeLinks) {{
      document.querySelectorAll('a[href]').forEach((el) => {{
        report(el.href, false);
      }});
    }}
    document.querySelectorAll('iframe[src]').forEach((fr) => {{
      try {{
        const abs = new URL(fr.src, location.href).toString();
        const low = abs.toLowerCase();
        if (/^https?:\/\//i.test(abs) && !low.includes('cloudflare.com') && !low.includes('/cdn-cgi/') && !low.includes('recaptcha') && !low.includes('hcaptcha') && !seenFrames.has(abs)) {{
          seenFrames.add(abs);
          origFetchRef(ENDPOINT + encodeURIComponent(abs) + '&frame=1').catch(() => {{}});
        }}
      }} catch (_) {{}}
    }});
    try {{
      const entries = performance.getEntriesByType('resource');
      entries.forEach((entry) => report(entry.name, false));
    }} catch (_) {{}}
    scanPlayerData(window.ytInitialPlayerResponse);
  }}
  let onCountChange = null;
  function syncFromBridge() {{
    origFetchRef(LIST_ENDPOINT)
      .then((r) => r.ok ? r.json() : [])
      .then((items) => {{
        if (Array.isArray(items)) {{
          items.forEach((it) => it && it.url && addCapturedItem(it.url, true));
          if (onCountChange) onCountChange();
        }}
      }})
      .catch(() => {{}});
  }}
  let lastHref = location.href;
  function handleSpaNav() {{
    if (location.href === lastHref) return;
    lastHref = location.href;
    seen.clear();
    captured.length = 0;
    if (window === window.top) origFetchRef(CLEAR_ENDPOINT).catch(() => {{}});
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
      </style>
      <div class="wrap">
        <div class="drawer" id="d"></div>
        <div class="nav-bar" id="nav">
          <button id="b" title="Back">←</button>
          <button id="f" title="Forward">→</button>
          <button id="r" title="Reload">↻</button>
          <input id="u" type="text" placeholder="Search Google or type URL..." />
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
    function triggerDownload(item, btn) {{
      let target = DL_ENDPOINT + encodeURIComponent(item.url) + hdrQuery();
      if (item.filename) target += '&name=' + encodeURIComponent(item.filename);
      btn.textContent = 'Queuing...';
      origFetchRef(target).then((r) => {{
        if (r.ok || r.status === 204) {{
          btn.textContent = 'Queued ✓';
        }} else {{
          btn.textContent = 'Retry';
        }}
      }}).catch(() => {{
        btn.textContent = 'Retry';
      }});
    }}
    function renderDrawer() {{
      if (!captured.length) {{
        d.innerHTML = '<div style="color:#a3a3a3;font-size:12px;padding:8px;">Play a video or open a file/subtitle link to capture it here.</div>';
        return;
      }}
      d.innerHTML = '';
      captured.slice(0, 40).forEach((item) => {{
        const row = document.createElement('div');
        row.className = 'row';
        const lbl = document.createElement('span');
        lbl.textContent = item.label;
        const btn = document.createElement('button');
        btn.className = 'dl';
        btn.textContent = 'Download';
        btn.onclick = () => triggerDownload(item, btn);
        row.appendChild(lbl);
        row.appendChild(btn);
        d.appendChild(row);
      }});
    }}
    let lastCount = -1;
    onCountChange = () => {{
      if (captured.length !== lastCount) {{
        lastCount = captured.length;
        m.textContent = '⬇ ' + captured.length;
        if (captured.length > 0) m.classList.add('has');
        else m.classList.remove('has');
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
    }}, 3000);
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
          if (n.nodeType === 1 && /^(VIDEO|AUDIO|SOURCE|TRACK|IFRAME)$/.test(n.tagName)) {{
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
    let target = resolve_search_or_url(&url, "https://www.google.com/search?q=");
    let parsed = validate_download_url(&target).map_err(|e| e.to_string())?;
    let shields = shields_enabled.unwrap_or(true);
    let incognito = private_mode.unwrap_or(false);

    #[cfg(mobile)]
    {
        let _ = (incognito, bounds);
        state
            .mobile_shields
            .store(shields, std::sync::atomic::Ordering::Relaxed);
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
        use std::sync::atomic::{AtomicBool, Ordering};
        static LAST_SHIELDS: AtomicBool = AtomicBool::new(true);
        static LAST_INCOGNITO: AtomicBool = AtomicBool::new(false);

        let b = bounds.unwrap_or(BrowserBounds {
            x: 16.0,
            y: 160.0,
            width: 1080.0,
            height: 540.0,
        });
        let w = b.width.max(120.0);
        let h = b.height.max(120.0);

        if let Some(wv) = app.get_webview("adm-browser") {
            let same_mode = LAST_SHIELDS.load(Ordering::Relaxed) == shields
                && LAST_INCOGNITO.load(Ordering::Relaxed) == incognito;
            if same_mode {
                let _ = wv.set_position(tauri::LogicalPosition::new(b.x, b.y));
                let _ = wv.set_size(tauri::LogicalSize::new(w, h));
                let _ = wv.show();
                let _ = wv.navigate(parsed);
                return Ok(());
            }
            let _ = wv.close();
        }
        LAST_SHIELDS.store(shields, Ordering::Relaxed);
        LAST_INCOGNITO.store(incognito, Ordering::Relaxed);

        let Some(main_win) = app.get_window("main") else {
            return Err("Main window is unavailable".into());
        };

        let port = state.capture_port;
        let token = state.capture_token.clone();
        let init_js = build_browser_init_js(port, &token, shields, None);

        let app_nav = app.clone();
        let torrents = Arc::clone(&state.torrents);
        let engine_nav = Arc::clone(&state.engine);
        let def_dest_nav = state.default_dest.clone();
        let builder =
            tauri::webview::WebviewBuilder::new("adm-browser", tauri::WebviewUrl::External(parsed))
                .incognito(incognito)
                .initialization_script_for_all_frames(&init_js)
                .on_navigation(move |nav_url| {
                    let s = nav_url.as_str();
                    if s.starts_with("magnet:?") {
                        let t = Arc::clone(&torrents);
                        let eng = Arc::clone(&engine_nav);
                        let def_d = def_dest_nav.clone();
                        let u = s.to_string();
                        let a = app_nav.clone();
                        tauri::async_runtime::spawn(async move {
                            let dest = eng
                                .storage
                                .get_settings(&def_d)
                                .await
                                .map(|st| st.default_destination)
                                .unwrap_or(def_d);
                            match t.add_torrent_to_dir(&u, Some(&dest)).await {
                                Ok(tp) => {
                                    let _ = eng
                                        .storage
                                        .upsert_saved_torrent(&SavedTorrent {
                                            info_hash: tp.info_hash,
                                            source: u.clone(),
                                            name: tp.name,
                                            destination: dest,
                                            status: tp.status,
                                        })
                                        .await;
                                    let _ = a.emit("browser-magnet-captured", u);
                                }
                                Err(e) => {
                                    let _ = a.emit("torrent-error", e.to_string());
                                }
                            }
                        });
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
            "close" => wv.hide().map_err(|e| e.to_string()),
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
async fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<(), String> {
    let dest_path = Path::new(&settings.default_destination);
    // Try to create the directory if it doesn't exist
    if !dest_path.exists() {
        std::fs::create_dir_all(dest_path).map_err(|e| {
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(target_os = "android")]
            init_android_tls_verifier();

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
            // Resume queued/paused downloads on startup so interrupted transfers
            // continue instead of staying stuck after an app restart.
            let app_handle_resume = app.handle().clone();
            let engine_resume = Arc::clone(&engine);
            tauri::async_runtime::spawn(async move {
                if let Ok(list) = engine_resume.storage.list_downloads().await {
                    for d in list {
                        if d.status == DownloadStatus::Queued {
                            let eng = Arc::clone(&engine_resume);
                            let ah = app_handle_resume.clone();
                            let id = d.id.clone();
                            tokio::spawn(async move {
                                spawn_download_task(ah, eng, id);
                            });
                        }
                    }
                }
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
                    for t in saved {
                        if t.status.eq_ignore_ascii_case("paused") {
                            continue;
                        }
                        let tr = Arc::clone(&torrents_restore);
                        tokio::spawn(async move {
                            let _ = tr.add_torrent_to_dir(&t.source, Some(&t.destination)).await;
                        });
                    }
                }
            });

            let capture_token = uuid::Uuid::new_v4().to_string();
            let capture_port = tauri::async_runtime::block_on(start_capture_bridge(
                app.handle().clone(),
                capture_token.clone(),
            ));

            if cfg!(target_os = "android") {
                let bridge_info = serde_json::json!({
                    "port": capture_port,
                    "token": capture_token,
                });
                let _ = std::fs::write(
                    data_dir.join("adm_capture_bridge.json"),
                    bridge_info.to_string(),
                );
                let engine_notify = Arc::clone(&engine);
                let torrents_notify = Arc::clone(&torrents);
                let notify_path = data_dir.join("adm_notify_status.json");
                let notify_tmp = data_dir.join("adm_notify_status.json.tmp");
                let mediastore_queue_path = data_dir.join("adm_mediastore_queue.txt");
                tauri::async_runtime::spawn(async move {
                    let mut known_completed = std::collections::HashSet::<String>::new();
                    let mut seeded_completed = false;
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                        let mut active = 0usize;
                        let mut total_speed: u64 = 0;
                        let mut sum_pct: f64 = 0.0;
                        let mut pct_count: usize = 0;
                        let mut first_name = String::new();
                        let mut newly_completed_paths = Vec::<String>::new();
                        if let Ok(dls) = engine_notify.storage.list_downloads().await {
                            for d in dls {
                                if d.status == DownloadStatus::Completed {
                                    if !seeded_completed {
                                        known_completed.insert(d.id.clone());
                                    } else if known_completed.insert(d.id.clone()) {
                                        newly_completed_paths.push(d.destination.clone());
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
                                for p in newly_completed_paths {
                                    let _ = f.write_all(format!("{p}\n").as_bytes()).await;
                                }
                            }
                        }
                        if let Ok(ts) = torrents_notify.list_torrents().await {
                            for t in ts {
                                let s = t.status.to_ascii_lowercase();
                                if s == "live"
                                    || s == "downloading"
                                    || s == "initializing"
                                    || s == "queued"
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
                            } else {
                                format!("{avg_pct}% • {speed_mb:.2} MB/s")
                            }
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

            app.manage(AppState {
                engine,
                torrents,
                default_dest,
                capture_port,
                capture_token,
                adm_home_url: std::sync::Mutex::new(None),
                mobile_shields: std::sync::atomic::AtomicBool::new(true),
                pending_torrents: Arc::new(tokio::sync::Mutex::new(Vec::new())),
                pending_next_id: std::sync::atomic::AtomicUsize::new(PENDING_TORRENT_ID_START),
            });
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if !matches!(
                payload.event(),
                tauri::webview::PageLoadEvent::Started | tauri::webview::PageLoadEvent::Finished
            ) {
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
            let shields = state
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
                shields,
                Some(&home_url),
            );
            let _ = webview.eval(&js);
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                let _ = app.emit("browser-navigated", url.to_string());
            }
        })
        .invoke_handler(tauri::generate_handler![
            create_download,
            pause_download,
            resume_download,
            cancel_download,
            list_downloads,
            delete_download,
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
            add_torrent,
            list_torrents,
            pause_torrent,
            resume_torrent,
            delete_torrent,
            list_torrent_files,
            set_torrent_selected_files,
            get_torrent_details,
            get_settings,
            save_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
