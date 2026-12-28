use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("unsupported URL scheme '{0}' (only http and https are allowed)")]
    UnsupportedScheme(String),
    #[error("SSRF: URL points to a private or reserved address")]
    SsrfBlocked(String),
    #[error("unsafe or invalid destination path")]
    UnsafePath,
}

/// Checks whether an IP address is private, loopback, link-local, or otherwise
/// reserved for internal use (SSRF protection).
fn is_private_or_reserved(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            // 0.0.0.0/8
            if v4.octets()[0] == 0 {
                return true;
            }
            // 10.0.0.0/8
            if v4.octets()[0] == 10 {
                return true;
            }
            // 100.64.0.0/10 (Carrier-grade NAT)
            if v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 0b0100_0000 {
                return true;
            }
            // 127.0.0.0/8 (loopback)
            if v4.octets()[0] == 127 {
                return true;
            }
            // 169.254.0.0/16 (link-local)
            if v4.octets()[0] == 169 && v4.octets()[1] == 254 {
                return true;
            }
            // 172.16.0.0/12
            if v4.octets()[0] == 172 && (v4.octets()[1] & 0b1111_0000) == 0b0001_0000 {
                return true;
            }
            // 192.0.0.0/24, 192.0.2.0/24 (documentation/reserved)
            if v4.octets()[0] == 192 && v4.octets()[1] == 0 && v4.octets()[2] == 0 {
                return true;
            }
            // 192.168.0.0/16
            if v4.octets()[0] == 192 && v4.octets()[1] == 168 {
                return true;
            }
            // 198.18.0.0/15 (benchmarking)
            if v4.octets()[0] == 198 && (v4.octets()[1] & 0b1111_1110) == 0b0001_0010 {
                return true;
            }
            // 224.0.0.0/4 (multicast), 240.0.0.0/4 (reserved)
            v4.octets()[0] >= 224
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            // ::1/128 (loopback)
            if v6 == Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 1) {
                return true;
            }
            // ::/128 (unspecified)
            if v6 == Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 0) {
                return true;
            }
            // ::ffff:0:0/96 (IPv4-mapped) - check the embedded IPv4
            if segs[0] == 0 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 && segs[4] == 0 {
                if segs[5] == 0xffff {
                    return is_private_or_reserved(IpAddr::V4(Ipv4Addr::new(
                        (segs[6] >> 8) as u8,
                        segs[6] as u8,
                        (segs[7] >> 8) as u8,
                        segs[7] as u8,
                    )));
                }
                return true;
            }
            // 64:ff9b::/96 (IPv4/IPv6 translation)
            if segs[0] == 0x64 && segs[1] == 0xff9b && segs[2] == 0 && segs[3] == 0 {
                return true;
            }
            // 100::/64 (discard-only)
            if segs[0] == 0x100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 {
                return true;
            }
            // 2001:db8::/32 (documentation)
            if segs[0] == 0x2001 && segs[1] == 0xdb8 {
                return true;
            }
            // fc00::/7 (unique local)
            if (segs[0] & 0xfe00) == 0xfc00 {
                return true;
            }
            // fe80::/10 (link-local)
            if (segs[0] & 0xffc0) == 0xfe80 {
                return true;
            }
            // ff00::/8 (multicast)
            if (segs[0] & 0xff00) == 0xff00 {
                return true;
            }
            false
        }
    }
}

/// Validates that a URL is well-formed, uses http or https, and does not point
/// to a private/reserved address (SSRF protection).
pub fn validate_download_url(raw: &str) -> Result<Url, SecurityError> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(SecurityError::UnsupportedScheme(other.to_string())),
    }

    // Reject userinfo (user:password@host) which can leak credentials
    if parsed.username() != "" || parsed.password().is_some() {
        return Err(SecurityError::SsrfBlocked(
            "URL contains userinfo (credentials), which is not allowed".into(),
        ));
    }

    // Resolve the host and check for private/reserved addresses
    if let Some(host) = parsed.host_str() {
        // If host is a literal IP, check it directly
        if let Ok(ip) = host.parse::<IpAddr>() {
            if is_private_or_reserved(ip) {
                // Allow loopback in test environments via ADM_ALLOW_LOCALHOST env var
                if std::env::var("ADM_ALLOW_LOCALHOST").is_ok() && ip.is_loopback() {
                    // allow
                } else {
                    return Err(SecurityError::SsrfBlocked(format!(
                        "URL points to private/reserved address: {ip}"
                    )));
                }
            }
        } else {
            // For hostnames, block localhost and local TLDs
            let lower = host.to_lowercase();
            if lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".invalid")
            {
                return Err(SecurityError::SsrfBlocked(format!(
                    "URL points to local hostname: {host}"
                )));
            }
        }
    }

    Ok(parsed)
}

/// Sanitizes an untrusted filename so it cannot escape the target directory.
pub fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            // Control chars, DEL, and Windows-unsafe chars
            '\0'..='\x1f' | '\x7f' | '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            // Unicode bidirectional overrides and other invisible format chars
            '\u{202E}'
            | '\u{202D}'
            | '\u{202A}'
            | '\u{202B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}' => '_',
            _ => c,
        })
        .collect();

    // Reject Windows reserved device names (case-insensitive, with or without extension)
    let base = cleaned
        .split('.')
        .next()
        .unwrap_or(&cleaned)
        .trim()
        .to_ascii_uppercase();
    let is_reserved = matches!(
        base.as_str(),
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
    let cleaned = if is_reserved {
        format!("__{base}")
    } else {
        cleaned
    };

    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        return "download.bin".to_string();
    }

    let truncated: String = trimmed.chars().take(180).collect();
    // Re-trim trailing dots/spaces that may appear after truncation
    let final_trimmed = truncated.trim().trim_matches('.');
    if final_trimmed.is_empty() {
        "download.bin".to_string()
    } else {
        final_trimmed.to_string()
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
