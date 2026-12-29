use download_engine::DownloadEngine;
use security::{safe_destination_path, validate_download_url};
use shared_types::{DownloadRequest, DownloadStatus};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use storage::{SegmentRecord, StorageRepository};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

fn init_test_env() {
    std::env::set_var("ADM_ALLOW_LOCALHOST", "1");
}

async fn spawn_custom_server<F, Fut>(handler: F) -> String
where
    F: Fn(String, tokio::net::TcpStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                h(req, socket).await;
            });
        }
    });

    format!("http://127.0.0.1:{}/asset.bin", addr.port())
}

#[tokio::test]
async fn adv_01_server_returns_200_instead_of_206_on_resume() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv01-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo.clone()).unwrap();

    let payload: Vec<u8> = (0..(64 * 1024)).map(|i| (i % 251) as u8).collect();
    let p_clone = Arc::new(payload.clone());
    let url = spawn_custom_server(move |req, mut sock| {
        let p = Arc::clone(&p_clone);
        async move {
            let is_head = req.starts_with("HEAD ");
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: none\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                p.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            if !is_head {
                let _ = sock.write_all(&p).await;
            }
        }
    })
    .await;

    let mut job = engine
        .create_job(
            DownloadRequest {
                url,
                filename: Some("r200.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();

    // Simulate partial .part0 on disk before resume
    fs::write(format!("{}.part0", job.destination), &[99u8; 4096])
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
            end_byte: Some((payload.len() - 1) as u64),
            downloaded_bytes: 4096,
            done: false,
        }],
    )
    .await
    .unwrap();

    let done = engine.run_download(&job.id, None).await.unwrap();
    assert_eq!(done.status, DownloadStatus::Completed);
    let actual = fs::read(&done.destination).await.unwrap();
    assert_eq!(actual, payload);

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[tokio::test]
async fn adv_02_truncated_body_fails_integrity_check() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv02-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo.clone()).unwrap();

    let url = spawn_custom_server(|req, mut sock| async move {
        let is_head = req.starts_with("HEAD ");
        // Claims 32768 bytes, but only sends 1024 bytes on GET
        let hdr = "HTTP/1.1 200 OK\r\nContent-Length: 32768\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n";
        let _ = sock.write_all(hdr.as_bytes()).await;
        if !is_head {
            let _ = sock.write_all(&[7u8; 1024]).await;
        }
    })
    .await;

    let job = engine
        .create_job(
            DownloadRequest {
                url,
                filename: Some("trunc.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();

    let res = engine.run_download(&job.id, None).await;
    assert!(res.is_err());
    let failed = repo.get_download(&job.id).await.unwrap().unwrap();
    assert_eq!(failed.status, DownloadStatus::Failed);

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[tokio::test]
async fn adv_03_unknown_content_length_downloads_cleanly() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv03-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo).unwrap();

    let payload = vec![55u8; 16 * 1024];
    let p_clone = Arc::new(payload.clone());
    let url = spawn_custom_server(move |req, mut sock| {
        let p = Arc::clone(&p_clone);
        async move {
            let is_head = req.starts_with("HEAD ");
            let hdr = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
            let _ = sock.write_all(hdr.as_bytes()).await;
            if !is_head {
                let _ = sock.write_all(&p).await;
            }
        }
    })
    .await;

    let job = engine
        .create_job(
            DownloadRequest {
                url,
                filename: Some("unknown_len.bin".into()),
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
    assert_eq!(fs::read(&done.destination).await.unwrap(), payload);

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[tokio::test]
async fn adv_04_changed_last_modified_rejects_resume() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv04-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo.clone()).unwrap();

    let url = spawn_custom_server(|_req, mut sock| async move {
        let hdr = "HTTP/1.1 200 OK\r\nContent-Length: 4096\r\nAccept-Ranges: bytes\r\nLast-Modified: Sun, 27 Dec 2026 07:00:00 GMT\r\nConnection: close\r\n\r\n";
        let _ = sock.write_all(hdr.as_bytes()).await;
    })
    .await;

    let mut job = engine
        .create_job(
            DownloadRequest {
                url,
                filename: Some("lm.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();

    job.status = DownloadStatus::Paused;
    repo.upsert_download(&job).await.unwrap();
    repo.set_validators(&job.id, None, Some("Sat, 26 Dec 2026 07:00:00 GMT"))
        .await
        .unwrap();
    repo.replace_segments(
        &job.id,
        &[SegmentRecord {
            segment_index: 0,
            start_byte: 0,
            end_byte: Some(4095),
            downloaded_bytes: 512,
            done: false,
        }],
    )
    .await
    .unwrap();

    let res = engine.run_download(&job.id, None).await;
    assert!(res.is_err());
    assert_eq!(
        repo.get_download(&job.id).await.unwrap().unwrap().status,
        DownloadStatus::Failed
    );

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[tokio::test]
async fn adv_05_redirect_loop_and_file_scheme_redirect_blocked() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv05-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo).unwrap();

    let loop_url = spawn_custom_server(|_req, mut sock| async move {
        let hdr = "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = sock.write_all(hdr.as_bytes()).await;
    })
    .await;

    let job1 = engine
        .create_job(
            DownloadRequest {
                url: loop_url,
                filename: Some("loop.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();
    assert!(engine.run_download(&job1.id, None).await.is_err());

    let file_redir_url = spawn_custom_server(|_req, mut sock| async move {
        let hdr = "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = sock.write_all(hdr.as_bytes()).await;
    })
    .await;

    let job2 = engine
        .create_job(
            DownloadRequest {
                url: file_redir_url,
                filename: Some("evil.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();
    assert!(engine.run_download(&job2.id, None).await.is_err());

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[tokio::test]
async fn adv_06_retries_on_http_500_and_429_and_recovers() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-adv06-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = DownloadEngine::new(repo).unwrap();

    let hits = Arc::new(AtomicUsize::new(0));
    let payload = vec![88u8; 8192];
    let p_clone = Arc::new(payload.clone());
    let url = spawn_custom_server(move |req, mut sock| {
        let hits = Arc::clone(&hits);
        let p = Arc::clone(&p_clone);
        async move {
            if req.starts_with("HEAD ") {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n",
                    p.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                return;
            }
            let n = hits.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                let _ = sock
                    .write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            } else if n == 1 {
                let _ = sock
                    .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            } else {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    p.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&p).await;
            }
        }
    })
    .await;

    let job = engine
        .create_job(
            DownloadRequest {
                url,
                filename: Some("retry.bin".into()),
                destination: Some(tmp_dir.to_string_lossy().to_string()),
                connections: Some(1),
                priority: None,
                headers: None,
                ..Default::default()
            },
            &tmp_dir.to_string_lossy(),
            1,
        )
        .await
        .unwrap();

    let done = engine.run_download(&job.id, None).await.unwrap();
    assert_eq!(done.status, DownloadStatus::Completed);
    assert_eq!(fs::read(&done.destination).await.unwrap(), payload);

    let _ = fs::remove_dir_all(&tmp_dir).await;
}

#[test]
fn sec_01_fuzzes_urls_and_filenames() {
    let bad_urls = [
        "",
        "not a url",
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "file:///C:/Windows/System32/cmd.exe",
        "ftp://example.com/file.zip",
    ];
    for u in bad_urls {
        assert!(validate_download_url(u).is_err(), "expected error for {u}");
    }
    assert!(validate_download_url("http://[::1]:8080/test.bin").is_ok());

    let base = Path::new("/tmp/adm-safe");
    let evil_names = [
        "../../etc/shadow",
        "..\\..\\Windows\\win.ini",
        "bad\0name.exe",
        "...",
        "a/b/c:d*e?f\"g<h>i|j.zip",
    ];
    for name in evil_names {
        let p = safe_destination_path(base, name).unwrap();
        assert_eq!(p.parent(), Some(base), "escaped base for {name}");
    }
}

#[tokio::test]
async fn perf_01_concurrent_downloads_and_50_queued_sqlite_jobs() {
    init_test_env();
    let tmp_dir = std::env::temp_dir().join(format!("adm-perf-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).await.unwrap();
    let repo = StorageRepository::connect(&tmp_dir.join("test.db"))
        .await
        .unwrap();
    let engine = Arc::new(DownloadEngine::new(repo.clone()).unwrap());

    let payload = Arc::new(vec![33u8; 256 * 1024]);
    let p_clone = Arc::clone(&payload);
    let url = spawn_custom_server(move |req, mut sock| {
        let p = Arc::clone(&p_clone);
        async move {
            let is_head = req.starts_with("HEAD ");
            let range_hdr = req
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                .and_then(|l| l.split(':').nth(1))
                .map(|v| v.trim().to_string());

            if let Some(r) = range_hdr {
                if let Some(spec) = r.strip_prefix("bytes=") {
                    let mut parts = spec.split('-');
                    let start: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    let end: usize = parts
                        .next()
                        .and_then(|s| if s.is_empty() { None } else { s.parse().ok() })
                        .unwrap_or(p.len().saturating_sub(1))
                        .min(p.len().saturating_sub(1));
                    let slice = &p[start..=end];
                    let hdr = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        slice.len(),
                        start,
                        end,
                        p.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    if !is_head {
                        let _ = sock.write_all(slice).await;
                    }
                    return;
                }
            }

            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                p.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            if !is_head {
                let _ = sock.write_all(&p).await;
            }
        }
    })
    .await;

    // Queue 50 jobs in SQLite WAL
    let t_queue = Instant::now();
    let mut ids = Vec::new();
    for i in 0..50 {
        let job = engine
            .create_job(
                DownloadRequest {
                    url: url.clone(),
                    filename: Some(format!("q-{i}.bin")),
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
        ids.push(job.id);
    }
    let queue_ms = t_queue.elapsed().as_millis();
    assert_eq!(repo.list_downloads().await.unwrap().len(), 50);

    // Run 10 concurrent downloads
    let t_dl = Instant::now();
    let mut handles = Vec::new();
    for id in ids.into_iter().take(10) {
        let eng = Arc::clone(&engine);
        handles.push(tokio::spawn(
            async move { eng.run_download(&id, None).await },
        ));
    }
    for h in handles {
        let done = h.await.unwrap().unwrap();
        assert_eq!(done.status, DownloadStatus::Completed);
    }
    let dl_ms = t_dl.elapsed().as_millis();
    println!("PERF-01: 50 SQLite jobs queued in {queue_ms}ms; 10x256KB concurrent downloads in {dl_ms}ms");

    let _ = fs::remove_dir_all(&tmp_dir).await;
}
