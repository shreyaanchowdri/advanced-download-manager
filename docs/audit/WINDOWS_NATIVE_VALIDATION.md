# Windows Native Validation Report

## Environment
- **Audit Host:** Linux x86_64 (`rustc 1.100.0`, `node v22.23.5`).
- **Windows 11 Native Environment:** **Not available in this VM** (no Windows SDK, MSVC, or WebView2 Runtime).

## Test Matrix

| Test ID | Environment | Procedure | Expected Result | Actual Result | Evidence | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| WIN-01 | Linux VM | Inspect `apps/desktop/src-tauri/tauri.conf.json`, `Cargo.toml`, `capabilities/default.json` | Valid Tauri 2 config & restrictive capabilities | Validated on disk | `tauri.conf.json`, `capabilities/default.json` | **PASS** (Source) |
| WIN-02 | Windows 11 x64 | Install MSVC + WebView2, run `npm install && npm run tauri:build` | Produces `.exe` / `.msi` installer | Not executed (no Windows host) | `BLOCKED` by Linux environment | **BLOCKED** |
| WIN-03 | Windows 11 x64 | Launch app, test all tabs, pause/resume, sleep/hibernation, upgrade & uninstall | Clean UI, Event Viewer error-free | Not executed | `BLOCKED` by Linux environment | **BLOCKED** |

## Exact Windows 11 Validation Commands
```powershell
rustup target add x86_64-pc-windows-msvc
npm install
npm run tauri:build
cargo build --release -p browser-bridge
```
