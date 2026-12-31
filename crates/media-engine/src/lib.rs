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
    let has_cenc = lower.contains("<contentprotection")
        || lower.contains("value=\"cenc\"")
        || lower.contains("urn:mpeg:dash:mp4protection")
        || lower.contains("method=sample-aes")
        || lower.contains("com.widevine")
        || lower.contains("com.apple.fps")
        || lower.contains("edef8ba9-79d6-4ace-a3c8-27dcd51d21ed");
    let has_pssh = lower.contains("<cenc:pssh") || lower.contains("<pssh");
    let has_key = lower.lines().any(|l| {
        let t = l.trim();
        t.starts_with("#ext-x-key") && !t.contains("method=none")
    });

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
    #[error("paused")]
    Paused,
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
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub estimated_size_bytes: Option<u64>,
    #[serde(default)]
    pub segments_count: Option<usize>,
    #[serde(default)]
    pub codecs: Option<String>,
    #[serde(default)]
    pub audio_group: Option<String>,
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
    pub subtitle_tracks: Vec<MediaAudioTrack>,
    pub segments_count: usize,
    pub protection: DrmDiagnosticReport,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub estimated_size_bytes: Option<u64>,
}

pub fn classify_url(url: &str, content_type: Option<&str>) -> MediaKind {
    let lower_full = url.to_lowercase();
    if lower_full.starts_with("magnet:?") {
        return MediaKind::Torrent;
    }
    let lower = lower_full.split('?').next().unwrap_or(&lower_full);
    let ct = content_type.unwrap_or("").to_lowercase();

    if lower.ends_with(".m3u8")
        || lower.ends_with(".ism/manifest")
        || ct.contains("mpegurl")
        || lower_full.contains(".m3u8")
    {
        return MediaKind::Hls;
    }
    if lower.ends_with(".mpd")
        || lower.ends_with(".f4m")
        || ct.contains("dash+xml")
        || lower_full.contains(".mpd")
    {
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
        || lower.ends_with(".flv")
        || lower.ends_with(".3gp")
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
    if let Ok(parsed) = Url::parse(url) {
        for (k, v) in parsed.query_pairs() {
            if matches!(k.as_ref(), "url" | "file" | "src" | "stream" | "link") {
                let inner = v.trim();
                if inner.starts_with("http://") || inner.starts_with("https://") {
                    let inner_kind = classify_url(inner, None);
                    if inner_kind != MediaKind::Unknown {
                        return inner_kind;
                    }
                }
            }
        }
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
    let mut pos = 0usize;
    while let Some(rel) = line[pos..].find(&needle) {
        let idx = pos + rel;
        let boundary_ok =
            idx == 0 || matches!(line.as_bytes()[idx - 1], b',' | b':' | b' ' | b'\t' | b';');
        if boundary_ok {
            let rest = &line[idx + needle.len()..];
            if let Some(stripped) = rest.strip_prefix('"') {
                let end = stripped.find('"')?;
                return Some(stripped[..end].to_string());
            } else if let Some(stripped) = rest.strip_prefix('\'') {
                let end = stripped.find('\'')?;
                return Some(stripped[..end].to_string());
            } else {
                let end = rest.find(',').unwrap_or(rest.len());
                return Some(rest[..end].trim().to_string());
            }
        }
        pos = idx + 1;
    }
    None
}

pub fn parse_hls_manifest(content: &str, base_url: &str) -> MediaAnalysis {
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut qualities = Vec::new();
    let mut audio_tracks = Vec::new();
    let mut subtitle_tracks = Vec::new();
    let mut segments_count = 0usize;
    let mut duration_secs = 0.0f64;
    let mut is_master = false;

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(inf) = line.strip_prefix("#EXTINF:") {
            let num_part = inf.split(',').next().unwrap_or("").trim();
            if let Ok(d) = num_part.parse::<f64>() {
                if d.is_finite() && d > 0.0 {
                    duration_secs += d;
                }
            }
        } else if line.starts_with("#EXT-X-MEDIA:") {
            let media_type = parse_attr(line, "TYPE").unwrap_or_default();
            let name = parse_attr(line, "NAME")
                .or_else(|| parse_attr(line, "LANGUAGE"))
                .unwrap_or_else(|| format!("Track {}", audio_tracks.len() + subtitle_tracks.len() + 1));
            let language = parse_attr(line, "LANGUAGE").unwrap_or_else(|| "und".to_string());
            let url = parse_attr(line, "URI").map(|u| resolve_url(&u, base_url));
            let _group_id = parse_attr(line, "GROUP-ID");
            match media_type.as_str() {
                "AUDIO" => audio_tracks.push(MediaAudioTrack {
                    id: format!("hls-aud-{}", audio_tracks.len()),
                    name,
                    language,
                    url,
                }),
                "SUBTITLES" => subtitle_tracks.push(MediaAudioTrack {
                    id: format!("hls-sub-{}", subtitle_tracks.len()),
                    name,
                    language,
                    url,
                }),
                _ => {}
            }
        } else if line.starts_with("#EXT-X-STREAM-INF:") {
            is_master = true;
            let bw = parse_attr(line, "BANDWIDTH").and_then(|s| s.parse::<u64>().ok());
            let (width, height) = parse_attr(line, "RESOLUTION")
                .and_then(|r| {
                    let mut parts = r.split('x');
                    let w = parts.next()?.parse::<u32>().ok()?;
                    let h = parts.next()?.parse::<u32>().ok()?;
                    Some((Some(w), Some(h)))
                })
                .unwrap_or((None, None));
            let codecs = parse_attr(line, "CODECS");
            let audio_group = parse_attr(line, "AUDIO");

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
                    duration_secs: None,
                    estimated_size_bytes: None,
                    segments_count: None,
                    codecs,
                    audio_group,
                });
                i += 1;
            }
        } else if !line.starts_with('#') {
            segments_count += 1;
        }
        i += 1;
    }

    // Also parse media playlist for segment count and duration if this is a media playlist
    if !is_master {
        for line in &lines {
            if let Some(inf) = line.strip_prefix("#EXTINF:") {
                let num_part = inf.split(',').next().unwrap_or("").trim();
                if let Ok(d) = num_part.parse::<f64>() {
                    if d.is_finite() && d > 0.0 {
                        duration_secs += d;
                    }
                }
            } else if !line.starts_with('#') {
                segments_count += 1;
            }
        }
    }

    // Estimate size for each quality from bandwidth * duration
    let dur_opt = if duration_secs > 0.0 {
        Some(duration_secs)
    } else {
        None
    };
    for q in &mut qualities {
        if let (Some(dur), Some(bw)) = (dur_opt, q.bandwidth) {
            if dur > 0.0 && bw > 0 {
                q.estimated_size_bytes = Some(((dur * bw as f64) / 8.0) as u64);
            }
        }
        q.duration_secs = dur_opt;
        q.segments_count = if segments_count > 0 { Some(segments_count) } else { None };
    }

    qualities.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then_with(|| b.bandwidth.unwrap_or(0).cmp(&a.bandwidth.unwrap_or(0)))
    });

    // Mark recommended quality (highest non-4K, or best available)
    if !qualities.is_empty() {
        let rec_idx = qualities.iter().position(|q| q.height.unwrap_or(0) <= 1080).unwrap_or(0);
        qualities[rec_idx].label = format!("{} ★ Recommended", qualities[rec_idx].label);
    }

    if qualities.is_empty() {
        qualities.push(MediaQuality {
            id: "hls-default".into(),
            label: "Default Quality".into(),
            width: None,
            height: None,
            bandwidth: None,
            url: base_url.to_string(),
            duration_secs: dur_opt,
            estimated_size_bytes: None,
            segments_count: if segments_count > 0 {
                Some(segments_count)
            } else {
                None
            },
            codecs: None,
            audio_group: None,
        });
    }

    let est_total = qualities.first().and_then(|q| q.estimated_size_bytes);
    MediaAnalysis {
        kind: MediaKind::Hls,
        master_url: base_url.to_string(),
        qualities,
        audio_tracks,
        subtitle_tracks,
        segments_count,
        protection: inspect_manifest_protection(content),
        duration_secs: dur_opt,
        estimated_size_bytes: est_total,
    }
}

