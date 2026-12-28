use browser_bridge::{
    read_native_message, write_native_message, NativeMessageRequest, NativeMessageResponse,
};
use download_engine::DownloadEngine;
use shared_types::{DownloadPriority, DownloadRequest};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use storage::StorageRepository;
use tokio::sync::{mpsc, Mutex};

type DownloadHandles = Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>;

#[tokio::main]
async fn main() {
    let db_path = std::env::var("ADM_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("adm-native.db"));
    let default_dest = std::env::temp_dir().to_string_lossy().to_string();
    let active_downloads: DownloadHandles = Arc::new(Mutex::new(Vec::new()));

    // Channel between blocking stdin reader and async handler
    let (tx, mut rx) = mpsc::channel::<NativeMessageRequest>(16);

    // Spawn blocking stdin reader on a separate thread pool
    let stdin_reader = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut stdin = io::stdin().lock();
        let tx = tx;

        loop {
            match read_native_message(&mut stdin) {
                Ok(Some(msg)) => {
                    if tx.blocking_send(msg).is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => break,
            }
        }
        Ok(())
    });

    // Async handler runs on Tokio
    while let Some(msg) = rx.recv().await {
        let resp =
            handle_message_async(&msg, &db_path, &default_dest, Arc::clone(&active_downloads))
                .await;

        let mut stdout = io::stdout().lock();
        if write_native_message(&mut stdout, &resp).is_err() {
            break;
        }
    }

    // Wait for stdin reader to finish
    let _ = stdin_reader.await;

    // Wait for active downloads to complete
    let handles = active_downloads.lock().await;
    for h in handles.iter() {
        h.abort();
    }
}

async fn handle_message_async(
    msg: &NativeMessageRequest,
    db_path: &Path,
    default_dest: &str,
    active_downloads: DownloadHandles,
) -> NativeMessageResponse {
    match msg {
        NativeMessageRequest::Ping => NativeMessageResponse {
            ok: true,
            message: "ADM Native Host Ready".into(),
            download_id: None,
        },
        NativeMessageRequest::CreateDownload {
            url,
            filename,
            referrer: _,
        } => match StorageRepository::connect(db_path).await {
            Ok(repo) => match DownloadEngine::new(repo) {
                Ok(engine) => {
                    let req = DownloadRequest {
                        url: url.clone(),
                        filename: filename.clone(),
                        destination: None,
                        connections: Some(8),
                        priority: Some(DownloadPriority::Normal),
                        headers: None,
                    };
                    match engine.create_job(req, default_dest, 8).await {
                        Ok(job) => {
                            let id = job.id.clone();
                            let engine = Arc::new(engine);
                            let id_for_task = id.clone();
                            let handle = tokio::spawn(async move {
                                let _ = engine.run_download(&id_for_task, None).await;
                            });
                            active_downloads.lock().await.push(handle);
                            NativeMessageResponse {
                                ok: true,
                                message: "Download queued".into(),
                                download_id: Some(id),
                            }
                        }
                        Err(e) => NativeMessageResponse {
                            ok: false,
                            message: e.to_string(),
                            download_id: None,
                        },
                    }
                }
                Err(e) => NativeMessageResponse {
                    ok: false,
                    message: e.to_string(),
                    download_id: None,
                },
            },
            Err(e) => NativeMessageResponse {
                ok: false,
                message: e.to_string(),
                download_id: None,
            },
        },
    }
}
