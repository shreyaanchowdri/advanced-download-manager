use network_engine::NetworkClient;
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;
#[cfg(not(target_os = "android"))]
use tokio::process::Command;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectionStatus {
    UnencryptedMedia,
    EncryptedMedia,
    DrmProtectedMedia,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrmDiagnosticReport {
    pub status: ProtectionStatus,
    pub scheme: Option<String>,
    pub has_pssh: bool,
    pub detected_systems: Vec<String>,
    pub notes: String,
}

pub fn inspect_manifest_protection(manifest_text: &str) -> DrmDiagnosticReport {
    let lower = manifest_text.to_lowercase();
    let has_cenc = lower.contains("cenc") || lower.contains("contentprotection");
    let has_pssh = lower.contains("<cenc:pssh") || lower.contains("pssh");

    // Check for #EXT-X-KEY with METHOD != NONE
    let has_encryption_key =
        lower.contains("#ext-x-key:") && !lower.contains("#ext-x-key:method=none");

    if has_cenc || has_pssh {
        DrmDiagnosticReport {
            status: ProtectionStatus::DrmProtectedMedia,
            scheme: Some("cenc".to_string()),
            has_pssh,
            detected_systems: Vec::new(),
            notes: "ContentProtection / CENC signaling detected; requires authorized EME playback."
                .to_string(),
        }
    } else if has_encryption_key {
        DrmDiagnosticReport {
            status: ProtectionStatus::EncryptedMedia,
            scheme: Some("hls-key".to_string()),
            has_pssh: false,
            detected_systems: Vec::new(),
            notes: "HLS EXT-X-KEY encryption signaling detected.".to_string(),
        }
    } else {
        DrmDiagnosticReport {
            status: ProtectionStatus::UnencryptedMedia,
            scheme: None,
            has_pssh: false,
            detected_systems: Vec::new(),
            notes: "No encryption signaling detected.".to_string(),
        }
    }
}

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("network error: {0}")]
    Network(#[from] network_engine::NetworkError),
    #[error("DRM-protected media cannot be downloaded: {0}")]
    DrmProtected(String),
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    DirectVideo,
    DirectAudio,
    Hls,
    Dash,
    Subtitle,
    Document,
    Archive,
    Torrent,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaQuality {
    pub id: String,
    pub label: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bandwidth: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAudioTrack {
    pub id: String,
    pub name: String,
    pub language: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAnalysis {
    pub kind: MediaKind,
    pub master_url: String,
    pub qualities: Vec<MediaQuality>,
    pub audio_tracks: Vec<MediaAudioTrack>,
    pub segments_count: usize,
    pub protection: DrmDiagnosticReport,
}

pub fn classify_url(url: &str, content_type: Option<&str>) -> MediaKind {
    let lower_full = url.to_lowercase();
    if lower_full.starts_with("magnet:?") {
        return MediaKind::Torrent;
    }
    let lower = lower_full.split('?').next().unwrap_or(&lower_full);
    let ct = content_type.unwrap_or("").to_lowercase();

    if lower.ends_with(".m3u8") || ct.contains("mpegurl") {
        return MediaKind::Hls;
    }
    if lower.ends_with(".mpd") || ct.contains("dash+xml") {
        return MediaKind::Dash;
    }
    if lower.ends_with(".vtt")
        || lower.ends_with(".srt")
        || lower.ends_with(".ass")
        || lower.ends_with(".ssa")
        || lower.ends_with(".sub")
        || ct.contains("text/vtt")
        || ct.contains("subrip")
    {
        return MediaKind::Subtitle;
    }
    if lower.ends_with(".torrent") || ct.contains("bittorrent") {
        return MediaKind::Torrent;
    }
    if lower.ends_with(".pdf")
        || lower.ends_with(".doc")
        || lower.ends_with(".docx")
        || lower.ends_with(".ppt")
        || lower.ends_with(".pptx")
        || lower.ends_with(".xls")
        || lower.ends_with(".xlsx")
        || lower.ends_with(".epub")
        || lower.ends_with(".txt")
        || lower.ends_with(".csv")
        || ct.contains("application/pdf")
    {
        return MediaKind::Document;
    }
    if lower.ends_with(".zip")
        || lower.ends_with(".rar")
        || lower.ends_with(".7z")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".iso")
        || lower.ends_with(".exe")
        || lower.ends_with(".msi")
        || lower.ends_with(".apk")
    {
        return MediaKind::Archive;
    }
    if lower.ends_with(".mp4")
        || lower.ends_with(".mkv")
        || lower.ends_with(".webm")
        || lower.ends_with(".mov")
        || lower.ends_with(".avi")
        || lower.ends_with(".m4v")
        || ct.starts_with("video/")
    {
        return MediaKind::DirectVideo;
    }
    if lower.ends_with(".mp3")
        || lower.ends_with(".m4a")
        || lower.ends_with(".aac")
        || lower.ends_with(".flac")
        || lower.ends_with(".wav")
        || lower.ends_with(".ogg")
        || lower.ends_with(".opus")
        || ct.starts_with("audio/")
    {
        return MediaKind::DirectAudio;
    }
    if lower_full.contains("/videoplayback")
        || lower_full.contains("mime=video")
        || lower_full.contains("mime%3dvideo")
    {
        if lower_full.contains("mime=audio") || lower_full.contains("mime%3daudio") {
            return MediaKind::DirectAudio;
        }
        return MediaKind::DirectVideo;
    }
    if lower_full.contains("mime=audio") || lower_full.contains("mime%3daudio") {
        return MediaKind::DirectAudio;
    }
    MediaKind::Unknown
}

fn resolve_url(target: &str, base: &str) -> String {
    Url::parse(base)
        .and_then(|b| b.join(target.trim()))
        .map(|u| u.to_string())
        .unwrap_or_else(|_| target.to_string())
}

fn parse_attr(line: &str, key: &str) -> Option<String> {
    // Find key= with optional whitespace around =
    let pattern = format!("{key}=");
    let start = line.find(&pattern)?;
    let rest = &line[start + pattern.len()..];

    // Skip leading whitespace
    let rest = rest.trim_start();

    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(stripped[..end].to_string())
    } else if let Some(stripped) = rest.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        Some(stripped[..end].to_string())
    } else {
        // Unquoted value: ends at comma, whitespace, or end of line
        let end = rest
            .chars()
            .position(|c| c == ',' || c.is_whitespace())
            .unwrap_or(rest.len());
        Some(rest[..end].trim().to_string())
    }
}

