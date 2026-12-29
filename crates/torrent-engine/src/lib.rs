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
    "https://tracker.moeking.me:443/announce",
    "http://tracker.vanitycore.co:6969/announce",
    "http://tracker.moxing.party:6969/announce",
    "http://tracker.lintk.me:2710/announce",
    "http://tracker.torrent.eu.org:451/announce",
    "http://open.tracker.cl:1337/announce",
    "udp://tracker.torrent.eu.org:451/announce",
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

async fn try_fetch_magnet_cache(magnet: &str) -> Option<Vec<u8>> {
    let parsed = url::Url::parse(magnet).ok()?;
    let xt = parsed
        .query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("xt"))
        .map(|(_, v)| v.into_owned())?;
    let hash = xt
        .strip_prefix("urn:btih:")
        .or_else(|| xt.strip_prefix("URN:BTIH:"))?
        .trim()
        .to_ascii_uppercase();
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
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

pub struct TorrentEngine {
    output_dir: Arc<RwLock<PathBuf>>,
    session: OnceCell<Arc<Session>>,
}

impl TorrentEngine {
    pub fn new(output_dir: PathBuf) -> Self {
        Self {
            output_dir: Arc::new(RwLock::new(output_dir)),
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
                // On mobile, UDP/DHT is blocked by carriers and incoming connections
                // are impossible due to CGNAT. We use HTTP trackers only with no
                // listener and no DHT.
                let listen = if cfg!(target_os = "android") {
                    None // No listener - we can't receive incoming connections on mobile
                } else {
                    Some(ListenerOptions {
                        mode: ListenerMode::TcpAndUtp,
                        enable_upnp_port_forwarding: !cfg!(target_os = "android"),
                        ..Default::default()
                    })
                };
                let connect = ConnectionOptions {
                    enable_tcp: true,
                    peer_opts: Some(PeerConnectionOptions {
                        connect_timeout: if cfg!(target_os = "android") {
                            Some(Duration::from_secs(20))
                        } else {
                            Some(Duration::from_secs(12))
                        },
                        read_write_timeout: if cfg!(target_os = "android") {
                            Some(Duration::from_secs(40))
                        } else {
                            Some(Duration::from_secs(20))
                        },
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                let trackers: HashSet<url::Url> = FALLBACK_TRACKERS
                    .iter()
                    .filter_map(|u| {
                        // On mobile, only use HTTP trackers - UDP is blocked by carriers
                        if cfg!(target_os = "android") {
                            u.scheme() == "http" || u.scheme() == "https"
                        } else {
                            true
                        }
                    })
                    .collect();
                    SessionOptions {
                        dht: None, // No DHT on mobile - UDP is blocked by carriers
                        fastresume: false, // No fastresume on mobile - unreliable
                        listen,
                        connect: Some(connect),
                        trackers,
                        peer_limit: if cfg!(target_os = "android") {
                            Some(100)
                        } else {
                            Some(300)
                        },
                        concurrent_init_limit: if cfg!(target_os = "android") {
                            Some(4)
                        } else {
                            Some(16)
                        },
                        disable_local_service_discovery: true,
                        ..Default::default()
                    }
                };
                match Session::new_with_opts(dir.clone(), SessionOptions {
                    dht: None,
                    fastresume: false,
                    listen: if cfg!(target_os = "android") {
                        None
                    } else {
                        Some(ListenerOptions {
                            mode: ListenerMode::TcpAndUtp,
                            enable_upnp_port_forwarding: !cfg!(target_os = "android"),
                            ..Default::default()
                        })
                    },
                    connect: Some(ConnectionOptions {
                        enable_tcp: true,
                        peer_opts: Some(PeerConnectionOptions {
                            connect_timeout: if cfg!(target_os = "android") {
                                Some(Duration::from_secs(20))
                            } else {
                                Some(Duration::from_secs(12))
                            },
                            read_write_timeout: if cfg!(target_os = "android") {
                                Some(Duration::from_secs(40))
                            } else {
                                Some(Duration::from_secs(20))
                            },
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    trackers,
                    peer_limit: if cfg!(target_os = "android") {
                        Some(100)
                    } else {
                        Some(300)
                    },
                    concurrent_init_limit: if cfg!(target_os = "android") {
                        Some(4)
                    } else {
                        Some(16)
                    },
                    disable_local_service_discovery: true,
                    ..Default::default()
                }).await {
                    Ok(s) => Ok(s),
                    Err(e) => Err(TorrentError::Session(format!("{e}"))),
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

        let add = if is_magnet_uri(&cleaned) {
            if let Some(bytes) = try_fetch_magnet_cache(&cleaned).await {
                AddTorrent::TorrentFileBytes(bytes.into())
            } else {
                AddTorrent::from_url(cleaned.clone())
            }
        } else if is_http_torrent_url(&cleaned) {
            AddTorrent::from_url(cleaned.clone())
        } else {
            AddTorrent::from_local_filename(&cleaned)
                .map_err(|e| TorrentError::InvalidSource(e.to_string()))?
        };

        let opts = AddTorrentOptions {
            output_folder: target_dir.clone(),
            overwrite: true,
            ..Default::default()
        };

        let resp = tokio::time::timeout(
            Duration::from_secs(180),
            session.add_torrent(add, Some(opts)),
        )
        .await
        .map_err(|_| {
            TorrentError::Session("Timed out after 180s waiting for torrent metadata/peers".into())
        })?
        .map_err(|e| TorrentError::Session(e.to_string()))?;

        let handle = resp
            .into_handle()
            .ok_or_else(|| TorrentError::Session("torrent handle unavailable".into()))?;

        // Poll handle.stats() for up to 90s waiting for metadata to arrive.
        // On Android, DHT/trackers may be slow or blocked by mobile carriers,
        // so give the session time to discover peers before giving up.
        let mut total = 0u64;
        let mut dl = 0u64;
        let mut stats = handle.stats();
        let mut attempts = 0;
        while attempts < 180 {
            stats = handle.stats();
            total = stats.total_bytes;
            dl = stats.progress_bytes;
            if total > 0 {
                break; // metadata arrived
            }
            attempts += 1;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        // If metadata still hasn't arrived and this is a magnet, try fetching
        // the .torrent file directly from cache services, then re-add.
        if total == 0 && is_magnet_uri(&cleaned) {
            if let Some(bytes) = try_fetch_magnet_cache(&cleaned).await {
                let _ = session.delete(librqbit::api::TorrentIdOrHash::Id(handle.id()), false).await;
                let add2 = AddTorrent::TorrentFileBytes(bytes.into());
                let resp2 = tokio::time::timeout(
                    Duration::from_secs(180),
                    session.add_torrent(
                        add2,
                        Some(AddTorrentOptions {
                            output_folder: target_dir.clone(),
                            overwrite: true,
                            ..Default::default()
                        }),
                    ),
                )
                .await
                .map_err(|_| {
                    TorrentError::Session("Timed out after 180s adding torrent file".into())
                })?
                .map_err(|e| TorrentError::Session(e.to_string()))?;
                let handle2 = resp2
                    .into_handle()
                    .ok_or_else(|| TorrentError::Session("torrent handle unavailable".into()))?;
                // Poll handle2.stats() for up to 30s waiting for metadata from cache add.
                let mut attempts2 = 0;
                while attempts2 < 60 {
                    stats = handle2.stats();
                    total = stats.total_bytes;
                    dl = stats.progress_bytes;
                    if total > 0 {
                        break;
                    }
                    attempts2 += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }

        let pct = if total > 0 {
            ((dl as f64 / total as f64) * 100.0).min(100.0)
        } else {
            0.0
        };

        let speed_bps = stats
            .live
            .as_ref()
            .map(|l| (l.download_speed.mbps * 1024.0 * 1024.0) as u64)
            .unwrap_or(0);
        let upload_bps = stats
            .live
            .as_ref()
            .map(|l| (l.upload_speed.mbps * 1024.0 * 1024.0) as u64)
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
            error: if total == 0 {
                Some("Torrent metadata not received - no peers found. Check your internet connection or try a different magnet link.".into())
            } else {
                stats.error
            },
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
                            included,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .map_err(|_| TorrentError::Session("Torrent metadata not ready yet".into()))?;
        Ok(files)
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
