# Advanced Download Manager

Modular cross-platform download platform built with **Tauri 2 + React + TypeScript + Tailwind CSS + Rust + SQLite**.

## Architecture (Phases 1–8 Complete)

- `crates/shared-types` — Shared typed contracts (`DownloadRequest`, `DownloadProgress`, `AppSettings`).
- `crates/security` — URL scheme validation, filename sanitization, path traversal guard.
- `crates/storage` — SQLite + `sqlx` migrations (`downloads`, `download_segments`, `settings`, `activity_logs`) with atomic segment recovery.
- `crates/network-engine` — `reqwest` HTTP client, `Range` probing, proxy support, exponential backoff, and token-bucket `SpeedLimiter`.
- `crates/download-engine` — Multi-connection HTTP downloader (1–32 parts), single-connection fallback, pause/resume/cancel, and `ETag`/`Last-Modified` validation.
- `crates/scheduler` — Priority queue & concurrency limits.
- `crates/media-engine` — HLS `.m3u8` & DASH `.mpd` manifest parsers, page link scanner, and `ffmpeg` remuxer.
- `crates/drm-diagnostics` — CENC/PSSH/Widevine/PlayReady/ClearKey/FairPlay protection classification.
- `crates/browser-bridge` — Native Messaging host (`adm-native-host`) for Chrome, Edge, and Firefox extensions.
- `crates/telemetry` — Diagnostic events & sensitive credential redaction.
- `apps/extensions/` — Shared WebExtension (`background.js`) + Chromium MV3 & Firefox manifests.
- `apps/desktop/` — Tauri 2 desktop & Android app with React UI (Home, Downloads, Media Grabber, Integrated Browser, DRM Diagnostics, Settings).

## Building & Testing

### 1. Run Rust Tests & Frontend Build
```bash
cargo test --workspace --exclude desktop-app
npm install
npm run build
```

### 2. Build for Windows 11
On Windows 11 (with Rust, Node.js 20+, and MSVC Build Tools):
```powershell
npm install
npm run tauri:build
```
Also build the Native Messaging host binary for browser extensions:
```powershell
cargo build --release -p browser-bridge
```

### 3. Build for Android
On a machine with Android SDK/NDK and Rust Android targets:
```bash
npm run tauri:android:init
npm run tauri:android:build
```

## Behavior notes (fixed)

- **Magnet / `.torrent` links are torrents, not web pages or capturable media.** Pasting a magnet in the main tab, opening one on a browsed page, or picking one from the capture area adds it through the torrent engine (`add_torrent`). They are never listed as "captured files".
- **Media auto-capture only captures real media** (played `video`/`audio`, `source`/`track` srcs, HLS/DASH manifests and stream URLs, subtitle, PDF, document and archive links). Torrents, ordinary page links and ad URLs are ignored by the capture scanner.
- **Captured items** (⬇ badge in the browser) can be analyzed (HLS/DASH) or queued for download; magnet/torrent rows are routed to the Transfers view.
- **The Android app no longer pops the "don't ask again" style POST_NOTIFICATIONS permission dialog on launch**; notification permission is declared in the manifest only.
- **Android builds** compile warning-free: the `download_and_mux_with_ffmpeg` import is gated to non-Android targets, the foreground service Kotlin templates are import-complete, and the MainActivity lifecycle fix (`super.onCreate()` before `enableEdgeToEdge()`) is applied.
- **Single branch**: all work is merged into `main`; the temporary `fix-all-bugs` branch has been removed.