fn count_dash_segments(scope: &str, mpd_xml: &str) -> usize {
    let seg_urls = scope.split("<SegmentURL").count().saturating_sub(1);
    if seg_urls > 0 {
        return seg_urls;
    }
    if let Some(tl) = scope.split("<SegmentTimeline>").nth(1) {
        let tl_end = tl.find("</SegmentTimeline>").unwrap_or(tl.len());
        let mut count = 0usize;
        for s_tag in tl[..tl_end].split("<S ").skip(1) {
            let repeat = extract_xml_attr(s_tag, "r")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0)
                .max(0) as usize;
            count += 1 + repeat;
        }
        if count > 0 {
            return count;
        }
    }
    if let Some(tmpl_part) = scope.split("<SegmentTemplate").nth(1) {
        let tag_end = tmpl_part.find('>').unwrap_or(tmpl_part.len());
        let attrs = &tmpl_part[..tag_end];
        let timescale = extract_xml_attr(attrs, "timescale")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1)
            .max(1);
        let seg_dur = extract_xml_attr(attrs, "duration")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if seg_dur > 0 {
            if let Some(total_secs) = extract_xml_attr(mpd_xml, "mediaPresentationDuration")
                .and_then(|raw| parse_iso8601_duration_secs(&raw))
            {
                return ((total_secs * timescale as f64) / seg_dur as f64)
                    .ceil()
                    .max(1.0) as usize;
            }
        }
    }
    0
}

pub fn parse_dash_mpd(content: &str, base_url: &str) -> MediaAnalysis {
    let mut qualities = Vec::new();
    let mut audio_tracks = Vec::new();
    let mut subtitle_tracks = Vec::new();
    let mut total_segments_count = 0usize;

    let pre_aset = content.split("<AdaptationSet").next().unwrap_or(content);
    let mpd_base = extract_xml_tag(pre_aset, "BaseURL")
        .map(|u| resolve_url(&u, base_url))
        .unwrap_or_else(|| base_url.to_string());

    let adaptation_blocks: Vec<&str> = if content.contains("<AdaptationSet") {
        content.split("<AdaptationSet").skip(1).collect()
    } else {
        vec![content]
    };

    for aset in adaptation_blocks {
        let aset_tag_end = aset.find('>').unwrap_or(aset.len());
        let aset_attrs = &aset[..aset_tag_end];
        let aset_mime = extract_xml_attr(aset_attrs, "mimeType")
            .unwrap_or_default()
            .to_lowercase();
        let aset_lang = extract_xml_attr(aset_attrs, "lang");
        let aset_content_type = extract_xml_attr(aset_attrs, "contentType").unwrap_or_default();
        let aset_body = aset.split("</AdaptationSet>").next().unwrap_or(aset);
        let aset_pre_rep = aset_body
            .split("<Representation")
            .next()
            .unwrap_or(aset_body);
        let aset_base = extract_xml_tag(aset_pre_rep, "BaseURL")
            .map(|u| resolve_url(&u, &mpd_base))
            .unwrap_or_else(|| mpd_base.clone());
        let aset_seg_count = count_dash_segments(aset_body, content);

        for chunk in aset_body.split("<Representation").skip(1) {
            let tag_end = chunk.find('>').unwrap_or(chunk.len());
            let attrs = &chunk[..tag_end];
            let self_closing = attrs.trim_end().ends_with('/');
            let rep_body = if self_closing {
                ""
            } else {
                let body = chunk.get(tag_end + 1..).unwrap_or("");
                let rep_end = body.find("</Representation>").unwrap_or(body.len());
                &body[..rep_end]
            };

            let id = extract_xml_attr(attrs, "id")
                .unwrap_or_else(|| format!("rep-{}", qualities.len() + audio_tracks.len() + subtitle_tracks.len()));
            let bw = extract_xml_attr(attrs, "bandwidth").and_then(|s| s.parse::<u64>().ok());
            let width = extract_xml_attr(attrs, "width").and_then(|s| s.parse::<u32>().ok());
            let height = extract_xml_attr(attrs, "height").and_then(|s| s.parse::<u32>().ok());
            let mime = extract_xml_attr(attrs, "mimeType")
                .map(|m| m.to_lowercase())
                .unwrap_or_else(|| aset_mime.clone());
            let lang = extract_xml_attr(attrs, "lang")
                .or_else(|| aset_lang.clone())
                .unwrap_or_else(|| "und".into());
            let codecs = extract_xml_attr(attrs, "codecs");

            let rep_base_tag = extract_xml_tag(rep_body, "BaseURL");
            let direct_url = rep_base_tag
                .as_ref()
                .map(|u| resolve_url(u, &aset_base))
                .unwrap_or_else(|| aset_base.clone());

            let rep_segs = count_dash_segments(rep_body, content);
            if total_segments_count == 0 {
                if rep_segs > 0 {
                    total_segments_count = rep_segs;
                } else if aset_seg_count > 0 {
                    total_segments_count = aset_seg_count;
                } else if rep_base_tag.is_some() {
                    total_segments_count = 1;
                }
            }

            if width.is_some() || height.is_some() || mime.starts_with("video") {
                let label = match (height, bw) {
                    (Some(h), Some(b)) => format!("{h}p ({:.2} Mbps)", b as f64 / 1_000_000.0),
                    (Some(h), None) => format!("{h}p"),
                    _ => format!("Video ({id})"),
                };
                let mpd_dur = extract_xml_attr(content, "mediaPresentationDuration")
                    .and_then(|raw| parse_iso8601_duration_secs(&raw));
                let est_sz = match (mpd_dur, bw) {
                    (Some(d), Some(b)) if d > 0.0 && b > 0 => Some(((d * b as f64) / 8.0) as u64),
                    _ => None,
                };
                qualities.push(MediaQuality {
                    id,
                    label,
                    width,
                    height,
                    bandwidth: bw,
                    url: direct_url,
                    duration_secs: mpd_dur,
                    estimated_size_bytes: est_sz,
                    segments_count: if rep_segs > 0 {
                        Some(rep_segs)
                    } else if aset_seg_count > 0 {
                        Some(aset_seg_count)
                    } else {
                        None
                    },
                    codecs,
                    audio_group: None,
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
                    language: lang,
                    url: Some(direct_url),
                });
            } else if aset_content_type == "text" || mime.starts_with("text/") || mime.contains("vtt") || mime.contains("ttml") {
                // Subtitle/caption track
                subtitle_tracks.push(MediaAudioTrack {
                    id: id.clone(),
                    name: format!("Subtitle ({})", lang),
                    language: lang,
                    url: Some(direct_url),
                });
            }
        }
    }

    qualities.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then_with(|| b.bandwidth.unwrap_or(0).cmp(&a.bandwidth.unwrap_or(0)))
    });

    let mpd_dur = extract_xml_attr(content, "mediaPresentationDuration")
        .and_then(|raw| parse_iso8601_duration_secs(&raw));

    if qualities.is_empty() {
        qualities.push(MediaQuality {
            id: "dash-default".into(),
            label: "Best Available".into(),
            width: None,
            height: None,
            bandwidth: None,
            url: base_url.to_string(),
            duration_secs: mpd_dur,
            estimated_size_bytes: None,
            segments_count: if total_segments_count > 0 {
                Some(total_segments_count)
            } else {
                None
            },
            codecs: None,
            audio_group: None,
        });
    } else {
        // Mark recommended quality
        let rec_idx = qualities.iter().position(|q| q.height.unwrap_or(0) <= 1080).unwrap_or(0);
        qualities[rec_idx].label = format!("{} ★ Recommended", qualities[rec_idx].label);
    }

    let est_total = qualities.first().and_then(|q| q.estimated_size_bytes);

    MediaAnalysis {
        kind: MediaKind::Dash,
        master_url: base_url.to_string(),
        qualities,
        audio_tracks,
        subtitle_tracks,
        segments_count: total_segments_count,
        protection: inspect_manifest_protection(content),
        duration_secs: mpd_dur,
        estimated_size_bytes: est_total,
    }
}

