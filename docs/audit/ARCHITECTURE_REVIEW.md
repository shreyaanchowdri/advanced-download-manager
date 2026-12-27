# Architecture Review

## Scope
Review of workspace modularity, dependency direction, SOLID principles, and platform independence across `crates/*` and `apps/*`.

## Dependency Map
- `shared-types` -> (no internal deps)
- `security` -> (no internal deps)
- `telemetry` -> (no internal deps)
- `drm-diagnostics` -> (no internal deps)
- `scheduler` -> `shared-types`
- `storage` -> `shared-types`
- `network-engine` -> (no internal deps)
- `media-engine` -> `network-engine`, `drm-diagnostics`
- `torrent-engine` -> `shared-types`
- `download-engine` -> `shared-types`, `network-engine`, `security`, `storage`
- `browser-bridge` -> `shared-types`, `security`, `storage`, `download-engine`
- `apps/desktop/src-tauri` -> orchestrates all engines via Tauri 2 IPC

## Findings
- **Zero Circular Dependencies:** Verified by Cargo workspace compilation.
- **Platform Independence:** Windows and Android share the core Rust crates without requiring a cloud backend or cross-device dependency.
- **Remaining Architectural Debt:** `crates/scheduler` (`DownloadScheduler`) is implemented but not yet wired as a background dispatcher in `apps/desktop/src-tauri/src/lib.rs` to enforce `max_concurrent_downloads` globally across queued jobs.
