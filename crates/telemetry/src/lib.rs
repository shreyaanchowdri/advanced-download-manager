use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticEvent {
    pub timestamp_ms: u64,
    pub level: String,
    pub component: String,
    pub message: String,
}

/// Redacts all occurrences of sensitive query tokens, bearer credentials, or cookies from logs.
pub fn redact_sensitive(input: &str) -> String {
    let mut out = input.to_string();
    for key in [
        "token=",
        "key=",
        "auth=",
        "signature=",
        "Bearer ",
        "Authorization:",
        "Cookie:",
    ] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = out[search_from..].find(key) {
            let abs_idx = search_from + rel_idx;
            let mut val_start = abs_idx + key.len();
            while out[val_start..].starts_with(' ') || out[val_start..].starts_with('\t') {
                val_start += 1;
            }
            let rest = &out[val_start..];
            let val_end_rel = rest
                .find(&['&', '#', '"', '\'', ')', ',', ' ', '\r', '\n', ';'][..])
                .unwrap_or(rest.len());
            let prefix = &out[..val_start];
            let suffix = &rest[val_end_rel..];
            out = format!("{prefix}[REDACTED]{suffix}");
            search_from = val_start + "[REDACTED]".len();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_all_tokens_and_headers_in_diagnostic_logs() {
        let raw = "GET https://cdn.example.com/file.mp4?token=secret123&key=abc456 Authorization: Bearer tok999 Cookie: sid=xyz";
        let clean = redact_sensitive(raw);
        assert!(!clean.contains("secret123"));
        assert!(!clean.contains("abc456"));
        assert!(!clean.contains("tok999"));
        assert!(!clean.contains("sid=xyz"));
        assert!(clean.contains("token=[REDACTED]&key=[REDACTED]"));
    }
}
