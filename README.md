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
