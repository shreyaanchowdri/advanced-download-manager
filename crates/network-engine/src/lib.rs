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
    pub suggested_filename: Option<String>,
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
        if bytes == 0 {
            return;
        }
        let needed = bytes as f64;
        loop {
            let limit = self.limit_bps.load(Ordering::Relaxed);
            if limit == 0 {
                return;
            }
            let sleep_dur = {
                let mut st = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(st.last_refill).as_secs_f64();
                let rate = limit as f64;
                let cap = (rate * 1.5).max(needed);
                st.tokens = (st.tokens + elapsed * rate).min(cap);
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

        let ua = if cfg!(target_os = "android") {
            "Mozilla/5.0 (Linux; Android 14; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Mobile Safari/537.36"
        } else {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36"
        };

        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .tcp_nodelay(true)
            .pool_max_idle_per_host(64)
            .redirect(redirect_policy)
            .user_agent(ua);

        if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
            let proxy = Proxy::all(p).map_err(|e| NetworkError::InvalidProxy(e.to_string()))?;
            builder = builder.proxy(proxy);
        }

        Ok(Self {
            client: builder.build()?,
        })
    }

    pub async fn get_text(&self, url: &str) -> Result<String, NetworkError> {
        let mut attempt = 0u32;
        loop {
            let res = self.client.get(url).send().await;
            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        return Ok(resp.text().await?);
                    }
                    if is_retryable_status(status) && attempt < 3 {
                        let wait = parse_retry_after(resp.headers())
                            .unwrap_or_else(|| backoff_duration(attempt));
                        attempt += 1;
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Err(NetworkError::UnexpectedStatus(status));
                }
                Err(e) if attempt < 3 => {
                    let delay = backoff_duration(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    let _ = e;
                }
                Err(e) => return Err(NetworkError::Http(e)),
            }
        }
    }

    pub async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, NetworkError> {
        let mut attempt = 0u32;
        loop {
            let res = self.client.get(url).send().await;
            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        return Ok(resp.bytes().await?.to_vec());
                    }
                    if is_retryable_status(status) && attempt < 3 {
                        let wait = parse_retry_after(resp.headers())
                            .unwrap_or_else(|| backoff_duration(attempt));
                        attempt += 1;
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Err(NetworkError::UnexpectedStatus(status));
                }
                Err(e) if attempt < 3 => {
                    let delay = backoff_duration(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    let _ = e;
                }
                Err(e) => return Err(NetworkError::Http(e)),
            }
        }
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
        let mut suggested_filename = None;

        let mut head_ok = false;
        for attempt in 0..=1u32 {
            let mut head_req = self.client.head(url);
            if let Some(hdrs) = custom_headers {
                for (k, v) in hdrs {
                    head_req = head_req.header(k.as_str(), v.as_str());
                }
            }
            match head_req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        head_ok = true;
                        let headers = resp.headers();
                        content_length = headers
                            .get(header::CONTENT_LENGTH)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.parse::<u64>().ok());

                        accepts_ranges = headers
                            .get(header::ACCEPT_RANGES)
                            .and_then(|v| v.to_str().ok())
                            .map(|v| v.eq_ignore_ascii_case("bytes"))
                            .unwrap_or(false);

                        etag = header_str(headers, header::ETAG);
                        last_modified = header_str(headers, header::LAST_MODIFIED);
                        suggested_filename =
                            parse_content_disposition(headers.get(header::CONTENT_DISPOSITION));
                        break;
                    }
                    if is_retryable_status(status) && attempt == 0 {
                        let delay = parse_retry_after(resp.headers())
                            .unwrap_or_else(|| backoff_duration(attempt));
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    break;
                }
                Err(_) if attempt == 0 => {
                    tokio::time::sleep(backoff_duration(attempt)).await;
                }
                Err(_) => break,
            }
        }

        if (!accepts_ranges || content_length.is_none()) && content_length != Some(0) {
            let mut resp_opt = None;
            for attempt in 0..=3u32 {
                let mut get_req = self.client.get(url).header(header::RANGE, "bytes=0-0");
                if let Some(hdrs) = custom_headers {
                    for (k, v) in hdrs {
                        get_req = get_req.header(k.as_str(), v.as_str());
                    }
                }
                match get_req.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        if status.is_success() || status == StatusCode::PARTIAL_CONTENT {
                            resp_opt = Some(resp);
                            break;
                        }
                        if status == StatusCode::RANGE_NOT_SATISFIABLE && head_ok {
                            break;
                        }
                        if is_retryable_status(status) && attempt < 3 {
                            let delay = parse_retry_after(resp.headers())
                                .unwrap_or_else(|| backoff_duration(attempt));
                            tokio::time::sleep(delay).await;
                            continue;
                        }
                        if head_ok {
                            break;
                        }
                        return Err(NetworkError::UnexpectedStatus(status));
                    }
                    Err(e) if attempt < 3 => {
                        let _ = e;
                        tokio::time::sleep(backoff_duration(attempt)).await;
                    }
                    Err(e) => {
                        if head_ok {
                            break;
                        }
                        return Err(NetworkError::Http(e));
                    }
                }
            }
            if let Some(resp) = resp_opt {
                let status = resp.status();
                let headers = resp.headers();
                if etag.is_none() {
                    etag = header_str(headers, header::ETAG);
                }
                if last_modified.is_none() {
                    last_modified = header_str(headers, header::LAST_MODIFIED);
                }
                if suggested_filename.is_none() {
                    suggested_filename =
                        parse_content_disposition(headers.get(header::CONTENT_DISPOSITION));
                }

                if status == StatusCode::PARTIAL_CONTENT {
                    if let Some(total) =
                        parse_content_range_total(headers.get(header::CONTENT_RANGE))
                    {
                        content_length = Some(total);
                        accepts_ranges = true;
                    }
                } else if status.is_success() && content_length.is_none() {
                    content_length = headers
                        .get(header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok());
                }
            }
        }

        Ok(RemoteProbe {
            content_length,
            accepts_ranges,
            etag,
            last_modified,
            suggested_filename,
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

fn split_header_params(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
        } else if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == ';' && !in_quotes {
            parts.push(&s[start..idx]);
            start = idx + 1;
        }
    }
    parts.push(&s[start..]);
    parts
}

fn percent_decode_str(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_content_disposition(val: Option<&header::HeaderValue>) -> Option<String> {
    let s = val?.to_str().ok()?;
    let mut fallback: Option<String> = None;
    for part in split_header_params(s) {
        let trimmed = part.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("filename*=") {
            let orig = &trimmed[trimmed.len() - rest.len()..];
            let mut segs = orig.splitn(3, '\'');
            let val_part = match (segs.next(), segs.next(), segs.next()) {
                (Some(_charset), Some(_lang), Some(name)) => name,
                _ => orig.split("''").nth(1).unwrap_or(orig),
            };
            let cleaned = percent_decode_str(val_part.trim_matches('"').trim());
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        } else if let Some(rest) = lower.strip_prefix("filename=") {
            let orig = &trimmed[trimmed.len() - rest.len()..];
            let cleaned = orig.trim_matches('"').trim();
            if !cleaned.is_empty() && fallback.is_none() {
                fallback = Some(cleaned.to_string());
            }
        }
    }
    fallback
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
