# Test Coverage Report

## Executed Automated Tests (Verified)
Command: `cargo test --workspace --exclude desktop-app` — **16 passed, 0 failed, 0 warnings**:
- `download-engine` (6 tests): `splits_ranges_accurately`, `downloads_multipart_and_verifies_bytes`, `falls_back_to_single_connection_without_range`, `rejects_unsafe_resume_when_etag_changes`, `prevents_silent_overwrite_on_filename_collision`, `rejects_non_http_urls_before_network`.
- `media-engine` (2 tests): `parses_hls_master_qualities_and_audio`, `detects_cenc_drm_in_dash_mpd`.
- `security` (2 tests): `rejects_non_http_schemes`, `prevents_path_traversal_in_filenames`.
- `storage` (1 test): `stores_and_recovers_downloads_and_segments`.
- `network-engine` (1 test): `speed_limiter_throttles_bytes`.
- `drm-diagnostics` (1 test): `identifies_widevine_and_clearkey_uuids`.
- `browser-bridge` (1 test): `round_trips_native_messaging_frame`.
- `telemetry` (1 test): `redacts_all_tokens_and_headers_in_diagnostic_logs`.
- `torrent-engine` (1 test): `validates_magnet_and_torrent_sources`.

Frontend build: `npm run build` (`tsc && vite build`) — **passed**.
Dependency audit: `npm audit` — **0 vulnerabilities**.

## Untested Scenarios (Environmental Limitations)
- Tauri GUI (`desktop-app`), Windows 11 installer/WebView2 E2E, Android APK/Foreground Service, and 100 GB sustained disk-full tests require native Windows/Android environments.
