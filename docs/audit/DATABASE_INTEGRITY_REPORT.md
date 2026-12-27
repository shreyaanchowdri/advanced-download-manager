# Database Integrity Report

## Scope
Audit of SQLite schema (`crates/storage/migrations/0001_init.sql`, `0002_indexes.sql`) and `StorageRepository` (`crates/storage/src/lib.rs`).

## Findings & Remediations
1. **High — Missing WAL Mode & Query Indexes:**
   - *Finding:* SQLite opened in default rollback journal mode without indexes on `download_segments(download_id)` or `downloads(status, created_at)`.
   - *Fix:* Enabled `PRAGMA journal_mode = WAL;` and `PRAGMA synchronous = NORMAL;` on connect, and added `0002_indexes.sql` (`idx_downloads_status_created`, `idx_segments_download_id`, `idx_activity_logs_created`).
2. **Crash Recovery Design:**
   - Active `downloading` records are recovered as `paused` on startup (`parse_status`).
   - Segment byte offsets are verified against actual `.part<idx>` file sizes on disk before resuming.
   - All queries use parameterized `sqlx::query(...).bind(...)`.
