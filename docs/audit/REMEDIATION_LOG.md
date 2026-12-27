# Remediation Log

| ID | Severity | Component | Defect | Remediation | Verification |
| :--- | :--- | :--- | :--- | :--- | :--- |
| REM-01 | High | `crates/download-engine` | Silent overwrite on filename collision | Added `(1)`, `(2)` deduplication checking target and `.part0` | `prevents_silent_overwrite_on_filename_collision` (pass) |
| REM-02 | High | `crates/download-engine` | No post-merge `Content-Length` verification | Added `actual_len != expected` check before `Completed` | Compiled & verified in `downloads_multipart_and_verifies_bytes` |
| REM-03 | High | `crates/telemetry` | `redact_sensitive` only redacted first match and failed on colon spaces | Looped all matches, skipped whitespace after headers, ordered `Bearer ` first | `redacts_all_tokens_and_headers_in_diagnostic_logs` (pass) |
| REM-04 | High | `crates/storage` | Missing SQLite WAL mode & table indexes | Enabled `WAL` + `NORMAL` sync and added `0002_indexes.sql` | `stores_and_recovers_downloads_and_segments` (pass) |
| REM-05 | Medium | `crates/network-engine` | Unbounded redirect scheme & no jitter in backoff | Added `Policy::custom` (HTTP/HTTPS only, max 10) + jittered backoff + `parse_retry_after` | `cargo test --workspace --exclude desktop-app` (pass) |
