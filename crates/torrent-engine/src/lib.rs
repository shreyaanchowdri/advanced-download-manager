use librqbit::{
    AddTorrent, AddTorrentOptions, ConnectionOptions, DhtSessionConfig, ListenerMode,
    ListenerOptions, PeerConnectionOptions, Session, SessionOptions,
};
use shared_types::TorrentProgress;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{OnceCell, RwLock};

const FALLBACK_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "http://tracker.opentrackr.org:1337/announce",
    "https://tracker.tamersunion.org:443/announce",
    "https://tracker.gbitt.info:443/announce",
    "https://tracker.moeking.me:443/announce",
    "https://tracker.renfei.net:443/announce",
    "https://tracker.lilithraws.org:443/announce",
    "https://tracker.cloudyne.net:443/announce",
    "http://tracker.bt4g.com:2095/announce",
    "http://open.acgnxtracker.com:80/announce",
    "http://vps02.net.orel.ru:80/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.bittor.pw:1337/announce",
    "udp://public.popcorn-tracker.org:6969/announce",
    "udp://explodie.org:6969/announce",
    "udp://tracker1.bt.moack.co.kr:80/announce",
];

#[derive(Debug, Error)]
pub enum TorrentError {
    #[error("invalid torrent or magnet source: {0}")]
    InvalidSource(String),
    #[error("torrent session error: {0}")]
    Session(String),
}

pub fn normalize_torrent_source(source: &str) -> String {
    let trimmed = source.trim();
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_magnet_uri(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("magnet:?") && (lower.contains("?xt=") || lower.contains("&xt="))
}

fn is_http_torrent_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && (lower.ends_with(".torrent") || lower.contains(".torrent?"))
}

pub fn validate_torrent_source(source: &str) -> Result<(), TorrentError> {
    let cleaned = normalize_torrent_source(source);
    let lower = cleaned.to_ascii_lowercase();
    if is_magnet_uri(&cleaned)
        || is_http_torrent_url(&cleaned)
        || (!lower.contains("://") && lower.ends_with(".torrent"))
    {
        return Ok(());
    }
    Err(TorrentError::InvalidSource(
        "Expected a magnet:?... link, https://.../*.torrent URL, or local .torrent file path"
            .into(),
    ))
}

fn decode_base32_btih_to_hex(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('=');
    if trimmed.len() != 32 {
        return None;
    }
    let mut bytes = Vec::with_capacity(20);
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for ch in trimmed.bytes() {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return None,
        } as u32;
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if bytes.len() != 20 {
        return None;
    }
    let mut hex = String::with_capacity(40);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02X}");
    }
    Some(hex)
}

async fn try_fetch_magnet_cache(magnet: &str) -> Option<Vec<u8>> {
    let parsed = url::Url::parse(magnet).ok()?;
    let xt = parsed
        .query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("xt"))
        .map(|(_, v)| v.into_owned())?;
    let raw_hash = xt
        .strip_prefix("urn:btih:")
        .or_else(|| xt.strip_prefix("URN:BTIH:"))?
        .trim();
    let hash = if raw_hash.len() == 40 && raw_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        raw_hash.to_ascii_uppercase()
    } else {
        decode_base32_btih_to_hex(raw_hash)?
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent("Mozilla/5.0")
        .build()
        .ok()?;
    for url in [
        format!("https://itorrents.org/torrent/{hash}.torrent"),
        format!("https://btcache.me/torrent/{hash}"),
    ] {
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() > 32
                        && bytes.starts_with(b"d")
                        && bytes.windows(4).any(|w| w == b"info")
                    {
                        return Some(bytes.to_vec());
                    }
                }
            }
        }
    }
    None
}

