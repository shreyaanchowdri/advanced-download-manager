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
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();

    let db_path = std::env::var("ADM_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("adm-native.db"));
    let default_dest = std::env::var("ADM_DOWNLOAD_DIR")
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());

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

    loop {
        let msg = match read_native_message(&mut stdin) {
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
                };
                match engine.create_job(req, &default_dest, 8).await {
                    Ok(job) => {
                        let eng = Arc::clone(&engine);
                        let id = job.id.clone();
                        tokio::spawn(async move {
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
}
