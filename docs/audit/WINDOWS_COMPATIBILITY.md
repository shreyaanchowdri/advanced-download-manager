# Windows Compatibility Report

## Scope
Evaluation of Windows 11 desktop target (`apps/desktop`, `crates/browser-bridge`, `apps/extensions/chromium`, `apps/extensions/firefox`).

## Implementation Status
- **Framework:** Tauri 2 + Microsoft WebView2 + React + TypeScript + Rust.
- **Native Messaging:** `adm-native-host` binary (`crates/browser-bridge`) + MV3/Firefox extension manifests.
- **Build Config:** `apps/desktop/src-tauri/tauri.conf.json` configured for bundling.

## Remaining Limitations & Environmental Constraints
- Native Windows `.exe` / `.msi` compilation and WebView2 runtime testing could not be executed in this Linux VM; must be run on Windows 11 x64/ARM64 via `npm run tauri:build`.
- System tray integration, clipboard watcher, Windows Defender code-signing, and automatic extension registry installation are not yet implemented.
