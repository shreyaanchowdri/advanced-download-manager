# Security Regression Report

## Executed Security Tests

| Test ID | Environment | Procedure | Expected Result | Actual Result | Evidence | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| SEC-01 | Linux / Rust | Fuzz `validate_download_url` (`""`, `javascript:`, `data:`, `file://`, `ftp://`, IPv6 `[::1]`) & `safe_destination_path` (`../../`, `..\\`, `\0`, `...`, reserved chars) | Non-HTTP(S) rejected; IPv6 allowed; all filenames contained inside `base_dir` | All assertions passed | `sec_01_fuzzes_urls_and_filenames`, `security::tests` | **PASS** |
| SEC-02 | Linux / Rust | Create colliding `report.pdf` when `report.pdf` exists | Deduplicate to `report (1).pdf`, preserve original | Original untouched, new job = `report (1).pdf` | `prevents_silent_overwrite_on_filename_collision` | **PASS** |
| SEC-03 | Linux / Rust | `302 -> file:///etc/passwd` and infinite `302` loop | Redirect policy blocks non-HTTP(S) & >10 hops | Both failed cleanly | `adv_05_redirect_loop_and_file_scheme_redirect_blocked` | **PASS** |
| SEC-04 | Linux / Rust | Redact multiple `token=`, `key=`, `Bearer `, `Cookie:` in one log string | All sensitive values replaced with `[REDACTED]` | All 4 secrets redacted | `redacts_all_tokens_and_headers_in_diagnostic_logs` | **PASS** |
| SEC-05 | Linux / Rust | Round-trip Native Messaging 4-byte LE frame | Validated JSON framing without buffer overflow | Exact round-trip match | `round_trips_native_messaging_frame` | **PASS** |
| SEC-06 | Linux / Rust | Inspect CENC/PSSH/Widevine/ClearKey MPD | Identify DRM without attempting key extraction | `DrmProtectedMedia` detected, download refused | `identifies_widevine_and_clearkey_uuids`, `detects_cenc_drm_in_dash_mpd` | **PASS** |
| SEC-07 | Linux / npm | Run `npm audit` across workspace | Zero known JS vulnerabilities | 0 vulnerabilities (176 packages) | `npm audit --json` | **PASS** |
