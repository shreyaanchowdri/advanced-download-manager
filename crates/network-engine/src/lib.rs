use reqwest::{header, Client, Proxy, Response, StatusCode};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("unexpected HTTP status {0}")]
    UnexpectedStatus(StatusCode),
    #[error("invalid proxy URL: {0}")]
    InvalidProxy(String),
}

#[derive(Debug, Clone)]
pub struct RemoteProbe {
    pub content_length: Option<u64>,
    pub accepts_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
}

/// Token-bucket speed limiter supporting dynamic global bandwidth limits (0 = unlimited).
#[derive(Clone)]
pub struct SpeedLimiter {
    limit_bps: Arc<AtomicU64>,
    state: Arc<Mutex<BucketState>>,
}

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

impl SpeedLimiter {
    pub fn new(limit_bps: u64) -> Self {
        Self {
            limit_bps: Arc::new(AtomicU64::new(limit_bps)),
            state: Arc::new(Mutex::new(BucketState {
                tokens: limit_bps as f64,
                last_refill: Instant::now(),
            })),
        }
    }

    pub fn set_limit_bps(&self, limit_bps: u64) {
        self.limit_bps.store(limit_bps, Ordering::Relaxed);
    }

    pub fn limit_bps(&self) -> u64 {
        self.limit_bps.load(Ordering::Relaxed)
    }

    pub async fn acquire(&self, bytes: usize) {
        let limit = self.limit_bps.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return;
        }
        let needed = bytes as f64;
        loop {
            let sleep_dur = {
                let mut st = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(st.last_refill).as_secs_f64();
                let rate = limit as f64;
                st.tokens = (st.tokens + elapsed * rate).min(rate * 1.5);
                st.last_refill = now;

                if st.tokens >= needed {
                    st.tokens -= needed;
                    return;
                }
                let deficit = needed - st.tokens;
                Duration::from_secs_f64((deficit / rate).max(0.005))
            };
            tokio::time::sleep(sleep_dur).await;
        }
    }
}

pub fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::REQUEST_TIMEOUT
        || status.is_server_error()
}

pub fn backoff_duration(attempt: u32) -> Duration {
    let base_ms = (1_000u64 << attempt.min(5)).min(30_000);
    let jitter_ms = (attempt as u64 * 173) % 500;
    Duration::from_millis(base_ms + jitter_ms)
}

pub fn parse_retry_after(headers: &header::HeaderMap) -> Option<Duration> {
    let val = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    val.parse::<u64>()
        .ok()
        .map(|s| Duration::from_secs(s.min(60)))
}

#[derive(Clone)]
pub struct NetworkClient {
    client: Client,
}

impl NetworkClient {
    pub fn new() -> Result<Self, NetworkError> {
        Self::with_proxy(None)
    }