fn extract_magnet_trackers(magnet: &str) -> Vec<String> {
    let Ok(parsed) = url::Url::parse(magnet) else {
        return Vec::new();
    };
    parsed
        .query_pairs()
        .filter(|(k, _)| k.eq_ignore_ascii_case("tr"))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

pub struct TorrentEngine {
    output_dir: Arc<RwLock<PathBuf>>,
    dht_dir: Option<PathBuf>,
    session: OnceCell<Arc<Session>>,
}

impl TorrentEngine {
    pub fn new(output_dir: PathBuf) -> Self {
        Self::with_dht_dir(output_dir, None)
    }

    pub fn with_dht_dir(output_dir: PathBuf, dht_dir: Option<PathBuf>) -> Self {
        Self {
            output_dir: Arc::new(RwLock::new(output_dir)),
            dht_dir,
            session: OnceCell::new(),
        }
    }

    pub async fn set_output_dir(&self, dir: PathBuf) {
        let _ = tokio::fs::create_dir_all(&dir).await;
        *self.output_dir.write().await = dir;
    }

    async fn get_session(&self) -> Result<&Arc<Session>, TorrentError> {
        self.session
            .get_or_try_init(|| async {
                let dir = self.output_dir.read().await.clone();
                let _ = tokio::fs::create_dir_all(&dir).await;
                let make_opts = |dht, use_listener: bool, fastresume: bool| {
                    let listen = use_listener.then(|| ListenerOptions {
                        mode: ListenerMode::TcpAndUtp,
                        enable_upnp_port_forwarding: !cfg!(target_os = "android"),
                        ..Default::default()
                    });
                    let connect = ConnectionOptions {
                        enable_tcp: true,
                        peer_opts: Some(PeerConnectionOptions {
                            connect_timeout: Some(Duration::from_secs(10)),
                            read_write_timeout: Some(Duration::from_secs(18)),
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    let trackers: HashSet<url::Url> = FALLBACK_TRACKERS
                        .iter()
                        .filter_map(|u| url::Url::parse(u).ok())
                        .collect();
                    SessionOptions {
                        dht,
                        fastresume,
                        listen,
                        connect: Some(connect),
                        trackers,
                        peer_limit: Some(300),
                        concurrent_init_limit: Some(20),
                        disable_local_service_discovery: cfg!(target_os = "android"),
                        ..Default::default()
                    }
                };

                let mut persistent_dht_file: Option<PathBuf> = None;
                if cfg!(target_os = "android") {
                    if let Some(d) = self.dht_dir.as_ref() {
                        if tokio::fs::create_dir_all(d).await.is_ok() {
                            persistent_dht_file = Some(d.join("dht.json"));
                        }
                    }
                }

                let make_dht = |persistent: bool| {
                    if cfg!(target_os = "android") {
                        let persistence = if persistent {
                            persistent_dht_file.clone().map(|f| {
                                librqbit::dht::DhtPersistenceConfig {
                                    config_filename: Some(f),
                                    ..Default::default()
                                }
                            })
                        } else {
                            None
                        };
                        Some(DhtSessionConfig {
                            persistence,
                            ..Default::default()
                        })
                    } else {
                        Some(DhtSessionConfig::default())
                    }
                };

                if let Some(ref dht_file) = persistent_dht_file {
                    match Session::new_with_opts(dir.clone(), make_opts(make_dht(true), true, true))
                        .await
                    {
                        Ok(s) => {
                            eprintln!(
                                "[torrent-engine] session initialized (dht=persistent:{}, listener=on, fastresume=on)",
                                dht_file.display()
                            );
                            return Ok(s);
                        }
                        Err(e_pers) => {
                            eprintln!(
                                "[torrent-engine] persistent DHT init failed ({e_pers}); falling back to in-memory DHT"
                            );
                        }
                    }
                }

                match Session::new_with_opts(dir.clone(), make_opts(make_dht(false), true, true))
                    .await
                {
                    Ok(s) => {
                        eprintln!(
                            "[torrent-engine] session initialized (dht=on, listener=on, fastresume=on)"
                        );
                        Ok(s)
                    }
                    Err(e1) => {
                        eprintln!(
                            "[torrent-engine] primary session init failed ({e1}); trying no-listener fallback"
                        );
                        match Session::new_with_opts(
                            dir.clone(),
                            make_opts(make_dht(false), false, true),
                        )
                        .await
                        {
                            Ok(s) => {
                                eprintln!(
                                    "[torrent-engine] session initialized (dht=on, listener=off, fastresume=on)"
                                );
                                Ok(s)
                            }
                            Err(e2) => {
                                eprintln!(
                                    "[torrent-engine] no-listener session init failed ({e2}); trying minimal dht=off fallback"
                                );
                                match Session::new_with_opts(dir, make_opts(None, false, false))
                                    .await
                                {
                                    Ok(s) => {
                                        eprintln!(
                                            "[torrent-engine] session initialized (dht=off, listener=off, fastresume=off)"
                                        );
                                        Ok(s)
                                    }
                                    Err(e3) => Err(TorrentError::Session(format!(
                                        "{e1}; no-listener: {e2}; minimal: {e3}"
                                    ))),
                                }
                            }
                        }
                    }
                }
            })
            .await
    }

    pub async fn add_torrent(&self, source: &str) -> Result<TorrentProgress, TorrentError> {
        self.add_torrent_to_dir(source, None).await
    }

    pub async fn add_torrent_to_dir(
        &self,
        source: &str,
        custom_dir: Option<&str>,
    ) -> Result<TorrentProgress, TorrentError> {
        validate_torrent_source(source)?;
        let session = self.get_session().await?;
        let cleaned = normalize_torrent_source(source);

        let fallback_dir = self.output_dir.read().await.clone();
        let target_dir = match custom_dir.map(str::trim).filter(|s| !s.is_empty()) {
            Some(d) => {
                let p = PathBuf::from(d);
                if tokio::fs::create_dir_all(&p).await.is_ok() {
                    Some(p.to_string_lossy().to_string())
                } else {
                    let _ = tokio::fs::create_dir_all(&fallback_dir).await;
                    Some(fallback_dir.to_string_lossy().to_string())
                }
            }
            None => {
                let _ = tokio::fs::create_dir_all(&fallback_dir).await;
                Some(fallback_dir.to_string_lossy().to_string())
            }
        };

        let make_add_opts = |extra_trackers: Option<Vec<String>>| AddTorrentOptions {
            output_folder: target_dir.clone(),
            overwrite: true,
            trackers: extra_trackers.filter(|v| !v.is_empty()),
            ..Default::default()
        };

        let handle = if is_magnet_uri(&cleaned) {
            if let Some(bytes) = try_fetch_magnet_cache(&cleaned).await {
                let magnet_trackers = extract_magnet_trackers(&cleaned);
                eprintln!(
                    "[torrent-engine] magnet cache hit ({} bytes, {} tr= trackers)",
                    bytes.len(),
                    magnet_trackers.len()
                );
                match tokio::time::timeout(
                    Duration::from_secs(30),
                    session.add_torrent(
                        AddTorrent::TorrentFileBytes(bytes.into()),
                        Some(make_add_opts(Some(magnet_trackers))),
                    ),
                )
                .await
                {
                    Ok(Ok(resp)) => resp.into_handle().ok_or_else(|| {
                        TorrentError::Session("torrent handle unavailable".into())
                    })?,
                    _ => {
                        eprintln!("[torrent-engine] cached torrent bytes failed; falling back to AddTorrent::from_url");
                        let resp2 = tokio::time::timeout(
                            Duration::from_secs(180),
                            session.add_torrent(
                                AddTorrent::from_url(cleaned),
                                Some(make_add_opts(None)),
                            ),
                        )
                        .await
                        .map_err(|_| {
                            eprintln!("[torrent-engine] add_torrent error: timed out after 180s");
                            TorrentError::Session(
                                "Timed out after 180s waiting for torrent metadata/peers".into(),
                            )
                        })?
                        .map_err(|e| {
                            eprintln!("[torrent-engine] add_torrent error: {e}");
                            TorrentError::Session(e.to_string())
                        })?;
                        resp2.into_handle().ok_or_else(|| {
                            TorrentError::Session("torrent handle unavailable".into())
                        })?
                    }
                }
            } else {
                eprintln!("[torrent-engine] magnet cache miss; using AddTorrent::from_url");
                let resp = tokio::time::timeout(
                    Duration::from_secs(180),
                    session.add_torrent(AddTorrent::from_url(cleaned), Some(make_add_opts(None))),
                )
                .await
                .map_err(|_| {
                    eprintln!("[torrent-engine] add_torrent error: timed out after 180s");
                    TorrentError::Session(
                        "Timed out after 180s waiting for torrent metadata/peers".into(),
                    )
                })?
                .map_err(|e| {
                    eprintln!("[torrent-engine] add_torrent error: {e}");
                    TorrentError::Session(e.to_string())
                })?;
                resp.into_handle()
                    .ok_or_else(|| TorrentError::Session("torrent handle unavailable".into()))?
            }
        } else {
            let add = if is_http_torrent_url(&cleaned) {
                AddTorrent::from_url(cleaned)
            } else {
                AddTorrent::from_local_filename(&cleaned)
                    .map_err(|e| TorrentError::InvalidSource(e.to_string()))?
            };
            let resp = tokio::time::timeout(
                Duration::from_secs(180),
                session.add_torrent(add, Some(make_add_opts(None))),
            )
            .await
            .map_err(|_| {
                eprintln!("[torrent-engine] add_torrent error: timed out after 180s");
                TorrentError::Session(
                    "Timed out after 180s waiting for torrent metadata/peers".into(),
                )
            })?
            .map_err(|e| {
                eprintln!("[torrent-engine] add_torrent error: {e}");
                TorrentError::Session(e.to_string())
            })?;
            resp.into_handle()
                .ok_or_else(|| TorrentError::Session("torrent handle unavailable".into()))?
        };

        eprintln!(
            "[torrent-engine] add_torrent ok: id={}, info_hash={}",
            handle.id(),
            handle.info_hash().as_string()
        );

        let stats = handle.stats();
        let total = stats.total_bytes;
        let dl = stats.progress_bytes;
        let pct = if total > 0 {
            ((dl as f64 / total as f64) * 100.0).min(100.0)
        } else {
            0.0
        };

        let speed_bps = stats
            .live
            .as_ref()
            .map(|l| (l.download_speed.mbps * 125_000.0) as u64)
            .unwrap_or(0);
        let upload_bps = stats
            .live
            .as_ref()
            .map(|l| (l.upload_speed.mbps * 125_000.0) as u64)
            .unwrap_or(0);
        let peers = stats
            .live
            .as_ref()
            .map(|l| l.snapshot.peer_stats.live)
            .unwrap_or(0);

        Ok(TorrentProgress {
            id: handle.id(),
            name: handle
                .name()
                .unwrap_or_else(|| "Fetching metadata...".into()),
            info_hash: handle.info_hash().as_string(),
            downloaded_bytes: dl,
            total_bytes: total,
            speed_bytes_per_second: speed_bps,
            upload_speed_bytes_per_second: upload_bps,
            peers_connected: peers as usize,
            percentage: pct,
            status: if stats.finished {
                "completed".into()
            } else {
                format!("{:?}", stats.state).to_lowercase()
            },
            error: stats.error,
        })
    }

    pub async fn list_torrents(&self) -> Result<Vec<TorrentProgress>, TorrentError> {
        let Some(session) = self.session.get() else {
            return Ok(vec![]);
        };
        let items = session.with_torrents(|torrents| {
            torrents
                .map(|(id, handle)| {
                    let stats = handle.stats();
                    let total = stats.total_bytes;
                    let dl = stats.progress_bytes;
                    let pct = if total > 0 {
                        ((dl as f64 / total as f64) * 100.0).min(100.0)
                    } else {
                        0.0
                    };
                    let speed_bps = stats
                        .live
                        .as_ref()
                        .map(|l| (l.download_speed.mbps * 125_000.0) as u64)
                        .unwrap_or(0);
                    let upload_bps = stats
                        .live
                        .as_ref()
                        .map(|l| (l.upload_speed.mbps * 125_000.0) as u64)
                        .unwrap_or(0);
                    let peers = stats
                        .live
                        .as_ref()
                        .map(|l| l.snapshot.peer_stats.live)
                        .unwrap_or(0);
                    TorrentProgress {
                        id,
                        name: handle.name().unwrap_or_else(|| "Torrent".into()),
                        info_hash: handle.info_hash().as_string(),
                        downloaded_bytes: dl,
                        total_bytes: total,
                        speed_bytes_per_second: speed_bps,
                        upload_speed_bytes_per_second: upload_bps,
                        peers_connected: peers as usize,
                        percentage: pct,
                        status: if stats.finished {
                            "completed".into()
                        } else {
                            format!("{:?}", stats.state).to_lowercase()
                        },
                        error: stats.error,
                    }
                })
                .collect()
        });
        Ok(items)
    }

    pub async fn pause_torrent(&self, id: usize) -> Result<(), TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let handle = session
            .get(id.into())
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        session
            .pause(&handle)
            .await
            .map_err(|e| TorrentError::Session(e.to_string()))
    }

    pub async fn resume_torrent(&self, id: usize) -> Result<(), TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let handle = session
            .get(id.into())
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        session
            .unpause(&handle)
            .await
            .map_err(|e| TorrentError::Session(e.to_string()))
    }

    pub async fn pause_all(&self) -> Result<(), TorrentError> {
        let Some(session) = self.session.get() else {
            return Ok(());
        };
        let handles: Vec<_> = session.with_torrents(|t| t.map(|(_, h)| h.clone()).collect());
        for h in handles {
            let _ = session.pause(&h).await;
        }
        Ok(())
    }

    pub async fn resume_all(&self) -> Result<(), TorrentError> {
        let Some(session) = self.session.get() else {
            return Ok(());
        };
        let handles: Vec<_> = session.with_torrents(|t| t.map(|(_, h)| h.clone()).collect());
        for h in handles {
            let _ = session.unpause(&h).await;
        }
        Ok(())
    }

    pub async fn delete_torrent(&self, id: usize, delete_files: bool) -> Result<(), TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        session
            .delete(id.into(), delete_files)
            .await
            .map_err(|e| TorrentError::Session(e.to_string()))
    }

    pub async fn list_torrent_files(
        &self,
        id: usize,
    ) -> Result<Vec<shared_types::TorrentFileInfo>, TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let handle = session
            .get(id.into())
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let only_files = handle.only_files();
        let stats = handle.stats();
        let files = handle
            .with_metadata(|meta| {
                meta.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(idx, f)| {
                        let name = f.filename.to_string();
                        let included = only_files
                            .as_ref()
                            .map(|s| s.contains(&idx))
                            .unwrap_or(true);
                        shared_types::TorrentFileInfo {
                            index: idx,
                            name,
                            length: f.len,
                            downloaded_bytes: stats.file_progress.get(idx).copied().unwrap_or(0),
                            included,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .map_err(|_| TorrentError::Session("Torrent metadata not ready yet".into()))?;
        Ok(files)
    }

    pub async fn get_torrent_details(
        &self,
        id: usize,
        source: Option<String>,
    ) -> Result<shared_types::TorrentDetails, TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let handle = session
            .get(id.into())
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let stats = handle.stats();
        let total = stats.total_bytes;
        let dl = stats.progress_bytes;
        let pct = if total > 0 {
            (dl as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let speed_bps = stats
            .live
            .as_ref()
            .map(|l| (l.download_speed.mbps * 125_000.0) as u64)
            .unwrap_or(0);
        let upload_bps = stats
            .live
            .as_ref()
            .map(|l| (l.upload_speed.mbps * 125_000.0) as u64)
            .unwrap_or(0);
        let peer_stats = stats.live.as_ref().map(|l| &l.snapshot.peer_stats);
        let peers_live = peer_stats.map(|p| p.live as usize).unwrap_or(0);
        let peers_seen = peer_stats.map(|p| p.seen as usize).unwrap_or(0);
        let peers_queued = peer_stats.map(|p| p.queued as usize).unwrap_or(0);
        let peers_connecting = peer_stats.map(|p| p.connecting as usize).unwrap_or(0);

        let only_files = handle.only_files();
        let files = handle
            .with_metadata(|meta| {
                meta.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(idx, f)| {
                        let name = f.filename.to_string();
                        let included = only_files
                            .as_ref()
                            .map(|s| s.contains(&idx))
                            .unwrap_or(true);
                        shared_types::TorrentFileInfo {
                            index: idx,
                            name,
                            length: f.len,
                            downloaded_bytes: stats.file_progress.get(idx).copied().unwrap_or(0),
                            included,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut trackers: Vec<String> = handle
            .shared()
            .trackers
            .iter()
            .map(|u| u.to_string())
            .collect();
        trackers.sort();

        Ok(shared_types::TorrentDetails {
            id,
            name: handle.name().unwrap_or_else(|| "Torrent".into()),
            info_hash: handle.info_hash().as_string(),
            source,
            output_folder: handle.output_folder().to_string_lossy().to_string(),
            status: if stats.finished {
                "completed".into()
            } else {
                format!("{:?}", stats.state).to_lowercase()
            },
            error: stats.error,
            finished: stats.finished,
            percentage: pct,
            downloaded_bytes: dl,
            total_bytes: total,
            uploaded_bytes: stats.uploaded_bytes,
            speed_bytes_per_second: speed_bps,
            upload_speed_bytes_per_second: upload_bps,
            peers_live,
            peers_seen,
            peers_queued,
            peers_connecting,
            file_count: files.len(),
            files,
            trackers,
        })
    }

    pub async fn set_torrent_selected_files(
        &self,
        id: usize,
        indices: Vec<usize>,
    ) -> Result<(), TorrentError> {
        let session = self
            .session
            .get()
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let handle = session
            .get(id.into())
            .ok_or_else(|| TorrentError::Session(format!("torrent {id} not found")))?;
        let set: HashSet<usize> = indices.into_iter().collect();
        session
            .update_only_files(&handle, &set)
            .await
            .map_err(|e| TorrentError::Session(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_magnet_and_torrent_sources() {
        assert!(validate_torrent_source("magnet:?xt=urn:btih:0123456789abcdef").is_ok());
        assert!(validate_torrent_source("magnet:?dn=Ubuntu&xt=urn:btih:0123456789abcdef").is_ok());
        assert!(validate_torrent_source("https://example.com/ubuntu.torrent").is_ok());
        assert!(validate_torrent_source("\"C:\\Users\\test\\ubuntu.torrent\"").is_ok());
        assert!(validate_torrent_source("/tmp/ubuntu.torrent").is_ok());
        assert!(validate_torrent_source("https://example.com/file.zip").is_err());
    }
}