fn extract_xml_attr(attrs: &str, key: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{key}={quote}");
        let mut pos = 0usize;
        while let Some(rel) = attrs[pos..].find(&needle) {
            let idx = pos + rel;
            let boundary_ok = idx == 0 || attrs.as_bytes()[idx - 1].is_ascii_whitespace();
            if boundary_ok {
                let start = idx + needle.len();
                if let Some(end) = attrs[start..].find(quote) {
                    return Some(attrs[start..start + end].to_string());
                }
            }
            pos = idx + 1;
        }
    }
    None
}

fn extract_xml_tag(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start_tag = body.find(&open)?;
    let gt = body[start_tag..].find('>')? + start_tag + 1;
    let close = format!("</{tag}>");
    let end = body[gt..].find(&close)? + gt;
    Some(body[gt..end].trim().to_string())
}

fn with_identity_encoding(
    headers: Option<&std::collections::HashMap<String, String>>,
) -> std::collections::HashMap<String, String> {
    let mut map = headers.cloned().unwrap_or_default();
    let has_ae = map
        .keys()
        .any(|k| k.eq_ignore_ascii_case("accept-encoding"));
    if !has_ae {
        map.insert("Accept-Encoding".to_string(), "identity".to_string());
    }
    map
}

fn is_retryable_http(status: u16) -> bool {
    status == 408 || status == 429 || (500..=599).contains(&status)
}

async fn fetch_text_with_headers(
    client: &NetworkClient,
    url: &str,
    headers: Option<&std::collections::HashMap<String, String>>,
) -> Result<String, MediaError> {
    let hdrs = with_identity_encoding(headers);
    let mut last_err: Option<MediaError> = None;
    for attempt in 0..4u32 {
        match client.get_range_with_headers(url, None, Some(&hdrs)).await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.text().await {
                        Ok(txt) => return Ok(txt),
                        Err(e) => {
                            last_err = Some(MediaError::Ffmpeg(format!(
                                "error decoding manifest body: {e}"
                            )));
                        }
                    }
                } else if is_retryable_http(status.as_u16()) {
                    last_err = Some(MediaError::Ffmpeg(format!(
                        "HTTP {status} fetching media manifest"
                    )));
                } else {
                    return Err(MediaError::Ffmpeg(format!(
                        "HTTP {status} fetching media manifest"
                    )));
                }
            }
            Err(e) => {
                last_err = Some(MediaError::Network(e));
            }
        }
        if attempt < 3 {
            let ms = 300u64 << attempt;
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
    }
    Err(last_err.unwrap_or_else(|| MediaError::Ffmpeg("Failed to fetch manifest".into())))
}

async fn fetch_bytes_resilient(
    client: &NetworkClient,
    url: &str,
    range: Option<(u64, Option<u64>)>,
    headers: Option<&std::collections::HashMap<String, String>>,
) -> Result<Vec<u8>, MediaError> {
    let hdrs = with_identity_encoding(headers);
    let mut last_err: Option<MediaError> = None;
    for attempt in 0..4u32 {
        match client.get_range_with_headers(url, range, Some(&hdrs)).await {
            Ok(resp) => {
                let status = resp.status();
                let ok_status = if range.is_some() {
                    status.as_u16() == 206
                } else {
                    status.is_success()
                };
                if ok_status {
                    match resp.bytes().await {
                        Ok(b) => return Ok(b.to_vec()),
                        Err(e) => {
                            last_err = Some(MediaError::Ffmpeg(format!(
                                "error decoding response body: {e}"
                            )));
                        }
                    }
                } else if is_retryable_http(status.as_u16()) {
                    last_err = Some(MediaError::Ffmpeg(format!(
                        "HTTP {status} fetching media segment"
                    )));
                } else {
                    return Err(MediaError::Ffmpeg(format!(
                        "HTTP {status} fetching media bytes"
                    )));
                }
            }
            Err(e) => {
                last_err = Some(MediaError::Network(e));
            }
        }
        if attempt < 3 {
            let ms = 300u64 << attempt;
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
    }
    Err(last_err.unwrap_or_else(|| MediaError::Ffmpeg("Failed to fetch media segment".into())))
}

async fn fetch_bytes_with_headers(
    client: &NetworkClient,
    url: &str,
    headers: Option<&std::collections::HashMap<String, String>>,
) -> Result<Vec<u8>, MediaError> {
    fetch_bytes_resilient(client, url, None, headers).await
}

pub async fn analyze_media_url(
    client: &NetworkClient,
    url: &str,
) -> Result<MediaAnalysis, MediaError> {
    analyze_media_url_with_headers(client, url, None).await
}

pub async fn analyze_media_url_with_headers(
    client: &NetworkClient,
    url: &str,
    headers: Option<&std::collections::HashMap<String, String>>,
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
                duration_secs: None,
                estimated_size_bytes: None,
                segments_count: Some(1),
                codecs: None,
                audio_group: None,
            }],
            audio_tracks: vec![],
            subtitle_tracks: vec![],
            segments_count: 1,
            protection: DrmDiagnosticReport {
                status: ProtectionStatus::UnencryptedMedia,
                scheme: None,
                has_pssh: false,
                detected_systems: vec![],
                notes: "Direct media file.".into(),
            },
            duration_secs: None,
            estimated_size_bytes: None,
        });
    }

    let text = fetch_text_with_headers(client, url, headers).await?;
    if text.contains("#EXTM3U") {
        let mut analysis = parse_hls_manifest(&text, url);
        if text.contains("#EXT-X-STREAM-INF") && analysis.segments_count == 0 {
            if let Some(best_url) = analysis.qualities.first().map(|q| q.url.clone()) {
                if let Ok(var_text) = fetch_text_with_headers(client, &best_url, headers).await {
                    let var = parse_hls_manifest(&var_text, &best_url);
                    analysis.segments_count = var.segments_count;
                    analysis.duration_secs = var.duration_secs;
                    if let Some(dur) = var.duration_secs {
                        for q in &mut analysis.qualities {
                            q.duration_secs = Some(dur);
                            q.segments_count = Some(var.segments_count);
                            if let Some(bw) = q.bandwidth {
                                if bw > 0 && dur > 0.0 {
                                    q.estimated_size_bytes = Some(((dur * bw as f64) / 8.0) as u64);
                                }
                            }
                        }
                        analysis.estimated_size_bytes = analysis
                            .qualities
                            .first()
                            .and_then(|q| q.estimated_size_bytes);
                    }
                }
            }
        }
        return Ok(analysis);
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
            duration_secs: None,
            estimated_size_bytes: None,
            segments_count: None,
            codecs: None,
            audio_group: None,
        }],
        audio_tracks: vec![],
        subtitle_tracks: vec![],
        segments_count: 0,
        protection: inspect_manifest_protection(&text),
        duration_secs: None,
        estimated_size_bytes: None,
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
        let decoded = raw.trim().replace("&amp;", "&");
        let trimmed = decoded.trim();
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

    // Also scan inline JSON/JS strings (including escaped https:\/\/ URLs and magnet:? links)
    let normalized = html.replace("\\/", "/");
    for scheme in ["https://", "http://", "magnet:?"] {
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

fn find_ascii_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    h.windows(n.len()).position(|w| w.eq_ignore_ascii_case(n))
}

pub fn extract_browse_result(html: &str, base_url: &str) -> BrowsePageResult {
    let title = if let Some(s) = find_ascii_ci(html, "<title") {
        let rest = &html[s..];
        if let Some(e_rel) = find_ascii_ci(rest, "</title>") {
            rest[..e_rel]
                .find('>')
                .map(|gt| strip_html_tags(&rest[gt + 1..e_rel]))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| base_url.to_string())
        } else {
            base_url.to_string()
        }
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
    download_and_mux_with_ffmpeg_with_headers(
        video_url,
        audio_url,
        output_path,
        protection_status,
        None,
    )
    .await
}

