use shared_types::{
    infer_category, AppSettings, DownloadPriority, DownloadProgress, DownloadStatus,
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    Row, SqlitePool,
};
use std::path::Path;
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
}

#[derive(Debug, Clone)]
pub struct SegmentRecord {
    pub segment_index: i64,
    pub start_byte: u64,
    pub end_byte: Option<u64>,
    pub downloaded_bytes: u64,
    pub done: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadValidators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Clone)]
pub struct StorageRepository {
    pool: SqlitePool,
}

#[derive(Debug, Clone)]
pub struct SavedTorrent {
    pub info_hash: String,
    pub source: String,
    pub name: String,
    pub destination: String,
    pub status: String,
}

impl StorageRepository {
    pub async fn connect(db_path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let connect_opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(connect_opts)
            .await?;
        let migrator = sqlx::migrate!("./migrations");
        if let Err(err) = migrator.run(&pool).await {
            // Different builds used different migration files for the same version.
            // All bundled migrations are idempotent (CREATE TABLE/INDEX IF NOT EXISTS),
            // so reset the migration ledger and re-apply cleanly without losing data.
            let recoverable = matches!(
                err,
                sqlx::migrate::MigrateError::VersionMismatch(_)
                    | sqlx::migrate::MigrateError::VersionMissing(_)
            );
            if !recoverable {
                return Err(err.into());
            }
            sqlx::query("DELETE FROM _sqlx_migrations")
                .execute(&pool)
                .await?;
            migrator.run(&pool).await?;
        }
        for (col, ddl) in [
            (
                "wifi_only",
                "ALTER TABLE downloads ADD COLUMN wifi_only INTEGER NOT NULL DEFAULT 0",
            ),
            (
                "source_page",
                "ALTER TABLE downloads ADD COLUMN source_page TEXT",
            ),
            (
                "media_type",
                "ALTER TABLE downloads ADD COLUMN media_type TEXT",
            ),
        ] {
            let has_col: bool = sqlx::query("PRAGMA table_info(downloads)")
                .fetch_all(&pool)
                .await?
                .iter()
                .any(|r| r.try_get::<String, _>("name").ok().as_deref() == Some(col));
            if !has_col {
                sqlx::query(ddl).execute(&pool).await?;
            }
        }
        Ok(Self { pool })
    }

