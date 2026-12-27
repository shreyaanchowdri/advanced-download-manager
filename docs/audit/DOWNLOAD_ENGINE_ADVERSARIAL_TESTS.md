# Download Engine Adversarial Tests Report

## Environment
- **OS / Toolchain:** Linux x86_64, `rustc 1.100.0`, Tokio local `TcpListener` mock HTTP servers.
- **Command Executed:** `cargo test --workspace --exclude desktop-app -- --nocapture`

## Adversarial Test Matrix

| Test ID | Environment | Procedure | Expected Result | Actual Result | Evidence | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| ADV-01 | Linux / Tokio TCP | Resume with `.part0` on disk; server returns `200 OK` instead of `206` | Reset segment to 0, produce exact payload | Exact 64 KB match, `Completed` | `adv_01_server_returns_200_instead_of_206_on_resume` | **PASS** |
| ADV-02 | Linux / Tokio TCP | Server claims `Content-Length: 32768`, sends `1024` bytes | Reject completion, mark `Failed` | Returned error, status = `Failed` | `adv_02_truncated_body_fails_integrity_check` | **PASS** |
| ADV-03 | Linux / Tokio TCP | Server omits `Content-Length` & `Accept-Ranges` | Fallback to 1 connection, complete | Exact 16 KB match, `Completed` | `adv_03_unknown_content_length_downloads_cleanly` | **PASS** |
| ADV-04 | Linux / Tokio TCP | `Last-Modified` changes between pause and resume | Reject unsafe resume, mark `Failed` | Returned error, status = `Failed` | `adv_04_changed_last_modified_rejects_resume` | **PASS** |
| ADV-05 | Linux / Tokio TCP | Infinite `302` loop & `302 -> file:///etc/passwd` | Block >10 hops & non-HTTP(S) redirect | Both failed cleanly | `adv_05_redirect_loop_and_file_scheme_redirect_blocked` | **PASS** |
| ADV-06 | Linux / Tokio TCP | Server returns `429`, then `500`, then `200` | Retry with backoff, recover & complete | Recovered on 3rd attempt, exact bytes | `adv_06_retries_on_http_500_and_429_and_recovers` | **PASS** |
| ADV-07 | Linux / Tokio TCP | Server changes `ETag` (`"v1"` -> `"v2"`) on resume | Reject unsafe resume, mark `Failed` | Returned error, status = `Failed` | `rejects_unsafe_resume_when_etag_changes` | **PASS** |
| ADV-08 | Linux / Tokio TCP | Server returns `Accept-Ranges: bytes` + `206` (multi-part) | Split into 4 ranges, merge byte-exact | Exact 512 KB match | `downloads_multipart_and_verifies_bytes` | **PASS** |
| ADV-09 | Linux / Tokio TCP | Server returns `Accept-Ranges: none` | Fallback to 1 connection | `connections == 1`, exact 128 KB match | `falls_back_to_single_connection_without_range` | **PASS** |
| ADV-10 | Linux / Tokio TCP | Multi-part segment (`start_byte > 0`) receives `200 OK` | Reject segment to prevent 4x file corruption | Rejected with `Server ignored Range header` | Fixed in `download_segment_once` (`lib.rs`) | **PASS** |