/// Downloads an unencrypted HLS/DASH stream or muxes separate video+audio via FFmpeg with HTTP headers.
pub async fn download_and_mux_with_ffmpeg_with_headers(
    video_url: &str,
    audio_url: Option<&str>,
    output_path: &Path,
    protection_status: ProtectionStatus,
    headers: Option<&std::collections::HashMap<String, String>>,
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
        let _ = (video_url, audio_url, output_path, headers);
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
        let mut user_agent: Option<String> = None;
        let mut header_lines = String::new();
        if let Some(hdrs) = headers {
            for (k, v) in hdrs {
                if k.eq_ignore_ascii_case("user-agent") {
                    user_agent = Some(v.clone());
                } else if !v.is_empty() {
                    header_lines.push_str(k);
                    header_lines.push_str(": ");
                    header_lines.push_str(v);
                    header_lines.push_str("\r\n");
                }
            }
        }

        let mut cmd = Command::new(ffmpeg_bin);
        cmd.arg("-y");
        if let Some(ua) = &user_agent {
            cmd.args(["-user_agent", ua]);
        }
        if !header_lines.is_empty() {
            cmd.args(["-headers", &header_lines]);
        }
        cmd.args([
            "-http_persistent",
            "1",
            "-multiple_requests",
            "1",
            "-i",
            video_url,
        ]);
        if let Some(aud) = audio_url {
            if let Some(ua) = &user_agent {
                cmd.args(["-user_agent", ua]);
            }
            if !header_lines.is_empty() {
                cmd.args(["-headers", &header_lines]);
            }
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
        cmd.args(["-c", "copy"]);
        let ext = output_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "mp4" | "m4v" | "mov") {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(output_path.to_string_lossy().as_ref());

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

type ByteRange = (u64, Option<u64>);
type HlsInitMap = (String, Option<ByteRange>);

fn parse_hls_byterange(raw: &str, prev_end: &mut u64) -> Option<ByteRange> {
    let mut parts = raw.trim().split('@');
    let len = parts.next()?.parse::<u64>().ok()?;
    let offset = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(*prev_end);
    if len == 0 {
        return None;
    }
    let end = offset + len - 1;
    *prev_end = end + 1;
    Some((offset, Some(end)))
}

fn parse_hls_map_tag(map_attrs: &str, base_url: &str) -> Option<HlsInitMap> {
    let uri = parse_attr(map_attrs, "URI")?;
    let mut dummy_prev = 0u64;
    let br = parse_attr(map_attrs, "BYTERANGE")
        .and_then(|raw| parse_hls_byterange(&raw, &mut dummy_prev));
    Some((resolve_url(&uri, base_url), br))
}

/// Pure-Rust HLS (.m3u8) segment downloader (supports unencrypted and AES-128 clear-key streams)
/// that works on Android and Desktop without FFmpeg.
pub async fn download_hls_to_file<F>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    download_hls_to_file_with_headers(client, m3u8_url, output_path, None, on_progress).await
}

#[derive(Debug, Clone, Default)]
struct SegmentResumeState {
    next_seg_index: usize,
    bytes_written: u64,
    total_segs: usize,
    media_sequence: u64,
}

impl SegmentResumeState {
    fn decode(raw: &str) -> Self {
        let mut parts = raw.trim().split(':');
        let next_seg_index = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let bytes_written = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let total_segs = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let media_sequence = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        Self {
            next_seg_index,
            bytes_written,
            total_segs,
            media_sequence,
        }
    }

    fn encode(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.next_seg_index, self.bytes_written, self.total_segs, self.media_sequence
        )
    }
}

fn part_and_state_paths(output_path: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let fname = output_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "video.mp4".to_string());
    let part = output_path.with_file_name(format!(".{fname}.part"));
    let state = output_path.with_file_name(format!(".{fname}.adm_state"));
    (part, state)
}

/// Pure-Rust HLS (.m3u8) segment downloader with custom HTTP headers (`Referer`, `Origin`, `Cookie`, `User-Agent`).
pub async fn download_hls_to_file_with_headers<F>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    download_hls_to_file_resumable(
        client,
        m3u8_url,
        output_path,
        headers,
        None,
        on_progress,
        |_| {},
    )
    .await
}

/// Resumable HLS (.m3u8) downloader persisting completed segment index (`Part X of Y`) across pauses and network switches.
pub async fn download_hls_to_file_resumable<F, S>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    pause_flag: Option<&std::sync::atomic::AtomicBool>,
    on_progress: F,
    on_status: S,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
    S: FnMut(&str),
{
    download_hls_to_file_resumable_with_concurrency(
        client,
        m3u8_url,
        output_path,
        headers,
        pause_flag,
        12,
        on_progress,
        on_status,
    )
    .await
}

