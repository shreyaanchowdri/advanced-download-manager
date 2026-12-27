# Windows Release Verification Report

## Package & Release Checklist

| Gate ID | Item | Status | Notes / Action Required on Windows 11 |
| :--- | :--- | :--- | :--- |
| WIN-REL-01 | `tauri.conf.json` bundle & CSP config | **PASS** | Configured in `apps/desktop/src-tauri/tauri.conf.json`. |
| WIN-REL-02 | NSIS / MSI Installer generation (`npm run tauri:build`) | **BLOCKED** | Must be built on Windows 11 x64/ARM64 with MSVC & WebView2. |
| WIN-REL-03 | Authenticode Digital Signature | **NOT TESTED** | Requires Windows code-signing certificate (`signtool.exe`). |
| WIN-REL-04 | Native Messaging Host (`adm-native-host.exe`) | **PARTIAL** | Rust crate `browser-bridge` compiles & passes tests on Linux; must be built on Windows and registered in Windows Registry (`HKCU\Software\Google\Chrome\NativeMessagingHosts\com.adm.native_host`). |
| WIN-REL-05 | Clean-machine Install, Upgrade, Rollback, Uninstall | **BLOCKED** | Requires Windows 11 test VM or physical machine. |