    pub async fn upsert_download(&self, item: &DownloadProgress) -> Result<(), StorageError> {
        let now = chrono_now_ms();
        sqlx::query(
            r#"
            INSERT INTO downloads (
                id, url, filename, destination, downloaded_bytes, total_bytes,
                connections, priority, status, error, wifi_only, source_page, media_type,
                created_at, updated_at
            )
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                filename = excluded.filename,
                destination = excluded.destination,
                connections = excluded.connections,
                priority = excluded.priority,
                downloaded_bytes = excluded.downloaded_bytes,
                total_bytes = excluded.total_bytes,
                status = excluded.status,
                error = excluded.error,
                wifi_only = excluded.wifi_only,
                source_page = COALESCE(excluded.source_page, downloads.source_page),
                media_type = COALESCE(excluded.media_type, downloads.media_type),
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&item.id)
        .bind(&item.url)
        .bind(&item.filename)
        .bind(&item.destination)
        .bind(item.downloaded_bytes as i64)
        .bind(item.total_bytes.map(|v| v as i64))
        .bind(item.connections as i64)
        .bind(item.priority as i64)
        .bind(item.status.as_str())
        .bind(&item.error)
        .bind(if item.wifi_only { 1_i64 } else { 0_i64 })
        .bind(&item.source_page)
        .bind(&item.media_type)
        .bind(now)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn set_validators(
        &self,
        id: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "UPDATE downloads SET etag = ?, last_modified = ?, updated_at = ? WHERE id = ?",
        )
        .bind(etag)
        .bind(last_modified)
        .bind(chrono_now_ms())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_validators(&self, id: &str) -> Result<DownloadValidators, StorageError> {
        let row = sqlx::query("SELECT etag, last_modified FROM downloads WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        match row {
            Some(r) => Ok(DownloadValidators {
                etag: r.get("etag"),
                last_modified: r.get("last_modified"),
            }),
            None => Ok(DownloadValidators {
                etag: None,
                last_modified: None,
            }),
        }
    }

    pub async fn replace_segments(
        &self,
        download_id: &str,
        segments: &[SegmentRecord],
    ) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM download_segments WHERE download_id = ?")
            .bind(download_id)
            .execute(&mut *tx)
            .await?;

        for seg in segments {
            sqlx::query(
                r#"
                INSERT INTO download_segments (
                    download_id, segment_index, start_byte, end_byte, downloaded_bytes, done
                ) VALUES (?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(download_id)
            .bind(seg.segment_index)
            .bind(seg.start_byte as i64)
            .bind(seg.end_byte.map(|v| v as i64))
            .bind(seg.downloaded_bytes as i64)
            .bind(if seg.done { 1 } else { 0 })
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn update_segment_progress(
        &self,
        download_id: &str,
        segment_index: i64,
        downloaded_bytes: u64,
        done: bool,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "UPDATE download_segments SET downloaded_bytes = ?, done = ? WHERE download_id = ? AND segment_index = ?",
        )
        .bind(downloaded_bytes as i64)
        .bind(if done { 1 } else { 0 })
        .bind(download_id)
        .bind(segment_index)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn upsert_segment(
        &self,
        download_id: &str,
        seg: &SegmentRecord,
    ) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;
        let updated = sqlx::query(
            r#"
            UPDATE download_segments
            SET start_byte = ?, end_byte = ?, downloaded_bytes = ?, done = ?
            WHERE download_id = ? AND segment_index = ?
            "#,
        )
        .bind(seg.start_byte as i64)
        .bind(seg.end_byte.map(|v| v as i64))
        .bind(seg.downloaded_bytes as i64)
        .bind(if seg.done { 1 } else { 0 })
        .bind(download_id)
        .bind(seg.segment_index)
        .execute(&mut *tx)
        .await?;

        if updated.rows_affected() == 0 {
            sqlx::query(
                r#"
                INSERT INTO download_segments (
                    download_id, segment_index, start_byte, end_byte, downloaded_bytes, done
                ) VALUES (?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(download_id)
            .bind(seg.segment_index)
            .bind(seg.start_byte as i64)
            .bind(seg.end_byte.map(|v| v as i64))
            .bind(seg.downloaded_bytes as i64)
            .bind(if seg.done { 1 } else { 0 })
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn list_segments(
        &self,
        download_id: &str,
    ) -> Result<Vec<SegmentRecord>, StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT segment_index, start_byte, end_byte, downloaded_bytes, done
            FROM download_segments
            WHERE download_id = ?
            ORDER BY segment_index ASC
            "#,
        )
        .bind(download_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SegmentRecord {
                segment_index: r.get("segment_index"),
                start_byte: r.get::<i64, _>("start_byte").max(0) as u64,
                end_byte: r.get::<Option<i64>, _>("end_byte").map(|v| v.max(0) as u64),
                downloaded_bytes: r.get::<i64, _>("downloaded_bytes").max(0) as u64,
                done: r.get::<i64, _>("done") != 0,
            })
            .collect())
    }

    pub async fn get_download(&self, id: &str) -> Result<Option<DownloadProgress>, StorageError> {
        let row = sqlx::query(
            r#"
            SELECT id, url, filename, destination, downloaded_bytes, total_bytes,
                   connections, priority, status, error, wifi_only, source_page, media_type
            FROM downloads WHERE id = ?
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| row_to_progress(&r)))
    }

    pub async fn list_downloads(&self) -> Result<Vec<DownloadProgress>, StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT id, url, filename, destination, downloaded_bytes, total_bytes,
                   connections, priority, status, error, wifi_only, source_page, media_type
            FROM downloads
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_progress).collect())
    }