/// Resumable HLS (.m3u8) downloader with configurable segment concurrency (Turbo=16, Balanced=10, Saver=4).
#[allow(clippy::too_many_arguments)]
pub async fn download_hls_to_file_resumable_with_concurrency<F, S>(
    client: &NetworkClient,
    m3u8_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    pause_flag: Option<&std::sync::atomic::AtomicBool>,
    concurrency: usize,
    mut on_progress: F,
    mut on_status: S,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
    S: FnMut(&str),
{
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    let chunk_size = concurrency.clamp(2, 24);

    let mut playlist_url = m3u8_url.to_string();
    let mut text = fetch_text_with_headers(client, &playlist_url, headers)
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
            text = fetch_text_with_headers(client, &playlist_url, headers)
                .await
                .map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
            let variant_prot = inspect_manifest_protection(&text);
            if matches!(variant_prot.status, ProtectionStatus::DrmProtectedMedia) {
                return Err(MediaError::DrmProtected(
                    "Variant stream contains DRM protection; cannot download.".into(),
                ));
            }
        }
    }

    #[derive(Clone)]
    struct HlsSeg {
        url: String,
        seq: u64,
        key: Option<HlsKeySpec>,
        init: Option<HlsInitMap>,
        byte_range: Option<ByteRange>,
    }

    let mut media_sequence: u64 = 0;
    let mut current_key: Option<HlsKeySpec> = None;
    let mut current_init: Option<HlsInitMap> = None;
    let mut next_byterange: Option<ByteRange> = None;
    let mut prev_range_end: u64 = 0;
    let mut segments: Vec<HlsSeg> = Vec::new();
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
                .unwrap_or_default()
                .to_uppercase();
            if method == "NONE" {
                current_key = None;
            } else if method == "AES-128" {
                let uri = parse_attr(key_attrs, "URI")
                    .ok_or_else(|| MediaError::Ffmpeg("AES-128 key missing URI".into()))?;
                let explicit_iv = parse_attr(key_attrs, "IV").and_then(|v| parse_hex_iv(&v));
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
        if let Some(map_attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(parsed_map) = parse_hls_map_tag(map_attrs, &playlist_url) {
                current_init = Some(parsed_map);
            }
            continue;
        }
        if let Some(br) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            if let Some(range) = parse_hls_byterange(br, &mut prev_range_end) {
                next_byterange = Some(range);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        segments.push(HlsSeg {
            url: resolve_url(line, &playlist_url),
            seq: media_sequence + seg_idx,
            key: current_key.clone(),
            init: current_init.clone(),
            byte_range: next_byterange.take(),
        });
        seg_idx += 1;
    }

    if segments.is_empty() {
        return Err(MediaError::Ffmpeg(
            "No downloadable media segments found in HLS playlist".into(),
        ));
    }

    // Pre-fetch any unique AES-128 keys referenced by the playlist.
    let mut key_cache: HashMap<String, [u8; 16]> = HashMap::new();
    for seg in &segments {
        if let Some(spec) = &seg.key {
            if !key_cache.contains_key(&spec.key_uri) {
                let key_bytes = fetch_bytes_with_headers(client, &spec.key_uri, headers)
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

    let is_live_playlist = !text.contains("#EXT-X-ENDLIST");
    let (part_path, state_path) = part_and_state_paths(output_path);
    let mut resume_state = if let Ok(raw) = tokio::fs::read_to_string(&state_path).await {
        SegmentResumeState::decode(&raw)
    } else {
        SegmentResumeState::default()
    };
    let part_len = tokio::fs::metadata(&part_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if media_sequence > resume_state.media_sequence && resume_state.total_segs > 0 {
        let shift = (media_sequence - resume_state.media_sequence) as usize;
        resume_state.next_seg_index = resume_state.next_seg_index.saturating_sub(shift);
    }
    if resume_state.next_seg_index > segments.len() || part_len < resume_state.bytes_written {
        resume_state = SegmentResumeState::default();
    }

    let mut total_segs = segments.len();
    let mut done_segs = resume_state.next_seg_index;
    let mut total_bytes = resume_state.bytes_written;
    if done_segs > 0 {
        on_progress(total_bytes, done_segs, total_segs);
    }

    let hdrs_owned = headers.cloned();
    let raw_file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(&part_path)
        .await?;
    raw_file.set_len(total_bytes).await?;
    let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, raw_file);
    file.seek(std::io::SeekFrom::Start(total_bytes)).await?;

    let mut last_written_init: Option<HlsInitMap> = if done_segs > 0 {
        segments.get(done_segs - 1).and_then(|s| s.init.clone())
    } else {
        None
    };
    let mut next_spawn_idx = done_segs;
    let mut completed_buf: std::collections::BTreeMap<usize, Vec<u8>> =
        std::collections::BTreeMap::new();
    let mut set = tokio::task::JoinSet::new();
    let max_reorder_window = chunk_size.saturating_mul(3).max(chunk_size);
    let mut last_state_save_seg = done_segs;
    let mut last_seen_seq = segments.last().map(|s| s.seq).unwrap_or(0);
    let mut live_ended = !is_live_playlist;
    let mut empty_polls = 0u8;

    loop {
        if pause_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
            set.abort_all();
            file.flush().await?;
            let st = SegmentResumeState {
                next_seg_index: done_segs,
                bytes_written: total_bytes,
                total_segs,
                media_sequence,
            };
            let _ = tokio::fs::write(&state_path, st.encode()).await;
            return Err(MediaError::Paused);
        }

        while set.len() < chunk_size
            && next_spawn_idx < total_segs
            && next_spawn_idx.saturating_sub(done_segs) < max_reorder_window
        {
            let idx = next_spawn_idx;
            next_spawn_idx += 1;
            let seg = &segments[idx];
            let c = client.clone();
            let u = seg.url.clone();
            let seq = seg.seq;
            let br = seg.byte_range;
            let h = hdrs_owned.clone();
            let key_and_iv = seg.key.as_ref().and_then(|spec| {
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
                let res = fetch_bytes_resilient(&c, &u, br, h.as_ref()).await;
                let decrypted = match (res, key_and_iv) {
                    (Ok(raw), Some((key, iv))) => decrypt_aes128_cbc(&raw, &key, &iv),
                    (other, _) => other,
                };
                (idx, decrypted)
            });
        }

        let Some(res) = set.join_next().await else {
            if !live_ended && empty_polls < 3 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                if pause_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    continue;
                }
                if let Ok(live_text) = fetch_text_with_headers(client, &playlist_url, headers).await
                {
                    if live_text.contains("#EXT-X-ENDLIST") {
                        live_ended = true;
                    }
                    let mut live_seq: u64 = 0;
                    let mut live_idx: u64 = 0;
                    let mut live_key: Option<HlsKeySpec> = None;
                    let mut live_init: Option<HlsInitMap> = None;
                    let mut live_br: Option<ByteRange> = None;
                    let mut live_prev_end: u64 = 0;
                    let mut added = 0usize;
                    for raw in live_text.lines() {
                        let line = raw.trim();
                        if line.is_empty() {
                            continue;
                        }
                        if let Some(seq_str) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
                            if let Ok(seq) = seq_str.trim().parse::<u64>() {
                                live_seq = seq;
                            }
                            continue;
                        }
                        if let Some(key_attrs) = line.strip_prefix("#EXT-X-KEY:") {
                            let method = parse_attr(key_attrs, "METHOD")
                                .unwrap_or_default()
                                .to_uppercase();
                            if method == "NONE" {
                                live_key = None;
                            } else if method == "AES-128" {
                                if let Some(uri) = parse_attr(key_attrs, "URI") {
                                    let explicit_iv =
                                        parse_attr(key_attrs, "IV").and_then(|v| parse_hex_iv(&v));
                                    live_key = Some(HlsKeySpec {
                                        key_uri: resolve_url(&uri, &playlist_url),
                                        explicit_iv,
                                    });
                                }
                            }
                            continue;
                        }
                        if let Some(map_attrs) = line.strip_prefix("#EXT-X-MAP:") {
                            if let Some(pm) = parse_hls_map_tag(map_attrs, &playlist_url) {
                                live_init = Some(pm);
                            }
                            continue;
                        }
                        if let Some(br) = line.strip_prefix("#EXT-X-BYTERANGE:") {
                            if let Some(r) = parse_hls_byterange(br, &mut live_prev_end) {
                                live_br = Some(r);
                            }
                            continue;
                        }
                        if line.starts_with('#') {
                            continue;
                        }
                        let seq = live_seq + live_idx;
                        live_idx += 1;
                        if seq > last_seen_seq {
                            last_seen_seq = seq;
                            segments.push(HlsSeg {
                                url: resolve_url(line, &playlist_url),
                                seq,
                                key: live_key.clone(),
                                init: live_init.clone(),
                                byte_range: live_br.take(),
                            });
                            added += 1;
                        } else {
                            live_br.take();
                        }
                    }
                    if added > 0 {
                        total_segs = segments.len();
                        empty_polls = 0;
                        continue;
                    }
                }
                empty_polls += 1;
                if empty_polls < 3 && !live_ended {
                    continue;
                }
            }
            break;
        };
        let (idx, data) = res.map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
        match data {
            Ok(b) => {
                completed_buf.insert(idx, b);
            }
            Err(e) => {
                set.abort_all();
                on_status(&format!("Reconnecting... (Part {done_segs}/{total_segs})"));
                let _ = file.flush().await;
                let st = SegmentResumeState {
                    next_seg_index: done_segs,
                    bytes_written: total_bytes,
                    total_segs,
                    media_sequence,
                };
                let _ = tokio::fs::write(&state_path, st.encode()).await;
                return Err(e);
            }
        }

        while let Some(bytes) = completed_buf.remove(&done_segs) {
            if let Some(init_spec) = &segments[done_segs].init {
                if last_written_init.as_ref() != Some(init_spec) {
                    let init_bytes = fetch_bytes_resilient(
                        client,
                        &init_spec.0,
                        init_spec.1,
                        hdrs_owned.as_ref(),
                    )
                    .await?;
                    total_bytes += init_bytes.len() as u64;
                    file.write_all(&init_bytes).await?;
                    last_written_init = Some(init_spec.clone());
                }
            }
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
            done_segs += 1;
            on_progress(total_bytes, done_segs, total_segs);
        }

        if done_segs.saturating_sub(last_state_save_seg) >= chunk_size || done_segs == total_segs {
            file.flush().await?;
            let st = SegmentResumeState {
                next_seg_index: done_segs,
                bytes_written: total_bytes,
                total_segs,
                media_sequence,
            };
            let _ = tokio::fs::write(&state_path, st.encode()).await;
            last_state_save_seg = done_segs;
        }
    }

    file.flush().await?;
    drop(file);
    finalize_stream_output(&part_path, output_path).await?;
    let _ = tokio::fs::remove_file(&state_path).await;
    Ok(total_bytes)
}

