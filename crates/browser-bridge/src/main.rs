use browser_bridge::{
    read_native_message, write_native_message, NativeMessageRequest, NativeMessageResponse,
};
use download_engine::DownloadEngine;
use shared_types::{DownloadPriority, DownloadRequest};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use storage::StorageRepository;

#[tokio::main]
async fn main() {
    let mut stdout = io::stdout().lock();

    let db_path = std::env::var("ADM_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("XDG_DATA_HOME"))
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
                .unwrap_or_else(std::env::temp_dir)
                .join("AdvancedDownloadManager")
                .join("adm.db")
        });
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let default_dest = std::env::var("ADM_DOWNLOAD_DIR").unwrap_or_else(|_| {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|h| PathBuf::from(h).join("Downloads"))
            .unwrap_or_else(std::env::temp_dir)
            .to_string_lossy()
            .to_string()
    });

    let repo = match StorageRepository::connect(&db_path).await {
        Ok(r) => r,
        Err(e) => {
            let _ = write_native_message(
                &mut stdout,
                &NativeMessageResponse {
                    ok: false,
                    message: format!("Storage init failed: {e}"),
                    download_id: None,
                },
            );
            return;
        }
    };
    let engine = match DownloadEngine::new(repo) {
        Ok(eng) => Arc::new(eng),
        Err(e) => {
            let _ = write_native_message(
                &mut stdout,
                &NativeMessageResponse {
                    ok: false,
                    message: format!("Engine init failed: {e}"),
                    download_id: None,
                },
            );
            return;
        }
    };

    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    tokio::task::spawn_blocking(move || {
        let mut stdin = io::stdin().lock();
        loop {
            let res = read_native_message(&mut stdin);
            let is_end = matches!(res, Ok(None) | Err(_));
            if tx.blocking_send(res).is_err() || is_end {
                break;
            }
        }
    });

    let mut active_downloads = tokio::task::JoinSet::new();
    while let Some(res) = rx.recv().await {
        let msg = match res {
            Ok(Some(m)) => m,
            Ok(None) => break,
            Err(e) => {
                let _ = write_native_message(
                    &mut stdout,
                    &NativeMessageResponse {
                        ok: false,
                        message: format!("Invalid native message: {e}"),
                        download_id: None,
                    },
                );
                break;
            }
        };
        let resp = match msg {
            NativeMessageRequest::Ping => NativeMessageResponse {
                ok: true,
                message: "ADM Native Host Ready".into(),
                download_id: None,
            },
            NativeMessageRequest::CreateDownload {
                url,
                filename,
                referrer,
            } => {
                let headers = referrer
                    .filter(|r| !r.trim().is_empty())
                    .map(|r| HashMap::from([("Referer".to_string(), r)]));
                let req = DownloadRequest {
                    url,
                    filename,
                    destination: None,
                    connections: Some(8),
                    priority: Some(DownloadPriority::Normal),
                    headers,
                    ..Default::default()
                };
                match engine.create_job(req, &default_dest, 8).await {
                    Ok(job) => {
                        let eng = Arc::clone(&engine);
                        let id = job.id.clone();
                        active_downloads.spawn(async move {
                            let _ = eng.run_download(&id, None).await;
                        });
                        NativeMessageResponse {
                            ok: true,
                            message: "Download started".into(),
                            download_id: Some(job.id),
                        }
                    }
                    Err(e) => NativeMessageResponse {
                        ok: false,
                        message: e.to_string(),
                        download_id: None,
                    },
                }
            }
        };
        if write_native_message(&mut stdout, &resp).is_err() {
            break;
        }
    }

    while active_downloads.join_next().await.is_some() {}
}