pub fn parse_hls_manifest(content: &str, base_url: &str) -> MediaAnalysis {
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut qualities = Vec::new();
    let mut audio_tracks = Vec::new();
    let mut segments_count = 0usize;

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("#EXT-X-MEDIA:") {
            if parse_attr(line, "TYPE").as_deref() == Some("AUDIO") {
                let name = parse_attr(line, "NAME")
                    .or_else(|| parse_attr(line, "LANGUAGE"))
                    .unwrap_or_else(|| format!("Audio {}", audio_tracks.len() + 1));
                let language = parse_attr(line, "LANGUAGE").unwrap_or_else(|| "und".to_string());
                let url = parse_attr(line, "URI").map(|u| resolve_url(&u, base_url));
                audio_tracks.push(MediaAudioTrack {
                    id: format!("hls-aud-{}", audio_tracks.len()),
                    name,
                    language,
                    url,
                });
            }
        } else if line.starts_with("#EXT-X-STREAM-INF:") {
            let bw = parse_attr(line, "BANDWIDTH").and_then(|s| s.parse::<u64>().ok());
            let (width, height) = parse_attr(line, "RESOLUTION")
                .and_then(|r| {
                    let mut parts = r.split('x');
                    let w = parts.next()?.parse::<u32>().ok()?;
                    let h = parts.next()?.parse::<u32>().ok()?;
                    Some((Some(w), Some(h)))
                })
                .unwrap_or((None, None));

            // Scan forward past comment/blank lines to find the variant URI line.
            let next_url = lines[i + 1..]
                .iter()
                .find(|l| !l.is_empty() && !l.starts_with('#'));

            if let Some(url_line) = next_url {
                let label = match (height, bw) {
                    (Some(h), Some(b)) => format!("{h}p ({:.2} Mbps)", b as f64 / 1_000_000.0),
                    (Some(h), None) => format!("{h}p"),
                    (None, Some(b)) => format!("Stream ({:.2} Mbps)", b as f64 / 1_000_000.0),
                    (None, None) => "Stream".to_string(),
                };
                qualities.push(MediaQuality {
                    id: format!("hls-q-{}", qualities.len()),
                    label,
                    width,
                    height,
                    bandwidth: bw,
                    url: resolve_url(url_line, base_url),
                });
                // Advance i past the URI line we consumed so we don't count it as a segment.
                let offset = lines[i + 1..]
                    .iter()
                    .position(|l| *l == *url_line)
                    .unwrap_or(0);
                i += offset + 1;
            }
        } else if !line.starts_with('#') {
            segments_count += 1;
        }
        i += 1;
    }

    qualities.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then_with(|| b.bandwidth.unwrap_or(0).cmp(&a.bandwidth.unwrap_or(0)))
    });

    if qualities.is_empty() {
        qualities.push(MediaQuality {
            id: "hls-default".into(),
            label: "Default Quality".into(),
            width: None,
            height: None,
            bandwidth: None,
            url: base_url.to_string(),
        });
    }

    MediaAnalysis {
        kind: MediaKind::Hls,
        master_url: base_url.to_string(),
        qualities,
        audio_tracks,
        segments_count,
        protection: inspect_manifest_protection(content),
    }
}