async fn finalize_stream_output(part_path: &Path, output_path: &Path) -> Result<(), MediaError> {
    let is_mp4 = output_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if is_mp4 {
        let ffmpeg_bin = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        if let Ok(out) = tokio::process::Command::new(ffmpeg_bin)
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(part_path)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(output_path)
            .output()
            .await
        {
            if out.status.success()
                && tokio::fs::metadata(output_path)
                    .await
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
            {
                let _ = tokio::fs::remove_file(part_path).await;
                return Ok(());
            }
        }
        // If ffmpeg is unavailable (e.g. Android), inspect for raw MPEG-TS sync byte 0x47
        if let Ok(mut f) = tokio::fs::File::open(part_path).await {
            use tokio::io::AsyncReadExt as _;
            let mut head = [0u8; 192];
            if let Ok(n) = f.read(&mut head).await {
                if n >= 189 && head[0] == 0x47 && head[188] == 0x47 {
                    let ts_path = output_path.with_extension("ts");
                    tokio::fs::rename(part_path, &ts_path).await?;
                    return Ok(());
                }
            }
        }
    }
    tokio::fs::rename(part_path, output_path).await?;
    Ok(())
}

fn expand_dash_fmt_token(out: &mut String, prefix: &str, value: u64) {
    while let Some(start) = out.find(prefix) {
        let after_prefix = start + prefix.len();
        let Some(end_rel) = out[after_prefix..].find("d$") else {
            break;
        };
        let fmt_spec = &out[after_prefix..after_prefix + end_rel];
        let formatted = if let Some(w_str) = fmt_spec.strip_prefix('0') {
            let w = w_str.parse::<usize>().unwrap_or(1);
            format!("{value:0w$}")
        } else {
            let w = fmt_spec.parse::<usize>().unwrap_or(1);
            format!("{value:w$}")
        };
        out.replace_range(start..after_prefix + end_rel + 2, &formatted);
    }
}

fn expand_dash_template(
    template: &str,
    rep_id: &str,
    number: u64,
    time: u64,
    bandwidth: u64,
) -> String {
    let mut out = template
        .replace("$RepresentationID$", rep_id)
        .replace("$Bandwidth$", &bandwidth.to_string())
        .replace("$Number$", &number.to_string())
        .replace("$Time$", &time.to_string());
    expand_dash_fmt_token(&mut out, "$Number%", number);
    expand_dash_fmt_token(&mut out, "$Time%", time);
    out
}

fn parse_iso8601_duration_secs(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('P') {
        return None;
    }
    let mut total = 0.0f64;
    let mut in_time = false;
    let mut num = String::new();
    for ch in trimmed[1..].chars() {
        if ch == 'T' {
            in_time = true;
            num.clear();
        } else if ch.is_ascii_digit() || ch == '.' {
            num.push(ch);
        } else if let Ok(v) = num.parse::<f64>() {
            match (in_time, ch) {
                (false, 'D' | 'd') => total += v * 86400.0,
                (true, 'H' | 'h') => total += v * 3600.0,
                (true, 'M' | 'm') => total += v * 60.0,
                (true, 'S' | 's') => total += v,
                _ => {}
            }
            num.clear();
        } else {
            num.clear();
        }
    }
    if total > 0.0 {
        Some(total)
    } else {
        None
    }
}

fn extract_dash_segment_urls(
    mpd_xml: &str,
    mpd_url: &str,
) -> Result<(Option<String>, Vec<String>), MediaError> {
    extract_dash_track_segment_urls(mpd_xml, mpd_url, false)
}

#[allow(dead_code)]
fn extract_dash_audio_segment_urls(
    mpd_xml: &str,
    mpd_url: &str,
) -> Result<(Option<String>, Vec<String>), MediaError> {
    extract_dash_track_segment_urls(mpd_xml, mpd_url, true)
}

