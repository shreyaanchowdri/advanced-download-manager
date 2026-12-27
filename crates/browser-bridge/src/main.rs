use browser_bridge::{
    read_native_message, write_native_message, NativeMessageRequest, NativeMessageResponse,
};
use download_engine::DownloadEngine;
use shared_types::{DownloadPriority, DownloadRequest};
use std::io;
use std::path::PathBuf;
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

    while let Ok(Some(msg)) = read_native_message(&mut stdin) {
        let resp = match msg {
            NativeMessageRequest::Ping => NativeMessageResponse {
                ok: true,
                message: "ADM Native Host Ready".into(),
                download_id: None,
            },
            NativeMessageRequest::CreateDownload {
                url,
                filename,
                referrer: _,
            } => match StorageRepository::connect(&db_path).await {
                Ok(repo) => match DownloadEngine::new(repo) {
                    Ok(engine) => {
                        let req = DownloadRequest {
                            url,
                            filename,
                            destination: None,
                            connections: Some(8),
                            priority: Some(DownloadPriority::Normal),
                            headers: None,
                        };
                        match engine.create_job(req, &default_dest, 8).await {
                            Ok(job) => NativeMessageResponse {
                                ok: true,
                                message: "Download queued".into(),
                                download_id: Some(job.id),
                            },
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
        };
        if write_native_message(&mut stdout, &resp).is_err() {
            break;
        }
    }
}
