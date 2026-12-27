# Download Engine Audit

## Scope
Audit of `crates/download-engine/src/lib.rs` covering HTTP probing, byte-range splitting, state transitions, pause/resume, ETag validation, and post-merge integrity.

## Findings & Remediations
1. **High — Missing Post-Merge Length Verification:**
   - *Finding:* After merging `.part` files, `execute_download_inner` set `total_bytes = meta.len()` without comparing against the expected `Content-Length`.
   - *Fix:* Added explicit `actual_len != expected` check before marking `DownloadStatus::Completed`.
2. **Verified Behaviours (via Local TCP Test Server):**
   - Multi-connection Range download & byte-for-byte integrity (`downloads_multipart_and_verifies_bytes`).
   - Single-connection fallback when server returns `Accept-Ranges: none` (`falls_back_to_single_connection_without_range`).
   - Safe failure when `ETag` changes between pause and resume (`rejects_unsafe_resume_when_etag_changes`).
   - Range splitting math `ChunkSize = ceil(S / N)` (`splits_ranges_accurately`).

## Remaining Limitations
- `DownloadRequest.headers` is present in the contract but not yet forwarded in `download_segment_once`.
- `DownloadScheduler` concurrency cap (`max_concurrent_downloads`) is not yet enforced in the Tauri command spawner.