pub fn parse_dash_mpd(content: &str, base_url: &str) -> MediaAnalysis {
    let mut qualities = Vec::new();
    let mut audio_tracks = Vec::new();

    // Collect all <BaseURL>...</BaseURL> values with positions for parent URL resolution.
    let base_url_positions: Vec<(usize, String)> = {
        let mut positions = Vec::new();
        let mut search_from = 0;
        while let Some(open) = content[search_from..].find("<BaseURL>") {
            let open_abs = search_from + open;
            let after_open = open_abs + "<BaseURL>".len();
            if let Some(close) = content[after_open..].find("</BaseURL>") {
                let close_abs = after_open + close;
                let url = content[after_open..close_abs].trim().to_string();
                positions.push((open_abs, url));
                search_from = close_abs + "</BaseURL>".len();
            } else {
                break;
            }
        }
        positions
    };

    // Lightweight XML attribute scan for <Representation ...>
    let mut search_from = 0;
    while let Some(rep_start) = content[search_from..].find("<Representation") {
        let rep_abs = search_from + rep_start;
        let chunk = &content[rep_abs..];
        let tag_end = chunk.find('>').unwrap_or(chunk.len());
        let attrs = &chunk[..tag_end];
        let body = &chunk[tag_end..];
        let rep_end = body.find("</Representation>").unwrap_or(body.len());
        let rep_body = &body[..rep_end];

        // Find closest preceding BaseURL at any ancestor level
        let rep_base_url = base_url_positions
            .iter()
            .rfind(|(pos, _)| *pos < rep_abs)
            .map(|(_, url)| url.clone());

        let direct_url = extract_xml_tag(rep_body, "BaseURL")
            .map(|u| resolve_url(&u, base_url))
            .or_else(|| rep_base_url.map(|u| resolve_url(&u, base_url)))
            .unwrap_or_else(|| base_url.to_string());

        let id = extract_xml_attr(attrs, "id")
            .unwrap_or_else(|| format!("rep-{}", qualities.len() + audio_tracks.len()));
        let bw = extract_xml_attr(attrs, "bandwidth").and_then(|s| s.parse::<u64>().ok());
        let width = extract_xml_attr(attrs, "width").and_then(|s| s.parse::<u32>().ok());
        let height = extract_xml_attr(attrs, "height").and_then(|s| s.parse::<u32>().ok());
        let mime = extract_xml_attr(attrs, "mimeType")
            .unwrap_or_default()
            .to_lowercase();

        if width.is_some() || height.is_some() || mime.starts_with("video") {
            let label = match (height, bw) {
                (Some(h), Some(b)) => format!("{h}p ({:.2} Mbps)", b as f64 / 1_000_000.0),
                (Some(h), None) => format!("{h}p"),
                _ => format!("Video ({id})"),
            };
            qualities.push(MediaQuality {
                id,
                label,
                width,
                height,
                bandwidth: bw,
                url: direct_url,
            });
        } else if mime.starts_with("audio") {
            audio_tracks.push(MediaAudioTrack {
                id: id.clone(),
                name: format!(
                    "Audio {} ({})",
                    id,
                    bw.map(|b| format!("{} kbps", b / 1000))
                        .unwrap_or_else(|| "track".into())
                ),
                language: "und".into(),
                url: Some(direct_url),
            });
        }

        search_from = rep_abs + 1;
    }

    qualities.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then_with(|| b.bandwidth.unwrap_or(0).cmp(&a.bandwidth.unwrap_or(0)))
    });

    if qualities.is_empty() {
        qualities.push(MediaQuality {
            id: "dash-default".into(),
            label: "Best Available".into(),
            width: None,
            height: None,
            bandwidth: None,
            url: base_url.to_string(),
        });
    }

    MediaAnalysis {
        kind: MediaKind::Dash,
        master_url: base_url.to_string(),
        qualities,
        audio_tracks,
        segments_count: 0,
        protection: inspect_manifest_protection(content),
    }
}

