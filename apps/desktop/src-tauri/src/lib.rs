use download_engine::DownloadEngine;
#[cfg(target_os = "android")]
use futures_util::StreamExt;

use media_engine::{
    analyze_media_url, download_and_mux_with_ffmpeg, download_hls_to_file, extract_browse_result,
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

struct AppState {
    engine: Arc<DownloadEngine>,
    torrents: Arc<TorrentEngine>,
    default_dest: String,
    capture_port: u16,
    capture_token: String,
    adm_home_url: std::sync::Mutex<Option<String>>,
    mobile_shields: std::sync::atomic::AtomicBool,
    pending_torrents: Arc<tokio::sync::Mutex<Vec<(String, String)>>>,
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
    let _ = state.engine.cancel_download(&id).await;
    state
        .engine
        .storage
        .delete_download(&id)
        .await
        .map_err(|e| e.to_string())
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

    let job = DownloadProgress {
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
    let app_bg = app.clone();
    #[cfg(target_os = "android")]
    let engine = state.engine.clone();
    let job_for_spawn = job.clone();
    let video_url_spawn = video_url.clone();
    let dest_spawn = dest.clone();
    tauri::async_runtime::spawn(async move {
        #[cfg(target_os = "android")]
        {
            let client = engine.network_client().await;
            // Android: download directly without FFmpeg muxing
            let result = async {
                // Check if it's an HLS stream
                let low = video_url_spawn.to_lowercase();
                if low.contains(".m3u8") || low.contains("mpegurl") {
                    return download_hls_to_file(
                        &client,
                        &video_url_spawn,
                        &dest_spawn,
                        |bytes, done, total| {
                            let mut j = job_for_spawn.clone();
                            j.downloaded_bytes = bytes;
                            j.percentage = Some((done as f64 / total.max(1) as f64) * 100.0);
                            let _ = app_bg.emit("download-progress", j);
                        },
                    )
                    .await;
                }
                // Direct file download
                let resp = client
                    .get_range_with_headers(&video_url_spawn, None, None)
                    .await
                    .map_err(|e| media_engine::MediaError::Ffmpeg(e.to_string()))?;
                if !resp.status().is_success() {
                    return Err(media_engine::MediaError::Ffmpeg(format!(
                        "HTTP {}",
                        resp.status()
                    )));
                }
                let mut file = tokio::fs::File::create(&dest_spawn)
                    .await
                    .map_err(|e| media_engine::MediaError::Io(e))?;
                use tokio::io::AsyncWriteExt;
                let mut stream = resp.bytes_stream();
                let mut total: u64 = 0;
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(bytes) => {
                            file.write_all(&bytes)
                                .await
                                .map_err(|e| media_engine::MediaError::Io(e))?;
                            total += bytes.len() as u64;
                            let mut j = job_for_spawn.clone();
                            j.downloaded_bytes = total;
                            j.total_bytes = Some(total);
                            j.percentage = Some(100.0);
                            let _ = app_bg.emit("download-progress", j);
                        }
                        Err(e) => {
                            return Err(media_engine::MediaError::Ffmpeg(e.to_string()));
                        }
                    }
                }
                file.flush()
                    .await
                    .map_err(|e| media_engine::MediaError::Io(e))?;
                Ok(total)
            };
            match result.await {
                Ok(total_bytes) => {
                    let mut j = job_for_spawn.clone();
                    j.total_bytes = Some(total_bytes);
                    j.downloaded_bytes = total_bytes;
                    j.percentage = Some(100.0);
                    j.status = DownloadStatus::Completed;
                    let _ = storage.upsert_download(&j).await;
                    let _ = app_bg.emit("download-progress", j);
                }
                Err(e) => {
                    let mut j = job_for_spawn.clone();
                    j.status = DownloadStatus::Failed;
                    j.error = Some(e.to_string());
                    let _ = storage.upsert_download(&j).await;
                    let _ = app_bg.emit("download-progress", j);
                }
            }
        }

        #[cfg(not(target_os = "android"))]
        {
            let audio_url_spawn = audio_url.clone();
            let protection_status_spawn = protection_status;
            match download_and_mux_with_ffmpeg(
                &video_url_spawn,
                audio_url_spawn.as_deref(),
                &dest_spawn,
                protection_status_spawn,
            )
            .await
            {
                Ok(()) => {
                    if let Ok(meta) = tokio::fs::metadata(&dest_spawn).await {
                        let mut j = job_for_spawn.clone();
                        j.total_bytes = Some(meta.len());
                        j.downloaded_bytes = meta.len();
                        j.percentage = Some(100.0);
                        j.status = DownloadStatus::Completed;
                        let _ = storage.upsert_download(&j).await;
                        let _ = app_bg.emit("download-progress", j);
                    }
                }
                Err(e) => {
                    let mut j = job_for_spawn.clone();
                    j.status = DownloadStatus::Failed;
                    j.error = Some(e.to_string());
                    let _ = storage.upsert_download(&j).await;
                    let _ = app_bg.emit("download-progress", j);
                }
            }
        }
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
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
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
    // Magnet URLs are not searchable - return empty result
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
    let src_bg = source.clone();
    let dest_bg = dest.clone();
    let app_bg = app.clone();

    tauri::async_runtime::spawn(async move {
        match torrents.add_torrent_to_dir(&src_bg, Some(&dest_bg)).await {
            Ok(progress) => {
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
                let _ = app_bg.emit("torrent-error", e.to_string());
            }
        }
    });

    Ok(TorrentProgress {
        id: 0,
        name: "Fetching torrent metadata...".into(),
        info_hash: String::new(),
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bytes_per_second: 0,
        percentage: 0.0,
        status: "initializing".into(),
        error: None,
    })
}

#[tauri::command]
async fn list_torrents(state: State<'_, AppState>) -> Result<Vec<TorrentProgress>, String> {
    let mut list = state
        .torrents
        .list_torrents()
        .await
        .map_err(|e| e.to_string())?;
    let pending = state.pending_torrents.lock().await;
    for (_, name) in pending.iter() {
        list.insert(
            0,
            TorrentProgress {
                id: 0,
                name: name.clone(),
                info_hash: String::new(),
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bytes_per_second: 0,
                percentage: 0.0,
                status: "initializing".into(),
                error: None,
            },
        );
    }
    Ok(list)
}

#[tauri::command]
async fn pause_torrent(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    state
        .torrents
        .pause_torrent(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resume_torrent(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    state
        .torrents
        .resume_torrent(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_torrent(
    state: State<'_, AppState>,
    id: usize,
    delete_files: bool,
) -> Result<(), String> {
    if let Ok(list) = state.torrents.list_torrents().await {
        if let Some(item) = list.into_iter().find(|t| t.id == id) {
            let _ = state
                .engine
                .storage
                .delete_saved_torrent(&item.info_hash)
                .await;
        }
    }
    state
        .torrents
        .delete_torrent(id, delete_files)
        .await
        .map_err(|e| e.to_string())
}

async fn push_captured_item(
    captured_items: &tokio::sync::Mutex<Vec<ScannedLink>>,
    app: &AppHandle,
    item: ScannedLink,
) {
    {
        let mut guard = captured_items.lock().await;
        if !guard.iter().any(|x| x.url == item.url) {
            guard.insert(0, item.clone());
            if guard.len() > 80 {
                guard.truncate(80);
            }
        }
    }
    let _ = app.emit("browser-media-captured", item);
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
                let mut buf = [0u8; 8192];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("");
                if let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{path}")) {
                    let mut req_token = None;
                    let mut captured_url = None;
                    let mut custom_name = None;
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
                        } else if k == "blocked" && v == "1" {
                            blocked_flag = true;
                        } else if k == "dl" && v == "1" {
                            dl_flag = true;
                        } else if k == "frame" && v == "1" {
                            frame_flag = true;
                        }
                    }
                    if req_token.as_deref() == Some(token.as_str()) {
                        if parsed.path() == "/list" {
                            let list = items.lock().await.clone();
                            let body = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{port}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = socket.write_all(resp.as_bytes()).await;
                            return;
                        }
                        if parsed.path() == "/clear" {
                            items.lock().await.clear();
                            let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
                            let _ = socket.write_all(resp.as_bytes()).await;
                            return;
                        }
                        if blocked_flag {
                            let _ = app.emit("browser-shield-blocked", 1u32);
                        } else if let Some(target) = captured_url {
                            let is_magnet = target.to_lowercase().starts_with("magnet:?");
                            if is_magnet || validate_download_url(&target).is_ok() {
                                let kind = media_engine::classify_url(&target, None);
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
                                            {
                                                let mut pending =
                                                    state.pending_torrents.lock().await;
                                                if !pending.iter().any(|(u, _)| u == &url_dl) {
                                                    pending.push((url_dl.clone(), display));
                                                }
                                            }
                                            let res = state
                                                .torrents
                                                .add_torrent_to_dir(
                                                    &url_dl,
                                                    Some(&settings.default_destination),
                                                )
                                                .await;
                                            {
                                                let mut pending =
                                                    state.pending_torrents.lock().await;
                                                pending.retain(|(u, _)| u != &url_dl);
                                            }
                                            match res {
                                                Ok(progress) => {
                                                    let _ = state
                                                        .engine
                                                        .storage
                                                        .upsert_saved_torrent(&SavedTorrent {
                                                            info_hash: progress.info_hash,
                                                            source: url_dl.clone(),
                                                            name: progress.name,
                                                            destination: settings
                                                                .default_destination,
                                                            status: progress.status,
                                                        })
                                                        .await;
                                                    let _ = app_dl
                                                        .emit("browser-magnet-captured", url_dl);
                                                }
                                                Err(e) => {
                                                    let _ =
                                                        app_dl.emit("torrent-error", e.to_string());
                                                }
                                            }
                                            return;
                                        }
                                        if kind == MediaKind::Hls || low.contains(".m3u8") {
                                            let base_name = name_dl.unwrap_or_else(|| {
                                                format!(
                                                    "video_{}.ts",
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
                                            let _ =
                                                state.engine.storage.upsert_download(&job).await;
                                            let _ = app_dl.emit("download-progress", job.clone());
                                            let client = state.engine.network_client().await;
                                            let app_prog = app_dl.clone();
                                            let storage_prog = state.engine.storage.clone();
                                            let mut last_emit = std::time::Instant::now();
                                            let start_time = std::time::Instant::now();
                                            let res = download_hls_to_file(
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
                                            .await;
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
                                        state.engine.set_global_speed_limit(
                                            settings.global_speed_limit_bps,
                                        );
                                        let req = DownloadRequest {
                                            url: url_dl,
                                            filename: name_dl,
                                            destination: None,
                                            connections: None,
                                            priority: None,
                                            headers: None,
                                        };
                                        if let Ok(job) = state
                                            .engine
                                            .create_job(
                                                req,
                                                &settings.default_destination,
                                                settings.default_connections,
                                            )
                                            .await
                                        {
                                            spawn_download_task(
                                                app_dl.clone(),
                                                Arc::clone(&state.engine),
                                                job.id,
                                            );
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
                                                if found.kind == MediaKind::Torrent {
                                                    continue;
                                                }
                                                push_captured_item(&items_fr, &app_fr, found).await;
                                            }
                                        }
                                    });
                                } else if kind != MediaKind::Torrent {
                                    push_captured_item(
                                        &items,
                                        &app,
                                        ScannedLink { url: target, kind },
                                    )
                                    .await;
                                }
                            }
                        }
                    }
                    // Invalid or missing token: return 401 instead of 204
                    let resp = "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nContent-Length: 12\r\nConnection: close\r\n\r\nUnauthorized";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                }
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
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
    let home_json = serde_json::to_string(&home_url).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(function() {{
  if (window.__admInitDone) return;
  window.__admInitDone = true;
  if ({port} === 0) return; // capture bridge failed to bind
  const ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&url=";
  const LIST_ENDPOINT = "http://127.0.0.1:{port}/list?token={token}";
  const DL_ENDPOINT = "http://127.0.0.1:{port}/capture?token={token}&dl=1&url=";
  const CLEAR_ENDPOINT = "http://127.0.0.1:{port}/clear?token={token}";
  const SHIELD_PING = "http://127.0.0.1:{port}/capture?token={token}&blocked=1";
  const SHIELDS = {shields};
  const HOME_URL = {home_json};
  const AD_HOSTS = ["doubleclick.net","googlesyndication.com","googleadservices.com","google-analytics.com","adnxs.com","criteo.com","taboola.com","outbrain.com","popads.net","popcash.net","propellerads.com","amazon-adsystem.com","scorecardresearch.com","moatads.com"];
  function isAd(u) {{
    try {{
      const h = new URL(u, location.href).hostname.toLowerCase();
      return AD_HOSTS.some((d) => h === d || h.endsWith("." + d));
    }} catch (_) {{ return false; }}
  }}
  const IS_CHALLENGE_PAGE = /cloudflare\.com$/i.test(location.hostname) || location.pathname.startsWith('/cdn-cgi/');
  if (SHIELDS && !IS_CHALLENGE_PAGE) {{
    window.open = function() {{
      fetch(SHIELD_PING).catch(() => {{}});
      return null;
    }};
  }}
  const seen = new Set();
  const seenFrames = new Set();
  const captured = [];
  const MEDIA_RE = /\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v|mp3|m4a|aac|flac|wav|ogg|opus|vtt|srt|ass|ssa|sub|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\.gz|iso|exe|msi|apk|ts|m4s|fmp4|dat|bin|blob|stream|segment|m4b|m4r|spx|amr|wma|ra|3gp|3g2|ogv|ogx|drc|mng|fli|flv|vob|ogm|rm|rmvb|asf|divx|xvid|m2ts|m2t|mts|wtv|dvr-ms|nsv|f4v|f4p|f4a|f4b|mod|tod|webp|avif|heic|heif|jpg|jpeg|png|gif|bmp|svg|ico|tif|tiff)(\?|$)/i;
  function isMediaUrl(abs) {{
    if (abs.toLowerCase().startsWith('magnet:?')) return true;
    if (MEDIA_RE.test(abs)) return true;
    const low = abs.toLowerCase();
    return low.includes('/videoplayback') || low.includes('/api/timedtext') || low.includes('mime=video') || low.includes('mime%3dvideo') || low.includes('mime=audio') || low.includes('mime%3daudio') || low.includes('.m3u8') || low.includes('.mpd') || low.includes('/manifest') || low.includes('/playback') || low.includes('/stream') || low.includes('/media/') || low.includes('/download') || low.includes('/get?') || low.includes('/file?');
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
        const isAud = mime.startsWith('audio/');
        const ext = mime.includes('webm') ? 'webm' : (isAud ? 'm4a' : 'mp4');
        const key = 'yt:' + (itag || mime) + ':' + u.pathname;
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
  function addCapturedItem(abs) {{
    if (!isMediaUrl(abs)) return;
    const info = normalizeAndDescribe(abs);
    // Dedup by URL only (not key) so different quality variants of same video are captured
    if (seen.has(info.url)) return;
    seen.add(info.url);
    captured.unshift(info);
    // Auto-show the pill notification
    const m = document.getElementById('m');
    if (m) {{
      m.textContent = '⬇ ' + captured.length;
      m.classList.add('has');
    }}
    return info;
  }}
  function report(u) {{
    try {{
      if (!u || typeof u !== 'string') return;
      const abs = u.toLowerCase().startsWith('magnet:?') ? u : new URL(u, location.href).toString();
      if (!/^(https?:\/\/|magnet:\?)/i.test(abs)) return;
      const info = addCapturedItem(abs);
      if (info) {{
        fetch(ENDPOINT + encodeURIComponent(info.url)).catch(() => {{}});
      }}
    }} catch (_) {{}}
  }}
  // Hook SPA navigation to capture new page URLs and clear old captures
  const origPushState = history.pushState;
  const origReplaceState = history.replaceState;
  history.pushState = function(...args) {{
    origPushState.apply(this, arguments);
    setTimeout(() => {{
      // Clear old captures on navigation
      captured.length = 0;
      seen.clear();
      fetch(LIST_ENDPOINT).then(() => {{}}).catch(() => {{}});
      // Report the new URL
      report(location.href);
    }}, 100);
    return origPushState.result;
  }};
  history.replaceState = function(...args) {{
    origReplaceState.apply(this, arguments);
    report(location.href);
  }};
  window.addEventListener('popstate', () => {{
    captured.length = 0;
    seen.clear();
    report(location.href);
  }});
  // Hook media element play events to capture when user plays video/audio
  const origPlay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function() {{
    const p = origPlay.apply(this, arguments);
    if (this.currentSrc || this.src) {{
      report(this.currentSrc || this.src);
    }}
    return p;
  }};
  if (!IS_CHALLENGE_PAGE) {{
    const origFetch = window.fetch;
    window.fetch = function(input, init) {{
      const u = typeof input === 'string' ? input : input?.url;
      if (SHIELDS && u && isAd(u) && !u.startsWith("http://127.0.0.1:{port}")) {{
        fetch(SHIELD_PING).catch(() => {{}});
        return Promise.reject(new Error("Blocked by ADM Shields"));
      }}
      report(u);
      return origFetch.apply(this, arguments);
    }};
    const origOpen = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function(method, u) {{
      if (SHIELDS && u && isAd(u)) {{
        fetch(SHIELD_PING).catch(() => {{}});
        throw new Error("Blocked by ADM Shields");
      }}
      report(u);
      return origOpen.apply(this, arguments);
    }};
    try {{
      if (performance.setResourceTimingBufferSize) performance.setResourceTimingBufferSize(2000);
      const po = new PerformanceObserver((list) => {{
        list.getEntries().forEach((entry) => report(entry.name));
      }});
      po.observe({{ type: 'resource', buffered: true }});
    }} catch (_) {{}}
    try {{
      const origJson = Response.prototype.json;
      Response.prototype.json = function() {{
        return origJson.apply(this, arguments).then((data) => {{
          scanPlayerData(data);
          return data;
        }});
      }};
    }} catch (_) {{}}
    try {{
      const origText = Response.prototype.text;
      Response.prototype.text = function() {{
        return origText.apply(this, arguments).then((text) => {{
          try {{
            const data = JSON.parse(text);
            scanPlayerData(data);
          }} catch (_) {{}}
          return text;
        }});
      }};
    }} catch (_) {{}}
    try {{
      const origCreateObjectURL = URL.createObjectURL;
      URL.createObjectURL = function(obj) {{
        const url = origCreateObjectURL.apply(this, arguments);
        if (obj && obj instanceof MediaSource) {{
          report(url);
        }}
        return url;
      }};
    }} catch (_) {{}}
    try {{
      const origAddSourceBuffer = MediaSource.prototype.addSourceBuffer;
      MediaSource.prototype.addSourceBuffer = function(type) {{
        const sb = origAddSourceBuffer.apply(this, arguments);
        const origAppendBuffer = sb.appendBuffer;
        sb.appendBuffer = function(data) {{
          report(this.src || this.url || '');
          return origAppendBuffer.apply(this, arguments);
        }};
        return sb;
      }};
    }} catch (_) {{}}
    // Intercept magnet: link clicks to prevent navigation and send to ADM
    document.addEventListener('click', (e) => {{
      const link = e.target.closest('a[href]');
      if (link && link.href.toLowerCase().startsWith('magnet:?')) {{
        e.preventDefault();
        e.stopPropagation();
        fetch(ENDPOINT + encodeURIComponent(link.href)).catch(() => {{}});
      }}
    }});
  }}
  function scanPlayerData(data) {{
    try {{
      if (!data || typeof data !== 'object') return;
      if (data.streamingData) {{
        (data.streamingData.formats || []).forEach((f) => f && f.url && report(f.url));
        (data.streamingData.adaptiveFormats || []).forEach((f) => f && f.url && report(f.url));
      }}
      if (data.captions && data.captions.playerCaptionsTracklistRenderer) {{
        (data.captions.playerCaptionsTracklistRenderer.captionTracks || []).forEach((c) => c && c.baseUrl && report(c.baseUrl));
      }}
    }} catch (_) {{}}
  }}
  function scanDom(includeLinks) {{
    if (IS_CHALLENGE_PAGE) return;
    const sel = includeLinks ? 'video, audio, source, track, a, iframe, embed, object, link[rel="preload"], link[rel="stylesheet"], link[rel="manifest"]' : 'video, audio, source, track, iframe, embed, object, link[rel="preload"]';
    document.querySelectorAll(sel).forEach((el) => {{
      const src = el.currentSrc || el.src || el.href;
      if (src) report(src);
    }});
    document.querySelectorAll('iframe[src]').forEach((fr) => {{
      try {{
        const abs = new URL(fr.src, location.href).toString();
        const low = abs.toLowerCase();
        if (/^https?:\/\//i.test(abs) && !low.includes('cloudflare.com') && !low.includes('/cdn-cgi/') && !low.includes('recaptcha') && !low.includes('hcaptcha') && !seenFrames.has(abs)) {{
          seenFrames.add(abs);
          fetch(ENDPOINT + encodeURIComponent(abs) + '&frame=1').catch(() => {{}});
        }}
      }} catch (_) {{}}
    }});
    try {{
      const entries = performance.getEntriesByType('resource');
      entries.forEach((entry) => report(entry.name));
      if (entries.length > 150 && performance.clearResourceTimings) {{
        performance.clearResourceTimings();
      }}
    }} catch (_) {{}}
    scanPlayerData(window.ytInitialPlayerResponse);
  }}
  function syncFromBridge() {{
    fetch(LIST_ENDPOINT)
      .then((r) => r.ok ? r.json() : [])
      .then((items) => {{
        if (Array.isArray(items)) {{
          items.forEach((it) => it && it.url && addCapturedItem(it.url));
        }}
      }})
      .catch(() => {{}});
  }}
  function mountBar() {{
    if (window !== window.top) return;
    if (window.__admBarMounted || !document.documentElement) return;
    window.__admBarMounted = true;
    if (HOME_URL && !document.getElementById('__adm-status-spacer')) {{
      const sb = document.createElement('div');
      sb.id = '__adm-status-spacer';
      sb.style.cssText = 'position:fixed;top:0;left:0;right:0;height:34px;background:#0a0a0a;z-index:2147483646;pointer-events:none;';
      document.documentElement.appendChild(sb);
      document.documentElement.style.paddingTop = '34px';
    }}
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
      let target = DL_ENDPOINT + encodeURIComponent(item.url);
      if (item.filename) target += '&name=' + encodeURIComponent(item.filename);
      btn.textContent = 'Queuing...';
      fetch(target).then((r) => {{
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
      if (document.activeElement !== shadow.activeElement) u.value = location.href;
      if (captured.length !== lastCount) {{
        lastCount = captured.length;
        m.textContent = '⬇ ' + captured.length;
        if (captured.length > 0) m.classList.add('has');
        if (d.classList.contains('open')) renderDrawer();
      }}
    }}, 2500);
    document.documentElement.appendChild(host);
  }}
  let mutTimer = null;
  function scheduleScan() {{
    if (mutTimer) return;
    mutTimer = setTimeout(() => {{
      mutTimer = null;
      if (window.requestIdleCallback) {{
        requestIdleCallback(() => scanDom(false), {{ timeout: 800 }});
      }} else {{
        scanDom(false);
      }}
    }}, 1500);
  }}
  if (document.readyState === 'loading') {{
    window.addEventListener('DOMContentLoaded', () => {{ mountBar(); scanDom(true); }});
  }} else {{
    mountBar();
    scanDom(true);
  }}
  new MutationObserver(scheduleScan).observe(document.documentElement || document, {{ childList: true, subtree: true }});
}})();"#,
    )
}

#[tauri::command]
async fn open_live_browser(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    shields_enabled: Option<bool>,
    private_mode: Option<bool>,
) -> Result<(), String> {
    let target = resolve_search_or_url(&url, "https://www.google.com/search?q=");

    // Handle magnet: links before HTTP validation
    if target.to_lowercase().starts_with("magnet:?") {
        let torrents = Arc::clone(&state.torrents);
        let app_bg = app.clone();
        let u = target.clone();
        tauri::async_runtime::spawn(async move {
            let _ = torrents.add_torrent(&u).await;
            let _ = app_bg.emit("browser-magnet-captured", u);
        });
        return Ok(());
    }

    let parsed = validate_download_url(&target).map_err(|e| e.to_string())?;
    let shields = shields_enabled.unwrap_or(true);
    let incognito = private_mode.unwrap_or(false);

    #[cfg(mobile)]
    {
        let _ = incognito;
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
        if let Some(win) = app.get_webview_window("adm-browser") {
            let _ = win.navigate(parsed.clone());
            let _ = win.set_focus();
            // Re-inject init JS with updated shields setting
            let port = state.capture_port;
            let token = state.capture_token.clone();
            let init_js = build_browser_init_js(port, &token, shields, None);
            let _ = win.eval(&init_js);
            let _ = app.emit("browser-navigated", parsed.to_string());
            return Ok(());
        }

        let port = state.capture_port;
        let token = state.capture_token.clone();
        let init_js = build_browser_init_js(port, &token, shields, None);

        let app_nav = app.clone();
        let torrents = Arc::clone(&state.torrents);
        tauri::WebviewWindowBuilder::new(&app, "adm-browser", tauri::WebviewUrl::External(parsed))
            .title(if incognito {
                "ADM Live Browser (Private)"
            } else {
                "ADM Live Browser"
            })
            .incognito(incognito)
            .inner_size(1160.0, 760.0)
            .initialization_script_for_all_frames(&init_js)
            .on_navigation(move |nav_url| {
                let s = nav_url.as_str();
                if s.starts_with("magnet:?") {
                    let t = Arc::clone(&torrents);
                    let u = s.to_string();
                    let a = app_nav.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = t.add_torrent(&u).await;
                        let _ = a.emit("browser-magnet-captured", u);
                    });
                    return false;
                }
                if s.starts_with("http://") || s.starts_with("https://") {
                    let _ = app_nav.emit("browser-navigated", s.to_string());
                }
                true
            })
            .build()
            .map_err(|e| e.to_string())?;

        Ok(())
    }
}

