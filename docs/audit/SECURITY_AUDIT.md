# Security Audit

## Scope
Threat-model review of URL parsing, filesystem path safety, redirects, SQLite queries, WebExtensions Native Messaging, DRM boundaries, and diagnostic logging.

## Findings & Remediations
1. **High — Redirect Scheme & Hop Limit (`crates/network-engine/src/lib.rs`):**
   - *Finding:* Default `reqwest` redirect policy did not explicitly reject non-HTTP(S) redirect targets.
   - *Fix:* Configured `reqwest::redirect::Policy::custom` (max 10 hops, `http`/`https` only).
2. **High — Multi-Token & Header Redaction (`crates/telemetry/src/lib.rs`):**
   - *Finding:* `redact_sensitive` previously redacted only the first occurrence per key and failed on `Cookie: sid=xyz` / `Authorization: Bearer ...` spacing.
   - *Fix:* Updated to loop over all occurrences, skip header colon whitespace, and redact `Bearer ` before `Authorization:`. Verified by `redacts_all_tokens_and_headers_in_diagnostic_logs`.
3. **High — Filename Collision & Path Traversal (`crates/security/src/lib.rs`, `crates/download-engine/src/lib.rs`):**
   - *Finding:* `create_job` could overwrite an existing file with the same name.
   - *Fix:* Added collision deduplication (`report (1).pdf`) while preserving `safe_destination_path` traversal guards. Verified by regression test `prevents_silent_overwrite_on_filename_collision`.
4. **Dependency Audit:** `npm audit` reported **0 vulnerabilities** across 176 packages.

## Remaining Limitations
- `apps/extensions/chromium/com.adm.native_host.json` contains a placeholder `REPLACE_WITH_EXTENSION_ID` that must be populated at Windows packaging time.
- Private-IP SSRF filtering is not yet enforced for user-supplied local LAN URLs (intentional for local test servers; should be opt-in for remote untrusted links).