fn extract_xml_attr(attrs: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let end = attrs[start..].find('"')?;
    Some(attrs[start..start + end].to_string())
}

fn extract_xml_tag(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start_tag = body.find(&open)?;
    let gt = body[start_tag..].find('>')? + start_tag + 1;
    let close = format!("</{tag}>");
    let end = body[gt..].find(&close)? + gt;
    Some(body[gt..end].trim().to_string())
}

pub async fn analyze_media_url(
    client: &NetworkClient,
    url: &str,
) -> Result<MediaAnalysis, MediaError> {
    let kind = classify_url(url, None);
    if matches!(
        kind,
        MediaKind::DirectVideo | MediaKind::DirectAudio | MediaKind::Subtitle
    ) {
        return Ok(MediaAnalysis {
            kind,
            master_url: url.to_string(),
            qualities: vec![MediaQuality {
                id: "direct".into(),
                label: "Original Quality".into(),
                width: None,
                height: None,
                bandwidth: None,
                url: url.to_string(),
            }],
            audio_tracks: vec![],
            segments_count: 1,
            protection: DrmDiagnosticReport {
                status: ProtectionStatus::UnencryptedMedia,
                scheme: None,
                has_pssh: false,
                detected_systems: vec![],
                notes: "Direct media file.".into(),
            },
        });
    }

    let text = client.get_text(url).await?;
    if text.contains("#EXTM3U") {
        return Ok(parse_hls_manifest(&text, url));
    }
    if text.contains("<MPD") {
        return Ok(parse_dash_mpd(&text, url));
    }

    Ok(MediaAnalysis {
        kind: MediaKind::Unknown,
        master_url: url.to_string(),
        qualities: vec![MediaQuality {
            id: "raw".into(),
            label: "Original URL".into(),
            width: None,
            height: None,
            bandwidth: None,
            url: url.to_string(),
        }],
        audio_tracks: vec![],
        segments_count: 0,
        protection: inspect_manifest_protection(&text),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedLink {
    pub url: String,
    pub kind: MediaKind,
}

fn is_downloadable_url(resolved: &str) -> Option<MediaKind> {
    let kind = classify_url(resolved, None);
    if kind != MediaKind::Unknown {
        return Some(kind);
    }
    let clean = resolved
        .split('?')
        .next()
        .unwrap_or(resolved)
        .to_lowercase();
    if [
        ".pdf", ".zip", ".tar.gz", ".7z", ".rar", ".iso", ".exe", ".msi", ".apk", ".epub",
    ]
    .iter()
    .any(|ext| clean.ends_with(ext))
    {
        return Some(MediaKind::Unknown);
    }
    None
}

/// Scans an HTML page (attributes + inline script/JSON) for downloadable media/archive/document links.
pub fn scan_page_links(html: &str, base_url: &str) -> Vec<ScannedLink> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let push_candidate = |raw: &str,
                          found: &mut Vec<ScannedLink>,
                          seen: &mut std::collections::HashSet<String>| {
        let trimmed = decode_html_entities(raw.trim());
        if trimmed.is_empty() || trimmed.starts_with("data:") || trimmed.starts_with("javascript:")
        {
            return;
        }
        let resolved = if trimmed.starts_with("magnet:?") {
            trimmed.to_string()
        } else {
            resolve_url(&trimmed, base_url)
        };
        if !resolved.starts_with("http://")
            && !resolved.starts_with("https://")
            && !resolved.starts_with("magnet:?")
        {
            return;
        }
        if let Some(kind) = is_downloadable_url(&resolved) {
            if seen.insert(resolved.clone()) {
                found.push(ScannedLink {
                    url: resolved,
                    kind,
                });
            }
        }
    };

    for (prefix, quote) in [
        ("href=\"", '"'),
        ("href='", '\''),
        ("src=\"", '"'),
        ("src='", '\''),
        ("data-src=\"", '"'),
        ("data-src='", '\''),
    ] {
        for part in html.split(prefix).skip(1) {
            if let Some(end) = part.find(quote) {
                push_candidate(&part[..end], &mut found, &mut seen);
            }
        }
    }

    // Also scan inline JSON/JS strings (including escaped https:\/\/ URLs)
    let normalized = html.replace("\\/", "/");
    for scheme in ["https://", "http://"] {
        for part in normalized.split(scheme).skip(1) {
            let end = part
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '"' | '\'' | '<' | '>' | ')' | ']' | '}' | '\\' | ',' | ';'
                        )
                })
                .unwrap_or(part.len());
            let candidate = format!("{scheme}{}", &part[..end]);
            push_candidate(&candidate, &mut found, &mut seen);
        }
    }

    found
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseLinkItem {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowsePageResult {
    pub final_url: String,
    pub title: String,
    pub links: Vec<BrowseLinkItem>,
    pub captured: Vec<ScannedLink>,
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            let mut entity = String::from("&");
            while let Some(&c) = chars.peek() {
                if c == ';' {
                    entity.push(c);
                    chars.next();
                    break;
                } else if c.is_alphanumeric() || c == '#' {
                    entity.push(c);
                    chars.next();
                } else {
                    break;
                }
            }
            match entity.as_str() {
                "&amp;" => out.push('&'),
                "&lt;" => out.push('<'),
                "&gt;" => out.push('>'),
                "&quot;" => out.push('"'),
                "&#39;" | "&apos;" => out.push('\''),
                "&nbsp;" => out.push(' '),
                _ => out.push_str(&entity),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn extract_browse_result(html: &str, base_url: &str) -> BrowsePageResult {
    let lower = html.to_lowercase();
    let title = if let (Some(s), Some(e)) = (lower.find("<title"), lower.find("</title>")) {
        html.get(s..e)
            .and_then(|frag| frag.find('>').map(|gt| strip_html_tags(&frag[gt + 1..])))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| base_url.to_string())
    } else {
        base_url.to_string()
    };

    let mut links = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Case-insensitive scan for <a tags
    let mut search_pos = 0;
    while let Some(a_pos) = html[search_pos..].find('<') {
        let tag_start = search_pos + a_pos;
        let tag_slice = &html[tag_start..];
        if tag_slice.len() >= 3 && tag_slice[..3].eq_ignore_ascii_case("<a ") {
            let tag_end = tag_slice.find('>').unwrap_or(tag_slice.len());
            let attrs = &tag_slice[..tag_end];
            let href = parse_attr(attrs, "href").or_else(|| {
                attrs
                    .split("href='")
                    .nth(1)
                    .and_then(|s| s.split('\'').next())
                    .map(str::to_string)
            });
            let Some(raw_href) = href else {
                search_pos = tag_start + 1;
                continue;
            };
            let trimmed = decode_html_entities(raw_href.trim());
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("javascript:")
            {
                search_pos = tag_start + 1;
                continue;
            }
            let resolved = if trimmed.starts_with("magnet:?") {
                trimmed.to_string()
            } else {
                resolve_url(&trimmed, base_url)
            };
            if !resolved.starts_with("http://")
                && !resolved.starts_with("https://")
                && !resolved.starts_with("magnet:?")
            {
                search_pos = tag_start + 1;
                continue;
            }
            let text = tag_slice[tag_end + 1..]
                .split("</a>")
                .next()
                .map(strip_html_tags)
                .unwrap_or_default();
            let label = if text.is_empty() {
                resolved.clone()
            } else {
                text
            };
            if seen.insert(resolved.clone()) {
                links.push(BrowseLinkItem {
                    title: label,
                    url: resolved,
                });
                if links.len() >= 60 {
                    break;
                }
            }
        }
        search_pos = tag_start + 1;
    }

    let captured = scan_page_links(html, base_url);
    BrowsePageResult {
        final_url: base_url.to_string(),
        title,
        links,
        captured,
    }
}

/// Downloads an unencrypted HLS/DASH stream or muxes separate video+audio via FFmpeg.
pub async fn download_and_mux_with_ffmpeg(
    video_url: &str,
    audio_url: Option<&str>,
    output_path: &Path,
    protection_status: ProtectionStatus,
) -> Result<(), MediaError> {
    if matches!(
        protection_status,
        ProtectionStatus::DrmProtectedMedia | ProtectionStatus::EncryptedMedia
    ) {
        return Err(MediaError::DrmProtected(
            "Stream contains encryption/DRM signaling; only unencrypted authorized media is supported."
                .into(),
        ));
    }

    if let Some(parent) = output_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    #[cfg(target_os = "android")]
    {
        let _ = (video_url, audio_url, output_path);
        return Err(MediaError::Ffmpeg(
            "FFmpeg CLI muxing is available on desktop (Windows/Linux/macOS); Android requires bundled FFmpegKit.".into(),
        ));
    }

    #[cfg(not(target_os = "android"))]
    {
        let ffmpeg_bin = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        let mut cmd = Command::new(ffmpeg_bin);
        cmd.arg("-y");

        // Determine if faststart is safe for this container
        let ext = output_path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let is_mp4_like = matches!(ext.as_str(), "mp4" | "mov" | "m4v");

        // Add per-input http_persistent options so both video and audio URLs reuse connections.
        cmd.args([
            "-http_persistent",
            "1",
            "-multiple_requests",
            "1",
            "-i",
            video_url,
        ]);
        if let Some(aud) = audio_url {
            cmd.args([
                "-http_persistent",
                "1",
                "-multiple_requests",
                "1",
                "-i",
                aud,
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
            ]);
        }

        let mut output_args = vec!["-c".to_string(), "copy".to_string()];
        if is_mp4_like {
            output_args.push("-movflags".to_string());
            output_args.push("+faststart".to_string());
        }
        output_args.push(output_path.to_string_lossy().to_string());
        cmd.args(output_args);

        let out = cmd.output().await?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(MediaError::Ffmpeg(
                stderr
                    .chars()
                    .rev()
                    .take(300)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect(),
            ));
        }
        Ok(())
    }
}

/// Pure-Rust HLS (.m3u8) segment downloader that works on Android and Desktop without FFmpeg.
pub async fn download_hls_to_file<F>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    mut on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    use tokio::io::AsyncWriteExt;

    let mut playlist_url = m3u8_url.to_string();
    let mut text = client
        .get_text(&playlist_url)
        .await
        .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;

    let parsed = parse_hls_manifest(&text, &playlist_url);
    if matches!(
        parsed.protection.status,
        ProtectionStatus::DrmProtectedMedia | ProtectionStatus::EncryptedMedia
    ) {
        return Err(MediaError::DrmProtected(
            "Stream contains encryption/DRM signaling; only unencrypted authorized media is supported."
                .into(),
        ));
    }

    // If this is a master playlist, pick the highest-bandwidth variant automatically.
    if text.contains("#EXT-X-STREAM-INF") {
        if let Some(best) = parsed
            .qualities
            .iter()
            .max_by_key(|q| q.bandwidth.unwrap_or(0))
        {
            playlist_url = best.url.clone();
            text = client
                .get_text(&playlist_url)
                .await
                .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
        }
    }

    let mut init_uri: Option<String> = None;
    let mut init_byterange: Option<(u64, u64)> = None; // (offset, length)
                                                       // Segments with optional byte-range: (url, offset, length)
    let mut segments: Vec<(String, Option<u64>, Option<u64>)> = Vec::new();
    let mut pending_byterange: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(uri) = parse_attr(line, "URI") {
                init_uri = Some(resolve_url(&uri, &playlist_url));
            }
            // Parse BYTERANGE="length@offset" or BYTERANGE="length"
            if let Some(br) = parse_attr(line, "BYTERANGE") {
                if let Some(at_idx) = br.find('@') {
                    let len: u64 = br[..at_idx].trim().parse().unwrap_or(0);
                    let off: u64 = br[at_idx + 1..].trim().parse().unwrap_or(0);
                    init_byterange = Some((off, len));
                } else {
                    let len: u64 = br.trim().parse().unwrap_or(0);
                    init_byterange = Some((0, len));
                }
            }
            continue;
        }
        if line.starts_with("#EXT-X-BYTERANGE:") {
            pending_byterange = Some(
                line.trim_start_matches("#EXT-X-BYTERANGE:")
                    .trim()
                    .to_string(),
            );
            continue;
        }
        if line.starts_with('#') {
            pending_byterange = None;
            continue;
        }
        // Parse BYTERANGE="length@offset" from pending directive
        let (off, len) = pending_byterange
            .take()
            .and_then(|br| {
                if let Some(at_idx) = br.find('@') {
                    let l: u64 = br[..at_idx].trim().parse().ok()?;
                    let o: u64 = br[at_idx + 1..].trim().parse().ok()?;
                    Some((o, l))
                } else {
                    let l: u64 = br.trim().parse().ok()?;
                    Some((0, l))
                }
            })
            .unwrap_or((0, 0));
        segments.push((
            resolve_url(line, &playlist_url),
            if off > 0 || len > 0 { Some(off) } else { None },
            if len > 0 { Some(len) } else { None },
        ));
    }

    if segments.is_empty() {
        return Err(MediaError::Ffmpeg(
            "No downloadable media segments found in HLS playlist".into(),
        ));
    }

    if let Some(parent) = output_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let raw_file = tokio::fs::File::create(output_path).await?;
    let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, raw_file);
    let mut total_bytes: u64 = 0;

    if let Some(init) = init_uri {
        // Use range request if BYTERANGE is specified
        if let Some((off, len)) = init_byterange {
            let resp = client
                .get_range_with_headers(
                    &init,
                    Some((off, Some(off.saturating_add(len).saturating_sub(1)))),
                    None,
                )
                .await
                .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(MediaError::Ffmpeg(format!(
                    "HTTP {} fetching HLS init segment",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
        } else {
            let bytes = client
                .get_bytes(&init)
                .await
                .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
        }
    }

    let total_segs = segments.len();
    let mut done_segs = 0usize;
    for chunk in segments.chunks(12) {
        let mut set = tokio::task::JoinSet::new();
        for (idx, (seg_url, off, len)) in chunk.iter().enumerate() {
            let c = client.clone();
            let u = seg_url.clone();
            let range = off
                .zip(*len)
                .map(|(o, l)| (o, Some(o.saturating_add(l).saturating_sub(1))));
            set.spawn(async move {
                let b = match range {
                    Some((start, end)) => {
                        match c.get_range_with_headers(&u, Some((start, end)), None).await {
                            Ok(resp) => match resp.bytes().await {
                                Ok(bytes) => Ok(bytes.to_vec()),
                                Err(e) => Err(MediaError::Ffmpeg(e.to_string())),
                            },
                            Err(e) => Err(MediaError::Ffmpeg(e.to_string())),
                        }
                    }
                    None => match c.get_bytes(&u).await {
                        Ok(bytes) => Ok(bytes),
                        Err(e) => Err(MediaError::Ffmpeg(e.to_string())),
                    },
                };
                (idx, b)
            });
        }
        let mut ordered: Vec<Option<Vec<u8>>> = vec![None; chunk.len()];
        while let Some(res) = set.join_next().await {
            let (idx, data) = res.map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            let bytes = data.map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            ordered[idx] = Some(bytes);
        }
        for bytes in ordered.into_iter().flatten() {
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
            done_segs += 1;
            on_progress(total_bytes, done_segs, total_segs);
        }
    }
    file.flush().await?;
    Ok(total_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hls_master_qualities_and_audio() {
        let m3u8 = r#"#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",NAME="English",LANGUAGE="en",URI="audio_en.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=1500000,RESOLUTION=1280x720,AUDIO="aud"
720p/prog.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4500000,RESOLUTION=1920x1080,AUDIO="aud"
1080p/prog.m3u8
"#;
        let parsed = parse_hls_manifest(m3u8, "https://cdn.example.com/v/master.m3u8");
        assert_eq!(parsed.kind, MediaKind::Hls);
        assert_eq!(parsed.qualities.len(), 2);
        assert_eq!(parsed.qualities[0].height, Some(1080));
        assert_eq!(
            parsed.qualities[0].url,
            "https://cdn.example.com/v/1080p/prog.m3u8"
        );
        assert_eq!(parsed.audio_tracks.len(), 1);
        assert_eq!(
            parsed.audio_tracks[0].url.as_deref(),
            Some("https://cdn.example.com/v/audio_en.m3u8")
        );
    }

    #[test]
    fn detects_cenc_drm_in_dash_mpd() {
        let mpd = r#"<MPD>
  <Period>
    <AdaptationSet>
      <ContentProtection schemeIdUri="urn:mpeg:dash:mp4protection:2011" value="cenc"/>
      <Representation id="1" width="1920" height="1080" bandwidth="3000000" mimeType="video/mp4"><BaseURL>v.mp4</BaseURL></Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;
        let parsed = parse_dash_mpd(mpd, "https://cdn.example.com/dash/m.mpd");
        assert_eq!(
            parsed.protection.status,
            ProtectionStatus::DrmProtectedMedia
        );
        assert_eq!(parsed.qualities[0].height, Some(1080));
    }

    #[test]
    fn scans_attributes_and_escaped_script_urls() {
        let html = r#"
          <html>
            <body>
              <a href='/docs/manual.pdf'>Manual</a>
              <video><source src="https://cdn.example.com/movie.mp4"></video>
              <script>window.__DATA__ = {"stream":"https:\/\/cdn.example.com\/live\/master.m3u8?token=1"};</script>
            </body>
          </html>
        "#;
        let links = scan_page_links(html, "https://example.com/watch");
        let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
        assert!(urls.contains(&"https://example.com/docs/manual.pdf"));
        assert!(urls.contains(&"https://cdn.example.com/movie.mp4"));
        assert!(urls.contains(&"https://cdn.example.com/live/master.m3u8?token=1"));
    }
}
