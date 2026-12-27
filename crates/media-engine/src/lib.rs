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
    let has_key = lower.contains("#ext-x-key");

    if has_cenc || has_pssh {
        DrmDiagnosticReport {
            status: ProtectionStatus::DrmProtectedMedia,
            scheme: Some("cenc".to_string()),
            has_pssh,
            detected_systems: Vec::new(),
            notes: "ContentProtection / CENC signaling detected; requires authorized EME playback."
                .to_string(),
        }
    } else if has_key {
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
    let needle = format!("{key}=");
    let idx = line.find(&needle)?;
    let rest = &line[idx + needle.len()..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(stripped[..end].to_string())
    } else {
        let end = rest.find(',').unwrap_or(rest.len());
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

            if let Some(next_url) = lines.get(i + 1).filter(|l| !l.starts_with('#')) {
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
                    url: resolve_url(next_url, base_url),
                });
                i += 1;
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

    // Lightweight XML attribute scan for <Representation ...>
    for chunk in content.split("<Representation").skip(1) {
        let tag_end = chunk.find('>').unwrap_or(chunk.len());
        let attrs = &chunk[..tag_end];
        let body = &chunk[tag_end..];
        let rep_end = body.find("</Representation>").unwrap_or(body.len());
        let rep_body = &body[..rep_end];

        let id = extract_xml_attr(attrs, "id")
            .unwrap_or_else(|| format!("rep-{}", qualities.len() + audio_tracks.len()));
        let bw = extract_xml_attr(attrs, "bandwidth").and_then(|s| s.parse::<u64>().ok());
        let width = extract_xml_attr(attrs, "width").and_then(|s| s.parse::<u32>().ok());
        let height = extract_xml_attr(attrs, "height").and_then(|s| s.parse::<u32>().ok());
        let mime = extract_xml_attr(attrs, "mimeType")
            .unwrap_or_default()
            .to_lowercase();

        let direct_url = extract_xml_tag(rep_body, "BaseURL")
            .map(|u| resolve_url(&u, base_url))
            .unwrap_or_else(|| base_url.to_string());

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
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("data:") || trimmed.starts_with("javascript:")
        {
            return;
        }
        let resolved = if trimmed.starts_with("magnet:?") {
            trimmed.to_string()
        } else {
            resolve_url(trimmed, base_url)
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
                        || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | '\\')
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
    for part in html.split("<a ").skip(1) {
        let Some(tag_end) = part.find('>') else {
            continue;
        };
        let attrs = &part[..tag_end];
        let href = parse_attr(attrs, "href").or_else(|| {
            attrs
                .split("href='")
                .nth(1)
                .and_then(|s| s.split('\'').next())
                .map(str::to_string)
        });
        let Some(raw_href) = href else { continue };
        let trimmed = raw_href.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("javascript:") {
            continue;
        }
        let resolved = if trimmed.starts_with("magnet:?") {
            trimmed.to_string()
        } else {
            resolve_url(trimmed, base_url)
        };
        if !resolved.starts_with("http://")
            && !resolved.starts_with("https://")
            && !resolved.starts_with("magnet:?")
        {
            continue;
        }
        let text = part[tag_end + 1..]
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
        cmd.args([
            "-y",
            "-http_persistent",
            "1",
            "-multiple_requests",
            "1",
            "-i",
            video_url,
        ]);
        if let Some(aud) = audio_url {
            cmd.args(["-i", aud, "-map", "0:v:0", "-map", "1:a:0"]);
        }
        cmd.args([
            "-c",
            "copy",
            "-movflags",
            "+faststart",
            output_path.to_string_lossy().as_ref(),
        ]);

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

fn parse_hex_iv(raw: &str) -> Option<[u8; 16]> {
    let hex = raw
        .trim()
        .strip_prefix("0x")
        .or_else(|| raw.trim().strip_prefix("0X"))?;
    if hex.len() > 32 || hex.is_empty() {
        return None;
    }
    let padded = format!("{hex:0>32}");
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn decrypt_aes128_cbc(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Result<Vec<u8>, MediaError> {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;
    let mut buf = data.to_vec();
    let plain = Aes128CbcDec::new(key.into(), iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|e| MediaError::Ffmpeg(format!("AES-128 segment decryption failed: {e}")))?;
    Ok(plain.to_vec())
}

#[derive(Debug, Clone)]
struct HlsKeySpec {
    key_uri: String,
    explicit_iv: Option<[u8; 16]>,
}

/// Pure-Rust HLS (.m3u8) segment downloader (supports unencrypted and AES-128 clear-key streams)
/// that works on Android and Desktop without FFmpeg.
pub async fn download_hls_to_file<F>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    mut on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    use std::collections::HashMap;
    use tokio::io::AsyncWriteExt;

    let mut playlist_url = m3u8_url.to_string();
    let mut text = client
        .get_text(&playlist_url)
        .await
        .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;

    let parsed = parse_hls_manifest(&text, &playlist_url);
    if matches!(
        parsed.protection.status,
        ProtectionStatus::DrmProtectedMedia
    ) {
        return Err(MediaError::DrmProtected(
            "Stream contains DRM protection (Widevine/FairPlay/SAMPLE-AES); cannot download."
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

    let mut media_sequence: u64 = 0;
    let mut current_key: Option<HlsKeySpec> = None;
    let mut init_uri: Option<String> = None;
    let mut segments: Vec<(String, u64, Option<HlsKeySpec>)> = Vec::new();
    let mut seg_idx: u64 = 0;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(seq_str) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(seq) = seq_str.trim().parse::<u64>() {
                media_sequence = seq;
            }
            continue;
        }
        if let Some(key_attrs) = line.strip_prefix("#EXT-X-KEY:") {
            let method = parse_attr(key_attrs, "METHOD")
                .or_else(|| {
                    key_attrs
                        .split(',')
                        .find_map(|p| p.trim().strip_prefix("METHOD="))
                        .map(str::to_string)
                })
                .unwrap_or_default()
                .to_uppercase();
            if method == "NONE" {
                current_key = None;
            } else if method == "AES-128" {
                let uri = extract_xml_attr(key_attrs, "URI")
                    .ok_or_else(|| MediaError::Ffmpeg("AES-128 key missing URI".into()))?;
                let explicit_iv = key_attrs
                    .split(',')
                    .find_map(|p| p.trim().strip_prefix("IV="))
                    .and_then(parse_hex_iv);
                current_key = Some(HlsKeySpec {
                    key_uri: resolve_url(&uri, &playlist_url),
                    explicit_iv,
                });
            } else {
                return Err(MediaError::DrmProtected(format!(
                    "Unsupported HLS key method '{method}'; DRM/SAMPLE-AES cannot be downloaded."
                )));
            }
            continue;
        }
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(uri) = extract_xml_attr(line, "URI") {
                init_uri = Some(resolve_url(&uri, &playlist_url));
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        segments.push((
            resolve_url(line, &playlist_url),
            media_sequence + seg_idx,
            current_key.clone(),
        ));
        seg_idx += 1;
    }

    if segments.is_empty() {
        return Err(MediaError::Ffmpeg(
            "No downloadable media segments found in HLS playlist".into(),
        ));
    }

    // Pre-fetch any unique AES-128 keys referenced by the playlist.
    let mut key_cache: HashMap<String, [u8; 16]> = HashMap::new();
    for (_, _, key_spec) in &segments {
        if let Some(spec) = key_spec {
            if !key_cache.contains_key(&spec.key_uri) {
                let key_bytes = client
                    .get_bytes(&spec.key_uri)
                    .await
                    .map_err(|e| MediaError::Ffmpeg(format!("Failed to fetch HLS key: {e}")))?;
                let key_arr: [u8; 16] = key_bytes.as_slice().try_into().map_err(|_| {
                    MediaError::Ffmpeg(format!(
                        "Invalid AES-128 key length ({} bytes, expected 16)",
                        key_bytes.len()
                    ))
                })?;
                key_cache.insert(spec.key_uri.clone(), key_arr);
            }
        }
    }

    if let Some(parent) = output_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let raw_file = tokio::fs::File::create(output_path).await?;
    let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, raw_file);
    let mut total_bytes: u64 = 0;

    if let Some(init) = init_uri {
        let bytes = client
            .get_bytes(&init)
            .await
            .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
        total_bytes += bytes.len() as u64;
        file.write_all(&bytes).await?;
    }

    let total_segs = segments.len();
    let mut done_segs = 0usize;
    for chunk in segments.chunks(12) {
        let mut set = tokio::task::JoinSet::new();
        for (idx, (seg_url, seq_num, key_spec)) in chunk.iter().enumerate() {
            let c = client.clone();
            let u = seg_url.clone();
            let seq = *seq_num;
            let key_and_iv = key_spec.as_ref().and_then(|spec| {
                key_cache.get(&spec.key_uri).map(|k| {
                    let iv = spec.explicit_iv.unwrap_or_else(|| {
                        let mut arr = [0u8; 16];
                        arr[8..16].copy_from_slice(&seq.to_be_bytes());
                        arr
                    });
                    (*k, iv)
                })
            });
            set.spawn(async move {
                let res = c
                    .get_bytes(&u)
                    .await
                    .map_err(|e| MediaError::Ffmpeg(e.to_string()));
                let decrypted = match (res, key_and_iv) {
                    (Ok(raw), Some((key, iv))) => decrypt_aes128_cbc(&raw, &key, &iv),
                    (other, _) => other,
                };
                (idx, decrypted)
            });
        }
        let mut ordered: Vec<Option<Vec<u8>>> = vec![None; chunk.len()];
        while let Some(res) = set.join_next().await {
            let (idx, data) = res.map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            ordered[idx] = Some(data?);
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

fn expand_dash_template(template: &str, rep_id: &str, number: u64, bandwidth: u64) -> String {
    let mut out = template
        .replace("$RepresentationID$", rep_id)
        .replace("$Bandwidth$", &bandwidth.to_string())
        .replace("$Number$", &number.to_string());
    // Handle $Number%0Nd$ formatting
    if let Some(start) = out.find("$Number%0") {
        if let Some(end_rel) = out[start..].find("d$") {
            let width_str = &out[start + 9..start + end_rel];
            if let Ok(width) = width_str.parse::<usize>() {
                let formatted = format!("{number:0width$}");
                out.replace_range(start..start + end_rel + 2, &formatted);
            }
        }
    }
    out
}

fn extract_dash_segment_urls(
    mpd_xml: &str,
    mpd_url: &str,
) -> Result<(Option<String>, Vec<String>), MediaError> {
    let mut best_bw: u64 = 0;
    let mut best_rep_id = String::new();
    let mut best_rep_body = String::new();

    for chunk in mpd_xml.split("<Representation").skip(1) {
        let tag_end = chunk.find('>').unwrap_or(chunk.len());
        let attrs = &chunk[..tag_end];
        let body = &chunk[tag_end..];
        let rep_end = body.find("</Representation>").unwrap_or(body.len());
        let rep_body = &body[..rep_end];

        let mime = extract_xml_attr(attrs, "mimeType")
            .unwrap_or_default()
            .to_lowercase();
        let is_video = mime.starts_with("video")
            || extract_xml_attr(attrs, "width").is_some()
            || extract_xml_attr(attrs, "height").is_some();
        if !is_video && !best_rep_body.is_empty() {
            continue;
        }
        let bw = extract_xml_attr(attrs, "bandwidth")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if bw >= best_bw || best_rep_body.is_empty() {
            best_bw = bw;
            best_rep_id = extract_xml_attr(attrs, "id").unwrap_or_else(|| "0".into());
            best_rep_body = rep_body.to_string();
        }
    }

    // 1. Direct <BaseURL> inside the best <Representation>
    if let Some(base) = extract_xml_tag(&best_rep_body, "BaseURL") {
        if !best_rep_body.contains("<SegmentList") && !best_rep_body.contains("<SegmentTemplate") {
            return Ok((None, vec![resolve_url(&base, mpd_url)]));
        }
    }

    // 2. <SegmentList> with <Initialization sourceURL="..."/> and <SegmentURL media="..."/>
    if best_rep_body.contains("<SegmentList") || mpd_xml.contains("<SegmentList") {
        let scope = if best_rep_body.contains("<SegmentList") {
            best_rep_body.as_str()
        } else {
            mpd_xml
        };
        let init = scope
            .split("<Initialization")
            .nth(1)
            .and_then(|s| extract_xml_attr(s, "sourceURL"))
            .map(|u| resolve_url(&u, mpd_url));
        let mut segs = Vec::new();
        for seg_part in scope.split("<SegmentURL").skip(1) {
            if let Some(media) = extract_xml_attr(seg_part, "media") {
                segs.push(resolve_url(&media, mpd_url));
            }
        }
        if !segs.is_empty() {
            return Ok((init, segs));
        }
    }

    // 3. <SegmentTemplate ...>
    let tmpl_scope = if best_rep_body.contains("<SegmentTemplate") {
        best_rep_body.as_str()
    } else {
        mpd_xml
    };
    if let Some(tmpl_part) = tmpl_scope.split("<SegmentTemplate").nth(1) {
        let tag_end = tmpl_part.find('>').unwrap_or(tmpl_part.len());
        let attrs = &tmpl_part[..tag_end];
        let init = extract_xml_attr(attrs, "initialization")
            .map(|t| resolve_url(&expand_dash_template(&t, &best_rep_id, 0, best_bw), mpd_url));
        let media_tmpl = extract_xml_attr(attrs, "media").ok_or_else(|| {
            MediaError::Ffmpeg("DASH SegmentTemplate missing media attribute".into())
        })?;
        let start_num = extract_xml_attr(attrs, "startNumber")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1);

        let mut count: u64 = 0;
        if let Some(tl) = tmpl_part.split("<SegmentTimeline>").nth(1) {
            let tl_end = tl.find("</SegmentTimeline>").unwrap_or(tl.len());
            for s_tag in tl[..tl_end].split("<S ").skip(1) {
                let repeat = extract_xml_attr(s_tag, "r")
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0);
                count += 1 + repeat.max(0) as u64;
            }
        }
        if count == 0 {
            let timescale = extract_xml_attr(attrs, "timescale")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(1)
                .max(1);
            let seg_dur = extract_xml_attr(attrs, "duration")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if seg_dur > 0 {
                // Estimate up to 600 segments if mediaPresentationDuration is absent, or parse PTxxS.
                let total_secs = mpd_xml
                    .split("mediaPresentationDuration=\"PT")
                    .nth(1)
                    .and_then(|s| s.split('S').next())
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .unwrap_or(60.0);
                count = ((total_secs * timescale as f64) / seg_dur as f64)
                    .ceil()
                    .max(1.0) as u64;
            }
        }
        if count > 0 {
            let segs = (0..count)
                .map(|i| {
                    let expanded =
                        expand_dash_template(&media_tmpl, &best_rep_id, start_num + i, best_bw);
                    resolve_url(&expanded, mpd_url)
                })
                .collect();
            return Ok((init, segs));
        }
    }

    Err(MediaError::Ffmpeg(
        "Could not extract downloadable DASH segments from MPD manifest".into(),
    ))
}

/// Pure-Rust DASH (.mpd) segment downloader that works on Android and Desktop without FFmpeg.
pub async fn download_dash_to_file<F>(
    client: &NetworkClient,
    mpd_url: &str,
    output_path: &Path,
    mut on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    use tokio::io::AsyncWriteExt;

    let text = client
        .get_text(mpd_url)
        .await
        .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
    let parsed = parse_dash_mpd(&text, mpd_url);
    if matches!(
        parsed.protection.status,
        ProtectionStatus::DrmProtectedMedia | ProtectionStatus::EncryptedMedia
    ) {
        return Err(MediaError::DrmProtected(
            "DASH stream contains DRM/CENC signaling; only unencrypted authorized media is supported."
                .into(),
        ));
    }

    let (init_uri, segments) = extract_dash_segment_urls(&text, mpd_url)?;
    if let Some(parent) = output_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let raw_file = tokio::fs::File::create(output_path).await?;
    let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, raw_file);
    let mut total_bytes: u64 = 0;

    if let Some(init) = init_uri {
        let bytes = client
            .get_bytes(&init)
            .await
            .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
        total_bytes += bytes.len() as u64;
        file.write_all(&bytes).await?;
    }

    let total_segs = segments.len();
    let mut done_segs = 0usize;
    for chunk in segments.chunks(12) {
        let mut set = tokio::task::JoinSet::new();
        for (idx, seg_url) in chunk.iter().enumerate() {
            let c = client.clone();
            let u = seg_url.clone();
            set.spawn(async move {
                let b = c.get_bytes(&u).await;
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