fn extract_dash_track_segment_urls(
    mpd_xml: &str,
    mpd_url: &str,
    want_audio: bool,
) -> Result<(Option<String>, Vec<String>), MediaError> {
    let mut best_bw: u64 = 0;
    let mut best_rep_id = String::new();
    let mut best_rep_body = String::new();
    let mut best_aset_body = String::new();
    let mut best_base_url = mpd_url.to_string();
    let mut found_target = false;

    let pre_aset = mpd_xml.split("<AdaptationSet").next().unwrap_or(mpd_xml);
    let mpd_base = extract_xml_tag(pre_aset, "BaseURL")
        .map(|u| resolve_url(&u, mpd_url))
        .unwrap_or_else(|| mpd_url.to_string());

    let adaptation_blocks: Vec<&str> = if mpd_xml.contains("<AdaptationSet") {
        mpd_xml.split("<AdaptationSet").skip(1).collect()
    } else {
        vec![mpd_xml]
    };

    for aset in adaptation_blocks {
        let aset_tag_end = aset.find('>').unwrap_or(aset.len());
        let aset_attrs = &aset[..aset_tag_end];
        let aset_mime = extract_xml_attr(aset_attrs, "mimeType")
            .unwrap_or_default()
            .to_lowercase();
        let aset_body = aset.split("</AdaptationSet>").next().unwrap_or(aset);
        let aset_pre_rep = aset_body
            .split("<Representation")
            .next()
            .unwrap_or(aset_body);
        let aset_base = extract_xml_tag(aset_pre_rep, "BaseURL")
            .map(|u| resolve_url(&u, &mpd_base))
            .unwrap_or_else(|| mpd_base.clone());

        for chunk in aset_body.split("<Representation").skip(1) {
            let tag_end = chunk.find('>').unwrap_or(chunk.len());
            let attrs = &chunk[..tag_end];
            let self_closing = attrs.trim_end().ends_with('/');
            let rep_body = if self_closing {
                ""
            } else {
                let body = chunk.get(tag_end + 1..).unwrap_or("");
                let rep_end = body.find("</Representation>").unwrap_or(body.len());
                &body[..rep_end]
            };

            let mime = extract_xml_attr(attrs, "mimeType")
                .map(|m| m.to_lowercase())
                .unwrap_or_else(|| aset_mime.clone());
            let is_video = mime.starts_with("video")
                || extract_xml_attr(attrs, "width").is_some()
                || extract_xml_attr(attrs, "height").is_some();
            let is_audio = mime.starts_with("audio");
            let matches_target = if want_audio { is_audio } else { is_video };
            if want_audio && !is_audio {
                continue;
            }
            if !want_audio && found_target && !is_video {
                continue;
            }
            let bw = extract_xml_attr(attrs, "bandwidth")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if (!found_target && matches_target)
                || (matches_target == found_target && (bw >= best_bw || best_rep_id.is_empty()))
            {
                found_target = matches_target;
                best_bw = bw;
                best_rep_id = extract_xml_attr(attrs, "id").unwrap_or_else(|| "0".into());
                best_rep_body = rep_body.to_string();
                best_aset_body = aset_body.to_string();
                best_base_url = aset_base.clone();
            }
        }
    }

    if want_audio && !found_target {
        return Err(MediaError::Ffmpeg(
            "No audio AdaptationSet found in DASH MPD".into(),
        ));
    }

    // 1. Direct <BaseURL> inside the best <Representation>
    if let Some(base) = extract_xml_tag(&best_rep_body, "BaseURL") {
        if !best_rep_body.contains("<SegmentList") && !best_rep_body.contains("<SegmentTemplate") {
            return Ok((None, vec![resolve_url(&base, &best_base_url)]));
        }
    }

    // 2. <SegmentList> scoped to Representation or its AdaptationSet
    let list_scope = if best_rep_body.contains("<SegmentList") {
        best_rep_body.as_str()
    } else if best_aset_body.contains("<SegmentList") {
        best_aset_body.as_str()
    } else {
        ""
    };
    if !list_scope.is_empty() {
        let init = list_scope
            .split("<Initialization")
            .nth(1)
            .and_then(|s| extract_xml_attr(s, "sourceURL"))
            .map(|u| resolve_url(&u, &best_base_url));
        let mut segs = Vec::new();
        for seg_part in list_scope.split("<SegmentURL").skip(1) {
            if let Some(media) = extract_xml_attr(seg_part, "media") {
                segs.push(resolve_url(&media, &best_base_url));
            }
        }
        if !segs.is_empty() {
            return Ok((init, segs));
        }
    }

    // 3. <SegmentTemplate ...> scoped to Representation or its AdaptationSet
    let tmpl_scope = if best_rep_body.contains("<SegmentTemplate") {
        best_rep_body.as_str()
    } else if best_aset_body.contains("<SegmentTemplate") {
        best_aset_body.as_str()
    } else {
        ""
    };
    if let Some(tmpl_part) = tmpl_scope.split("<SegmentTemplate").nth(1) {
        let tag_end = tmpl_part.find('>').unwrap_or(tmpl_part.len());
        let attrs = &tmpl_part[..tag_end];
        let tmpl_body = tmpl_part
            .split("</SegmentTemplate>")
            .next()
            .unwrap_or(tmpl_part);
        let init = extract_xml_attr(attrs, "initialization").map(|t| {
            resolve_url(
                &expand_dash_template(&t, &best_rep_id, 0, 0, best_bw),
                &best_base_url,
            )
        });
        let media_tmpl = extract_xml_attr(attrs, "media").ok_or_else(|| {
            MediaError::Ffmpeg("DASH SegmentTemplate missing media attribute".into())
        })?;
        let start_num = extract_xml_attr(attrs, "startNumber")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1);

        let timescale = extract_xml_attr(attrs, "timescale")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1)
            .max(1);
        let pto = extract_xml_attr(attrs, "presentationTimeOffset")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let total_secs_opt = extract_xml_attr(mpd_xml, "mediaPresentationDuration")
            .and_then(|raw| parse_iso8601_duration_secs(&raw));

        if let Some(tl) = tmpl_body.split("<SegmentTimeline>").nth(1) {
            let tl_end = tl.find("</SegmentTimeline>").unwrap_or(tl.len());
            let mut segs = Vec::new();
            let mut cur_time: u64 = pto;
            let mut cur_num: u64 = start_num;
            let period_end_ticks =
                total_secs_opt.map(|s| ((s * timescale as f64).round() as u64).saturating_add(pto));
            for s_tag in tl[..tl_end].split("<S ").skip(1) {
                if let Some(t) = extract_xml_attr(s_tag, "t").and_then(|v| v.parse::<u64>().ok()) {
                    cur_time = t;
                }
                let d = extract_xml_attr(s_tag, "d")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                let repeat_raw = extract_xml_attr(s_tag, "r")
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0);
                let repeat: u64 = if repeat_raw < 0 {
                    if let (Some(end_ticks), true) = (period_end_ticks, d > 0) {
                        end_ticks
                            .saturating_sub(cur_time)
                            .saturating_sub(1)
                            .checked_div(d)
                            .unwrap_or(0)
                            .min(10_000)
                    } else {
                        0
                    }
                } else {
                    repeat_raw as u64
                };
                for _ in 0..=repeat {
                    let expanded = expand_dash_template(
                        &media_tmpl,
                        &best_rep_id,
                        cur_num,
                        cur_time.saturating_sub(pto),
                        best_bw,
                    );
                    segs.push(resolve_url(&expanded, &best_base_url));
                    cur_num += 1;
                    cur_time = cur_time.saturating_add(d);
                }
            }
            if !segs.is_empty() {
                return Ok((init, segs));
            }
        }

        let seg_dur = extract_xml_attr(attrs, "duration")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if seg_dur > 0 {
            let total_secs = total_secs_opt.ok_or_else(|| {
                MediaError::Ffmpeg("DASH SegmentTemplate missing mediaPresentationDuration".into())
            })?;
            let count = ((total_secs * timescale as f64) / seg_dur as f64)
                .ceil()
                .max(1.0) as u64;
            let segs = (0..count)
                .map(|i| {
                    let num = start_num + i;
                    let time = i.saturating_mul(seg_dur).saturating_sub(pto);
                    let expanded =
                        expand_dash_template(&media_tmpl, &best_rep_id, num, time, best_bw);
                    resolve_url(&expanded, &best_base_url)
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
    on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    download_dash_to_file_with_headers(client, mpd_url, output_path, None, on_progress).await
}

/// Pure-Rust DASH (.mpd) segment downloader with custom HTTP headers.
pub async fn download_dash_to_file_with_headers<F>(
    client: &NetworkClient,
    mpd_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    on_progress: F,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
{
    download_dash_to_file_resumable(
        client,
        mpd_url,
        output_path,
        headers,
        None,
        on_progress,
        |_| {},
    )
    .await
}

/// Resumable DASH (.mpd) downloader persisting completed segment index (`Part X of Y`).
pub async fn download_dash_to_file_resumable<F, S>(
    client: &NetworkClient,
    mpd_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    pause_flag: Option<&std::sync::atomic::AtomicBool>,
    on_progress: F,
    on_status: S,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
    S: FnMut(&str),
{
    download_dash_to_file_resumable_with_concurrency(
        client,
        mpd_url,
        output_path,
        headers,
        pause_flag,
        12,
        on_progress,
        on_status,
    )
    .await
}

/// Resumable DASH (.mpd) downloader with configurable segment concurrency.
#[allow(clippy::too_many_arguments)]
pub async fn download_dash_to_file_resumable_with_concurrency<F, S>(
    client: &NetworkClient,
    mpd_url: &str,
    output_path: &Path,
    headers: Option<&std::collections::HashMap<String, String>>,
    pause_flag: Option<&std::sync::atomic::AtomicBool>,
    concurrency: usize,
    mut on_progress: F,
    mut on_status: S,
) -> Result<u64, MediaError>
where
    F: FnMut(u64, usize, usize),
    S: FnMut(&str),
{
    use std::sync::atomic::Ordering;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    let chunk_size = concurrency.clamp(2, 24);

    let text = fetch_text_with_headers(client, mpd_url, headers)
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

    let (part_path, state_path) = part_and_state_paths(output_path);
    let mut resume_state = if let Ok(raw) = tokio::fs::read_to_string(&state_path).await {
        SegmentResumeState::decode(&raw)
    } else {
        SegmentResumeState::default()
    };
    let part_len = tokio::fs::metadata(&part_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if resume_state.next_seg_index > segments.len() || part_len < resume_state.bytes_written {
        resume_state = SegmentResumeState::default();
    }

    let total_segs = segments.len();
    let mut done_segs = resume_state.next_seg_index;
    let mut total_bytes = resume_state.bytes_written;
    if done_segs > 0 {
        on_progress(total_bytes, done_segs, total_segs);
    }

    let hdrs_owned = headers.cloned();
    let raw_file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(&part_path)
        .await?;
    raw_file.set_len(total_bytes).await?;
    let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, raw_file);
    file.seek(std::io::SeekFrom::Start(total_bytes)).await?;

    if done_segs == 0 && total_bytes == 0 {
        if let Some(init) = init_uri {
            let bytes = fetch_bytes_with_headers(client, &init, hdrs_owned.as_ref()).await?;
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
        }
    }

    let mut next_spawn_idx = done_segs;
    let mut completed_buf: std::collections::BTreeMap<usize, Vec<u8>> =
        std::collections::BTreeMap::new();
    let mut set = tokio::task::JoinSet::new();
    let max_reorder_window = chunk_size.saturating_mul(3).max(chunk_size);
    let mut last_state_save_seg = done_segs;

    loop {
        if pause_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
            set.abort_all();
            file.flush().await?;
            let st = SegmentResumeState {
                next_seg_index: done_segs,
                bytes_written: total_bytes,
                total_segs,
                media_sequence: 0,
            };
            let _ = tokio::fs::write(&state_path, st.encode()).await;
            return Err(MediaError::Paused);
        }

        while set.len() < chunk_size
            && next_spawn_idx < total_segs
            && next_spawn_idx.saturating_sub(done_segs) < max_reorder_window
        {
            let idx = next_spawn_idx;
            next_spawn_idx += 1;
            let c = client.clone();
            let u = segments[idx].clone();
            let h = hdrs_owned.clone();
            set.spawn(async move {
                let b = fetch_bytes_resilient(&c, &u, None, h.as_ref()).await;
                (idx, b)
            });
        }

        let Some(res) = set.join_next().await else {
            break;
        };
        let (idx, data) = res.map_err(|e| MediaError::Ffmpeg(e.to_string()))?;
        match data {
            Ok(b) => {
                completed_buf.insert(idx, b);
            }
            Err(e) => {
                set.abort_all();
                on_status(&format!("Reconnecting... (Part {done_segs}/{total_segs})"));
                let _ = file.flush().await;
                let st = SegmentResumeState {
                    next_seg_index: done_segs,
                    bytes_written: total_bytes,
                    total_segs,
                    media_sequence: 0,
                };
                let _ = tokio::fs::write(&state_path, st.encode()).await;
                return Err(e);
            }
        }

        while let Some(bytes) = completed_buf.remove(&done_segs) {
            total_bytes += bytes.len() as u64;
            file.write_all(&bytes).await?;
            done_segs += 1;
            on_progress(total_bytes, done_segs, total_segs);
        }

        if done_segs.saturating_sub(last_state_save_seg) >= chunk_size || done_segs == total_segs {
            file.flush().await?;
            let st = SegmentResumeState {
                next_seg_index: done_segs,
                bytes_written: total_bytes,
                total_segs,
                media_sequence: 0,
            };
            let _ = tokio::fs::write(&state_path, st.encode()).await;
            last_state_save_seg = done_segs;
        }
    }

    file.flush().await?;
    drop(file);

    if let Ok((aud_init, aud_segs)) = extract_dash_audio_segment_urls(&text, mpd_url) {
        if !aud_segs.is_empty() {
            let aud_part_path = part_path.with_extension("audio.part");
            if let Ok(aud_raw) = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&aud_part_path)
                .await
            {
                let mut aud_file = tokio::io::BufWriter::with_capacity(512 * 1024, aud_raw);
                let mut aud_ok = true;
                if let Some(init_u) = aud_init {
                    match fetch_bytes_resilient(client, &init_u, None, hdrs_owned.as_ref()).await {
                        Ok(b) => {
                            if aud_file.write_all(&b).await.is_err() {
                                aud_ok = false;
                            }
                        }
                        Err(_) => aud_ok = false,
                    }
                }
                if aud_ok {
                    for seg_u in aud_segs {
                        match fetch_bytes_resilient(client, &seg_u, None, hdrs_owned.as_ref()).await
                        {
                            Ok(b) => {
                                if aud_file.write_all(&b).await.is_err() {
                                    aud_ok = false;
                                    break;
                                }
                            }
                            Err(_) => {
                                aud_ok = false;
                                break;
                            }
                        }
                    }
                }
                if aud_ok && aud_file.flush().await.is_ok() {
                    drop(aud_file);
                    let ffmpeg_bin = if cfg!(windows) {
                        "ffmpeg.exe"
                    } else {
                        "ffmpeg"
                    };
                    if let Ok(out) = tokio::process::Command::new(ffmpeg_bin)
                        .args(["-y", "-loglevel", "error", "-i"])
                        .arg(&part_path)
                        .args(["-i"])
                        .arg(&aud_part_path)
                        .args(["-c", "copy", "-movflags", "+faststart"])
                        .arg(output_path)
                        .output()
                        .await
                    {
                        if out.status.success()
                            && tokio::fs::metadata(output_path)
                                .await
                                .map(|m| m.len() > 0)
                                .unwrap_or(false)
                        {
                            let _ = tokio::fs::remove_file(&part_path).await;
                            let _ = tokio::fs::remove_file(&aud_part_path).await;
                            let _ = tokio::fs::remove_file(&state_path).await;
                            return Ok(total_bytes);
                        }
                    }
                }
                let _ = tokio::fs::remove_file(&aud_part_path).await;
            }
        }
    }

    tokio::fs::rename(&part_path, output_path).await?;
    let _ = tokio::fs::remove_file(&state_path).await;
    Ok(total_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_attr_does_not_match_average_bandwidth() {
        let line =
            r#"#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=1200000,BANDWIDTH=2500000,RESOLUTION=1280x720"#;
        assert_eq!(parse_attr(line, "BANDWIDTH").as_deref(), Some("2500000"));
        assert_eq!(
            parse_attr(line, "AVERAGE-BANDWIDTH").as_deref(),
            Some("1200000")
        );
    }

    #[test]
    fn parse_dash_mpd_handles_inherited_baseurl_single_quotes_lang_and_segments_count() {
        let mpd = r#"<MPD mediaPresentationDuration='PT20S'>
  <BaseURL>https://cdn.example.com/media/</BaseURL>
  <Period>
    <AdaptationSet mimeType='video/mp4'>
      <BaseURL>video/</BaseURL>
      <Representation id='v1' width='1920' height='1080' bandwidth='4000000'>
        <SegmentTemplate timescale='1000' duration='4000' initialization='init.mp4' media='seg_$Number$.m4s'/>
      </Representation>
    </AdaptationSet>
    <AdaptationSet mimeType='audio/mp4' lang='hi'>
      <Representation id='a1' bandwidth='128000'>
        <BaseURL>audio_hi.mp4</BaseURL>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;
        let parsed = parse_dash_mpd(mpd, "https://example.com/manifest.mpd");
        assert_eq!(parsed.qualities[0].height, Some(1080));
        assert_eq!(
            parsed.qualities[0].url,
            "https://cdn.example.com/media/video/"
        );
        assert_eq!(parsed.audio_tracks.len(), 1);
        assert_eq!(parsed.audio_tracks[0].language, "hi");
        assert_eq!(
            parsed.audio_tracks[0].url.as_deref(),
            Some("https://cdn.example.com/media/audio_hi.mp4")
        );
        assert_eq!(parsed.segments_count, 5);
    }

    #[test]
    fn parses_ext_x_map_byterange() {
        let (uri, range) = parse_hls_map_tag(
            r#"URI="init.mp4",BYTERANGE="720@128""#,
            "https://cdn.example.com/v/prog.m3u8",
        )
        .expect("should parse map tag");
        assert_eq!(uri, "https://cdn.example.com/v/init.mp4");
        assert_eq!(range, Some((128, Some(847))));
    }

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

    #[tokio::test]
    async fn sliding_window_hls_preserves_order_and_resume_state() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let body: Vec<u8> = match path {
                        "/index.m3u8" => b"#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:2.0,\n/seg0.ts\n#EXTINF:2.0,\n/seg1.ts\n#EXTINF:2.0,\n/seg2.ts\n#EXT-X-ENDLIST\n".to_vec(),
                        "/seg0.ts" => {
                            // Delay seg0 slightly so seg1 and seg2 finish first out-of-order
                            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
                            b"SEG0-".to_vec()
                        }
                        "/seg1.ts" => b"SEG1-".to_vec(),
                        "/seg2.ts" => b"SEG2".to_vec(),
                        _ => b"".to_vec(),
                    };
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(hdr.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp_dir =
            std::env::temp_dir().join(format!("adm-hls-sw-{}-{}", std::process::id(), nanos));
        tokio::fs::create_dir_all(&tmp_dir).await.unwrap();
        let out = tmp_dir.join("video.ts");
        let client = NetworkClient::new().unwrap();
        let url = format!("http://127.0.0.1:{port}/index.m3u8");
        let bytes = download_hls_to_file_resumable_with_concurrency(
            &client,
            &url,
            &out,
            None,
            None,
            3,
            |_, _, _| {},
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(bytes, 14);
        assert_eq!(tokio::fs::read(&out).await.unwrap(), b"SEG0-SEG1-SEG2");
        srv.abort();
        let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
    }
}