    pub fn with_proxy(proxy_url: Option<&str>) -> Result<Self, NetworkError> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                return attempt.error("too many redirects");
            }
            let scheme = attempt.url().scheme().to_string();
            match scheme.as_str() {
                "http" | "https" => attempt.follow(),
                other => attempt.error(format!("blocked redirect to unsupported scheme: {other}")),
            }
        });

        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .tcp_nodelay(true)
            .pool_max_idle_per_host(64)
            .redirect(redirect_policy)
            .user_agent("AdvancedDownloadManager/0.1");

        if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
            let proxy = Proxy::all(p).map_err(|e| NetworkError::InvalidProxy(e.to_string()))?;
            builder = builder.proxy(proxy);
        }

        Ok(Self {
            client: builder.build()?,
        })
    }

    pub async fn get_text(&self, url: &str) -> Result<String, NetworkError> {
        let resp = self.client.get(url).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NetworkError::UnexpectedStatus(status));
        }
        Ok(resp.text().await?)
    }

    pub async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, NetworkError> {
        let resp = self.client.get(url).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NetworkError::UnexpectedStatus(status));
        }
        Ok(resp.bytes().await?.to_vec())
    }

    pub async fn probe(&self, url: &str) -> Result<RemoteProbe, NetworkError> {
        self.probe_with_headers(url, None).await
    }

    pub async fn probe_with_headers(
        &self,
        url: &str,
        custom_headers: Option<&HashMap<String, String>>,
    ) -> Result<RemoteProbe, NetworkError> {
        let mut content_length = None;
        let mut accepts_ranges = false;
        let mut etag = None;
        let mut last_modified = None;
        let mut content_type = None;

        // Always do a ranged GET to verify the server actually honors Range headers.
        // Some servers send Accept-Ranges: bytes in HEAD but return 200 for ranged GETs.
        let mut get_req = self.client.get(url).header(header::RANGE, "bytes=0-0");
        if let Some(hdrs) = custom_headers {
            for (k, v) in hdrs {
                get_req = get_req.header(k.as_str(), v.as_str());
            }
        }

        let get_resp = get_req.send().await;
        if let Ok(resp) = get_resp {
            let headers = resp.headers();
            content_type = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
            etag = header_str(headers, header::ETAG);
            last_modified = header_str(headers, header::LAST_MODIFIED);

            if resp.status() == StatusCode::PARTIAL_CONTENT {
                accepts_ranges = true;
                if let Some(total) = parse_content_range_total(headers.get(header::CONTENT_RANGE)) {
                    content_length = Some(total);
                } else if let Some(cl) = headers
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    // Content-Range: bytes 0-0/* means unknown total
                    content_length = Some(cl);
                }
            } else if resp.status().is_success() && content_length.is_none() {
                // 200 OK: server ignored Range header, no range support
                content_length = headers
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
            }
        }

        // Also try HEAD for additional headers (content_length if not yet known)
        let mut head_req = self.client.head(url);
        if let Some(hdrs) = custom_headers {
            for (k, v) in hdrs {
                head_req = head_req.header(k.as_str(), v.as_str());
            }
        }
        if let Ok(resp) = head_req.send().await {
            if resp.status().is_success() {
                let headers = resp.headers();
                if content_length.is_none() {
                    content_length = headers
                        .get(header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok());
                }
                if content_type.is_none() {
                    content_type = headers
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
                }
                if etag.is_none() {
                    etag = header_str(headers, header::ETAG);
                }
                if last_modified.is_none() {
                    last_modified = header_str(headers, header::LAST_MODIFIED);
                }
                // Only trust Accept-Ranges if our GET also confirmed 206
                if accepts_ranges {
                    accepts_ranges = headers
                        .get(header::ACCEPT_RANGES)
                        .and_then(|v| v.to_str().ok())
                        .map(|v| v.eq_ignore_ascii_case("bytes"))
                        .unwrap_or(false);
                }
            }
        }

        Ok(RemoteProbe {
            content_length,
            accepts_ranges,
            etag,
            last_modified,
            content_type,
        })
    }

    pub async fn get_range(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> Result<Response, NetworkError> {
        self.get_range_with_headers(url, range, None).await
    }

    pub async fn get_range_with_headers(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
        custom_headers: Option<&HashMap<String, String>>,
    ) -> Result<Response, NetworkError> {
        let mut req = self.client.get(url);
        if let Some((start, end_opt)) = range {
            let val = match end_opt {
                Some(end) => format!("bytes={start}-{end}"),
                None => format!("bytes={start}-"),
            };
            req = req.header(header::RANGE, val);
        }
        if let Some(hdrs) = custom_headers {
            for (k, v) in hdrs {
                req = req.header(k.as_str(), v.as_str());
            }
        }
        Ok(req.send().await?)
    }
}

fn header_str(headers: &header::HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string)
}

fn parse_content_range_total(val: Option<&header::HeaderValue>) -> Option<u64> {
    let s = val?.to_str().ok()?;
    let slash = s.rfind('/')?;
    let total_str = &s[slash + 1..];
    if total_str == "*" {
        return None;
    }
    total_str.trim().parse::<u64>().ok()
}

/// Parse a Content-Disposition header, returning the best available filename.
/// Handles `filename*` (RFC 5987) with precedence over `filename`, strips
/// language tags (`UTF-8'en'file.txt`), percent-decodes, and correctly splits
/// on quoted semicolons.
pub fn parse_content_disposition(value: &str) -> Option<String> {
    // Tokenize on ';' but respect quoted strings
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in value.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            ';' if !in_quotes => {
                tokens.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        tokens.push(current.trim().to_string());
    }

    let mut filename: Option<String> = None;
    let mut filename_star: Option<String> = None;

    for token in tokens.iter().skip(1) {
        // Skip the disposition type (first token)
        if let Some(eq) = token.find('=') {
            let key = token[..eq].trim().to_ascii_lowercase();
            let val = token[eq + 1..].trim();
            if key == "filename" {
                let v = val.trim_matches('"').to_string();
                if filename.is_none() {
                    filename = Some(v);
                }
            } else if key == "filename*" {
                // RFC 5987: UTF-8''language%20encoded or UTF-8'en'file%20name.txt
                let v = val.trim_matches('"');
                let parts: Vec<&str> = v.split('\'').collect();
                if parts.len() >= 3 {
                    let encoded = parts[2..].join("'");
                    if let Some(decoded) = simple_percent_decode(&encoded) {
                        filename_star = Some(decoded);
                    } else {
                        filename_star = Some(encoded.to_string());
                    }
                } else {
                    let v = v.trim_matches('"').to_string();
                    if filename_star.is_none() {
                        filename_star = Some(v);
                    }
                }
            }
        }
    }

    // filename* takes precedence over filename (RFC 6266)
    filename_star.or(filename)
}

/// Simple percent-decode implementation (no external crate dependency).
fn simple_percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = bytes[i + 1];
            let lo = bytes[i + 2];
            if let Some(b) = hex_byte(hi, lo) {
                out.push(b);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    let h = hex_digit(hi)?;
    let l = hex_digit(lo)?;
    Some((h << 4) | l)
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn speed_limiter_throttles_bytes() {
        let limiter = SpeedLimiter::new(10_000); // 10 KB/s
        limiter.acquire(10_000).await; // consume initial bucket
        let start = Instant::now();
        limiter.acquire(2_500).await; // should wait ~250ms
        assert!(start.elapsed() >= Duration::from_millis(180));
    }
}
