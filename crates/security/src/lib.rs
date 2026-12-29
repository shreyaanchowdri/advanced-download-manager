use std::path::{Component, Path, PathBuf};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("unsupported URL scheme '{0}' (only http and https are allowed)")]
    UnsupportedScheme(String),
    #[error("unsafe or invalid destination path")]
    UnsafePath,
}

/// Validates that a URL is well-formed and uses http or https.
pub fn validate_download_url(raw: &str) -> Result<Url, SecurityError> {
    let parsed = Url::parse(raw.trim()).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(SecurityError::UnsupportedScheme(other.to_string())),
    }
}

/// Sanitizes an untrusted filename so it cannot escape the target directory.
pub fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<'
            | '>'
            | ':'
            | '"'
            | '/'
            | '\\'
            | '|'
            | '?'
            | '*'
            | '\0'..='\x1f'
            | '\x7f'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => '_',
            _ => c,
        })
        .collect();
    let clean_trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let truncated: String = if clean_trimmed.chars().count() > 180 {
        if let Some(dot_idx) = clean_trimmed.rfind('.') {
            let ext = &clean_trimmed[dot_idx..];
            let ext_chars = ext.chars().count();
            if ext_chars > 1 && ext_chars <= 16 {
                let keep_stem = 180usize.saturating_sub(ext_chars);
                let stem_part: String = clean_trimmed[..dot_idx].chars().take(keep_stem).collect();
                format!("{stem_part}{ext}")
            } else {
                clean_trimmed.chars().take(180).collect()
            }
        } else {
            clean_trimmed.chars().take(180).collect()
        }
    } else {
        clean_trimmed.to_string()
    };
    let trimmed = truncated.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        return "download.bin".to_string();
    }
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_uppercase();
    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// Resolves a safe destination file path inside `base_dir`, preventing path traversal.
pub fn safe_destination_path(base_dir: &Path, filename: &str) -> Result<PathBuf, SecurityError> {
    let safe_name = sanitize_filename(filename);
    let candidate = Path::new(&safe_name);
    if candidate
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(SecurityError::UnsafePath);
    }
    Ok(base_dir.join(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_http_schemes() {
        assert!(validate_download_url("file:///etc/passwd").is_err());
        assert!(validate_download_url("javascript:alert(1)").is_err());
        assert!(validate_download_url("https://example.com/file.zip").is_ok());
    }

    #[test]
    fn prevents_path_traversal_in_filenames() {
        let base = Path::new("/tmp/downloads");
        let safe = safe_destination_path(base, "../../etc/passwd").unwrap();
        assert_eq!(safe.parent(), Some(base));
        assert_eq!(safe, Path::new("/tmp/downloads/_.._etc_passwd"));
    }
}
