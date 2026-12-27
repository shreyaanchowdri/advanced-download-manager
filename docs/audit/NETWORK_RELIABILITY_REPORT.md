# Network Reliability Report

## Scope
Audit of `crates/network-engine/src/lib.rs` and retry/timeout/redirect/proxy handling.

## Findings & Remediations
1. **Range Probe Fallback:** Uses `HEAD` followed by `GET Range: bytes=0-0` when `HEAD` is blocked or omits `Accept-Ranges`, verifying `206 Partial Content` + `Content-Range`.
2. **Redirect Hardening:** Added `reqwest::redirect::Policy::custom` capping hops at 10 and blocking non-HTTP(S) redirect schemes.
3. **Retry & Backoff:** Transient `5xx`/`429`/`408` and network errors retry up to 3 times per segment with bounded exponential backoff + jitter (`backoff_duration`) and `parse_retry_after` helper.

## Remaining Limitations
- Changing `proxy_url` in Settings saves to SQLite but does not hot-reload the `NetworkClient` instance inside `DownloadEngine` until app restart.
- `parse_retry_after` is implemented as a helper but not yet wired directly into `download_segment` on HTTP 429 responses.