    pub async fn delete_download(&self, id: &str) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM downloads WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_settings(&self, default_dest: &str) -> Result<AppSettings, StorageError> {
        let rows = sqlx::query("SELECT key, value FROM settings")
            .fetch_all(&self.pool)
            .await?;

        let mut settings = AppSettings {
            default_destination: default_dest.to_string(),
            max_concurrent_downloads: 3,
            default_connections: 16,
            global_speed_limit_bps: 0,
            proxy_url: None,
            background_downloads_enabled: true,
            live_progress_notifications: true,
            completion_notifications: true,
            wifi_only: false,
            speed_preset: Some("balanced".to_string()),
            transfer_destination: String::new(),
        };

        for row in rows {
            let k: String = row.get("key");
            let v: String = row.get("value");
            match k.as_str() {
                "default_destination" => settings.default_destination = v,
                "max_concurrent_downloads" => {
                    if let Ok(n) = v.parse::<u8>() {
                        settings.max_concurrent_downloads = n.max(1);
                    }
                }
                "default_connections" => {
                    if let Ok(n) = v.parse::<u8>() {
                        settings.default_connections = n.clamp(1, 32);
                    }
                }
                "global_speed_limit_bps" => {
                    if let Ok(n) = v.parse::<u64>() {
                        settings.global_speed_limit_bps = n;
                    }
                }
                "proxy_url" if !v.trim().is_empty() => {
                    settings.proxy_url = Some(v);
                }
                "background_downloads_enabled" => {
                    settings.background_downloads_enabled = v != "false" && v != "0";
                }
                "live_progress_notifications" => {
                    settings.live_progress_notifications = v != "false" && v != "0";
                }
                "completion_notifications" => {
                    settings.completion_notifications = v != "false" && v != "0";
                }
                "wifi_only" => {
                    settings.wifi_only = v == "true" || v == "1";
                }
                "speed_preset" if !v.trim().is_empty() => {
                    settings.speed_preset = Some(v);
                }
                "transfer_destination" => {
                    settings.transfer_destination = v;
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    pub async fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        let pairs = [
            ("default_destination", settings.default_destination.clone()),
            (
                "max_concurrent_downloads",
                settings.max_concurrent_downloads.to_string(),
            ),
            (
                "default_connections",
                settings.default_connections.to_string(),
            ),
            (
                "global_speed_limit_bps",
                settings.global_speed_limit_bps.to_string(),
            ),
            ("proxy_url", settings.proxy_url.clone().unwrap_or_default()),
            (
                "background_downloads_enabled",
                settings.background_downloads_enabled.to_string(),
            ),
            (
                "live_progress_notifications",
                settings.live_progress_notifications.to_string(),
            ),
            (
                "completion_notifications",
                settings.completion_notifications.to_string(),
            ),
            ("wifi_only", settings.wifi_only.to_string()),
            (
                "speed_preset",
                settings
                    .speed_preset
                    .clone()
                    .unwrap_or_else(|| "balanced".to_string()),
            ),
            (
                "transfer_destination",
                settings.transfer_destination.clone(),
            ),
        ];
        let mut tx = self.pool.begin().await?;
        for (k, v) in pairs {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(k)
            .bind(v)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn upsert_saved_torrent(&self, t: &SavedTorrent) -> Result<(), StorageError> {
        sqlx::query(
            r#"
            INSERT INTO torrents (info_hash, source, name, destination, status, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(info_hash) DO UPDATE SET
                source = excluded.source,
                name = excluded.name,
                destination = excluded.destination,
                status = excluded.status
            "#,
        )
        .bind(&t.info_hash)
        .bind(&t.source)
        .bind(&t.name)
        .bind(&t.destination)
        .bind(&t.status)
        .bind(chrono_now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_saved_torrents(&self) -> Result<Vec<SavedTorrent>, StorageError> {
        let rows = sqlx::query(
            "SELECT info_hash, source, name, destination, status FROM torrents ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| SavedTorrent {
                info_hash: r.get("info_hash"),
                source: r.get("source"),
                name: r.get("name"),
                destination: r.get("destination"),
                status: r.get("status"),
            })
            .collect())
    }

    pub async fn delete_saved_torrent(&self, info_hash: &str) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM torrents WHERE info_hash = ?")
            .bind(info_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn update_saved_torrent_status(
        &self,
        info_hash: &str,
        status: &str,
    ) -> Result<(), StorageError> {
        sqlx::query("UPDATE torrents SET status = ? WHERE info_hash = ?")
            .bind(status)
            .bind(info_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reset_interrupted_downloads(&self) -> Result<(), StorageError> {
        sqlx::query(
            "UPDATE downloads SET status = 'paused', updated_at = ? WHERE status IN ('downloading', 'connecting')",
        )
        .bind(chrono_now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn save_download_headers(
        &self,
        download_id: &str,
        headers_json: &str,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO download_headers (download_id, headers_json) VALUES (?, ?) ON CONFLICT(download_id) DO UPDATE SET headers_json = excluded.headers_json",
        )
        .bind(download_id)
        .bind(headers_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_download_headers(
        &self,
        download_id: &str,
    ) -> Result<Option<String>, StorageError> {
        let row = sqlx::query("SELECT headers_json FROM download_headers WHERE download_id = ?")
            .bind(download_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get("headers_json")))
    }

    pub async fn add_bookmark(&self, url: &str, title: &str) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO browser_bookmarks (url, title, created_at) VALUES (?, ?, ?) ON CONFLICT(url) DO UPDATE SET title = excluded.title",
        )
        .bind(url)
        .bind(title)
        .bind(chrono_now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_bookmarks(&self) -> Result<Vec<(String, String)>, StorageError> {
        let rows = sqlx::query("SELECT url, title FROM browser_bookmarks ORDER BY created_at DESC")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get("url"), r.get("title")))
            .collect())
    }

    pub async fn remove_bookmark(&self, url: &str) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM browser_bookmarks WHERE url = ?")
            .bind(url)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn add_history(&self, url: &str, title: &str) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO browser_history (url, title, visited_at) VALUES (?, ?, ?) ON CONFLICT(url) DO UPDATE SET title = excluded.title, visited_at = excluded.visited_at",
        )
        .bind(url)
        .bind(title)
        .bind(chrono_now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_history(&self) -> Result<Vec<(String, String)>, StorageError> {
        let rows =
            sqlx::query("SELECT url, title FROM browser_history ORDER BY visited_at DESC LIMIT 50")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get("url"), r.get("title")))
            .collect())
    }

    pub async fn clear_history(&self) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM browser_history")
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn row_to_progress(row: &sqlx::sqlite::SqliteRow) -> DownloadProgress {
    let downloaded_bytes = row.get::<i64, _>("downloaded_bytes").max(0) as u64;
    let total_bytes = row
        .get::<Option<i64>, _>("total_bytes")
        .map(|v| v.max(0) as u64);
    let percentage = total_bytes.and_then(|tot| {
        if tot > 0 {
            Some(((downloaded_bytes as f64 / tot as f64) * 100.0).min(100.0))
        } else {
            None
        }
    });
    let filename: String = row.get("filename");
    let category = infer_category(&filename);
    DownloadProgress {
        id: row.get("id"),
        url: row.get("url"),
        filename,
        destination: row.get("destination"),
        downloaded_bytes,
        total_bytes,
        speed_bytes_per_second: 0,
        eta_seconds: None,
        percentage,
        connections: row.get::<i64, _>("connections").clamp(1, 32) as u8,
        priority: match row.get::<i64, _>("priority") {
            0 => DownloadPriority::Low,
            2 => DownloadPriority::High,
            _ => DownloadPriority::Normal,
        },
        category,
        status: parse_status(row.get::<String, _>("status").as_str()),
        error: row.get("error"),
        media_type: row.try_get("media_type").ok().flatten(),
        parts_done: None,
        parts_total: None,
        duration_secs: None,
        resolution: None,
        source_page: row.try_get("source_page").ok().flatten(),
        date_added: None,
        wifi_only: row.try_get::<i64, _>("wifi_only").unwrap_or(0) != 0,
        can_resume: None,
    }
}

fn parse_status(raw: &str) -> DownloadStatus {
    match raw {
        "queued" => DownloadStatus::Queued,
        "connecting" => DownloadStatus::Connecting,
        "downloading" => DownloadStatus::Downloading,
        "paused" => DownloadStatus::Paused,
        "completed" => DownloadStatus::Completed,
        "failed" => DownloadStatus::Failed,
        "cancelled" => DownloadStatus::Cancelled,
        _ => DownloadStatus::Queued,
    }
}

fn chrono_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stores_and_recovers_downloads_and_segments() {
        let tmp = std::env::temp_dir().join(format!("adm-test-{}.db", uuid::Uuid::new_v4()));
        let repo = StorageRepository::connect(&tmp).await.unwrap();

        let item = DownloadProgress {
            id: "dl-1".into(),
            url: "https://example.com/file.zip".into(),
            filename: "file.zip".into(),
            destination: "/tmp/file.zip".into(),
            downloaded_bytes: 512,
            total_bytes: Some(1024),
            speed_bytes_per_second: 0,
            eta_seconds: None,
            percentage: Some(50.0),
            connections: 8,
            priority: DownloadPriority::High,
            category: infer_category("file.zip"),
            status: DownloadStatus::Paused,
            error: None,
            media_type: None,
            parts_done: None,
            parts_total: None,
            duration_secs: None,
            resolution: None,
            source_page: None,
            date_added: None,
            wifi_only: false,
            can_resume: None,
        };

        repo.upsert_download(&item).await.unwrap();
        repo.set_validators("dl-1", Some("\"v1\""), None)
            .await
            .unwrap();
        repo.replace_segments(
            "dl-1",
            &[
                SegmentRecord {
                    segment_index: 0,
                    start_byte: 0,
                    end_byte: Some(511),
                    downloaded_bytes: 512,
                    done: true,
                },
                SegmentRecord {
                    segment_index: 1,
                    start_byte: 512,
                    end_byte: Some(1023),
                    downloaded_bytes: 0,
                    done: false,
                },
            ],
        )
        .await
        .unwrap();

        let list = repo.list_downloads().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].filename, "file.zip");
        let segs = repo.list_segments("dl-1").await.unwrap();
        assert_eq!(segs.len(), 2);
        assert!(segs[0].done);
        let vals = repo.get_validators("dl-1").await.unwrap();
        assert_eq!(vals.etag.as_deref(), Some("\"v1\""));

        let _ = std::fs::remove_file(&tmp);
    }
}