#[tauri::command]
async fn browser_control(app: AppHandle, action: String) -> Result<(), String> {
    #[cfg(mobile)]
    {
        let _ = (app, action);
        return Ok(());
    }
    #[cfg(not(mobile))]
    {
        let Some(win) = app.get_webview_window("adm-browser") else {
            return Err("Live browser window is not open".into());
        };
        match action.as_str() {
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
            "close" => win.close().map_err(|e| e.to_string()),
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
async fn add_history(state: State<'_, AppState>, url: String) -> Result<(), String> {
    state
        .engine
        .storage
        .add_history(&url)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_history(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .engine
        .storage
        .get_history()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<(), String> {
    state
        .engine
        .set_global_speed_limit(settings.global_speed_limit_bps);
    state
        .engine
        .set_max_concurrent(settings.max_concurrent_downloads)
        .await;
    state
        .engine
        .set_proxy(settings.proxy_url.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    state
        .torrents
        .set_output_dir(PathBuf::from(&settings.default_destination))
        .await;
    state
        .engine
        .storage
        .save_settings(&settings)
        .await
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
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
            let torrents = Arc::new(TorrentEngine::new(PathBuf::from(
                &settings.default_destination,
            )));
            let engine_restore = Arc::clone(&engine);
            let torrents_restore = Arc::clone(&torrents);
            tauri::async_runtime::spawn(async move {
                if let Ok(saved) = engine_restore.storage.list_saved_torrents().await {
                    for t in saved {
                        let _ = torrents_restore
                            .add_torrent_to_dir(&t.source, Some(&t.destination))
                            .await;
                    }
                }
            });

            let capture_token = uuid::Uuid::new_v4().to_string();
            let capture_port = tauri::async_runtime::block_on(start_capture_bridge(
                app.handle().clone(),
                capture_token.clone(),
            ));

            let engine_notify = Arc::clone(&engine);
            let torrents_notify = Arc::clone(&torrents);
            let notify_path = data_dir.join("adm_notify_status.json");
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    let mut active = 0usize;
                    let mut total_speed: u64 = 0;
                    let mut sum_pct: f64 = 0.0;
                    let mut pct_count: usize = 0;
                    let mut first_name = String::new();
                    if let Ok(dls) = engine_notify.storage.list_downloads().await {
                        for d in dls {
                            if matches!(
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
                    let _ = tokio::fs::write(&notify_path, payload.to_string()).await;
                }
            });

            app.manage(AppState {
                engine,
                torrents,
                default_dest,
                capture_port,
                capture_token,
                adm_home_url: std::sync::Mutex::new(None),
                mobile_shields: std::sync::atomic::AtomicBool::new(true),
                pending_torrents: Arc::new(tokio::sync::Mutex::new(Vec::new())),
            });
            Ok(())
        })
        .on_page_load(|webview, payload| {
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
            let _ = app.emit("browser-navigated", url.to_string());
        })
        .invoke_handler(tauri::generate_handler![
            create_download,
            pause_download,
            resume_download,
            cancel_download,
            list_downloads,
            delete_download,
            analyze_media,
            download_media,
            scan_page_media,
            search_or_browse,
            open_live_browser,
            browser_control,
            add_torrent,
            list_torrents,
            pause_torrent,
            resume_torrent,
            delete_torrent,
            get_settings,
            save_settings,
            add_history,
            get_history
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
