use encoding_rs::{BIG5, GB18030, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SubtitleSource {
    Sidecar { path: PathBuf },
    Embedded { stream_index: usize, codec: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShareSubtitleTrack {
    pub id: String,
    pub label: String,
    pub lang: String,
    #[serde(skip)]
    pub source: Option<SubtitleSource>,
    pub source_kind: String, // "sidecar" | "embedded"
    pub is_default: bool,
}

const BITMAP_CODECS: &[&str] = &[
    "hdmv_pgs_subtitle",
    "dvd_subtitle",
    "dvb_subtitle",
    "xsub",
    "pgssub",
];

pub fn is_bitmap_subtitle(codec: &str) -> bool {
    let lower = codec.trim().to_ascii_lowercase();
    BITMAP_CODECS.iter().any(|b| lower == *b)
}

/// Decodes subtitle bytes into UTF-8 String while preserving Traditional/Simplified Chinese
/// legacy encodings (Big5 / GB18030 / UTF-16 BOM) without mojibake.
pub fn decode_text_bytes(bytes: &[u8]) -> String {
    if let Some(stripped) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(stripped).into_owned();
    }
    if let Some(stripped) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (cow, _) = UTF_16LE.decode_without_bom_handling(stripped);
        return cow.into_owned();
    }
    if let Some(stripped) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (cow, _) = UTF_16BE.decode_without_bom_handling(stripped);
        return cow.into_owned();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }
    let (big5, _, big5_err) = BIG5.decode(bytes);
    if !big5_err {
        return big5.into_owned();
    }
    let (gb, _, gb_err) = GB18030.decode(bytes);
    if !gb_err {
        return gb.into_owned();
    }
    big5.into_owned()
}

fn is_srt_timestamp_line(line: &str) -> bool {
    if !line.contains("-->") {
        return false;
    }
    let parts: Vec<&str> = line.split("-->").collect();
    if parts.len() != 2 {
        return false;
    }
    parts[0].trim().contains(':') && parts[1].trim().contains(':')
}

fn normalize_srt_time(ts: &str) -> String {
    let trimmed = ts.trim();
    // Only replace the decimal comma with a dot in HH:MM:SS,mmm
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let time_part = parts.next().unwrap_or("");
    let rest = parts.next();
    let fixed = time_part.replace(',', ".");
    match rest {
        Some(r) if !r.trim().is_empty() => format!("{fixed} {}", r.trim()),
        _ => fixed,
    }
}

/// Converts SRT text into clean WebVTT text.
pub fn srt_to_vtt(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_input = normalized.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(trimmed_input.len() + 16);
    out.push_str("WEBVTT\n\n");

    for block in trimmed_input.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(|l| l.trim_end())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let Some(ts_idx) = lines.iter().position(|l| is_srt_timestamp_line(l)) else {
            continue;
        };
        let ts_line = lines[ts_idx];
        let mut arrow = ts_line.splitn(2, "-->");
        let start = normalize_srt_time(arrow.next().unwrap_or(""));
        let end = normalize_srt_time(arrow.next().unwrap_or(""));
        out.push_str(&format!("{start} --> {end}\n"));
        for text_line in &lines[ts_idx + 1..] {
            out.push_str(text_line);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

pub fn ensure_vtt_header(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let clean = normalized.trim_start_matches('\u{feff}').trim_start();
    if clean.starts_with("WEBVTT") {
        clean.to_owned()
    } else {
        format!("WEBVTT\n\n{clean}")
    }
}

pub fn build_track_list(
    sidecar_paths: &[PathBuf],
    sidecar_langs: &[String],
    embedded_subs: &[(usize, String, String, String)], // (sub_idx, codec, lang, title)
    preferred_sidecar: Option<&Path>,
    preferred_sid: Option<u32>,
) -> (Vec<ShareSubtitleTrack>, usize) {
    let mut tracks = Vec::new();
    let mut skipped_bitmap = 0usize;

    for (i, path) in sidecar_paths.iter().enumerate() {
        let lang = sidecar_langs
            .get(i)
            .cloned()
            .filter(|l| !l.is_empty() && l != "und")
            .unwrap_or_else(|| "und".into());
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Subtitle");
        let label = if lang == "und" {
            file_name.to_owned()
        } else {
            format!("{lang} · {file_name}")
        };
        let is_default = preferred_sidecar.is_some_and(|p| p == path.as_path());
        tracks.push(ShareSubtitleTrack {
            id: format!("sidecar-{i}"),
            label,
            lang,
            source: Some(SubtitleSource::Sidecar { path: path.clone() }),
            source_kind: "sidecar".into(),
            is_default,
        });
    }

    for (sub_idx, codec, lang, title) in embedded_subs {
        if is_bitmap_subtitle(codec) {
            skipped_bitmap += 1;
            continue;
        }
        let clean_lang = if lang.is_empty() { "und" } else { lang.as_str() };
        let label = if !title.trim().is_empty() {
            format!("{} ({clean_lang})", title.trim())
        } else if clean_lang != "und" {
            format!("Embedded · {}", clean_lang.to_uppercase())
        } else {
            format!("Embedded {}", sub_idx + 1)
        };
        let is_default = preferred_sid.is_some_and(|sid| sid as usize == sub_idx + 1);
        tracks.push(ShareSubtitleTrack {
            id: format!("emb-{sub_idx}"),
            label,
            lang: clean_lang.to_owned(),
            source: Some(SubtitleSource::Embedded {
                stream_index: *sub_idx,
                codec: codec.clone(),
            }),
            source_kind: "embedded".into(),
            is_default,
        });
    }

    // If host didn't explicitly pick a track, prefer zh-TW > zh-CN > en > first
    if !tracks.is_empty() && !tracks.iter().any(|t| t.is_default) {
        let pick_idx = ["zh-tw", "zh-hant", "zht", "zh-cn", "zh-hans", "zho", "chi", "en", "eng"]
            .iter()
            .find_map(|wanted| {
                tracks.iter().position(|t| {
                    let l = t.lang.to_ascii_lowercase();
                    l == *wanted || l.starts_with(wanted)
                })
            })
            .unwrap_or(0);
        tracks[pick_idx].is_default = true;
    }

    (tracks, skipped_bitmap)
}

pub async fn ensure_vtt(
    track: &ShareSubtitleTrack,
    movie_path: &Path,
    ffmpeg_bin: Option<&Path>,
    cache_dir: &Path,
) -> Result<String, String> {
    if !track
        .id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid subtitle track ID.".into());
    }
    let cached = cache_dir.join(format!("{}.vtt", track.id));
    if let Ok(existing) = tokio::fs::read_to_string(&cached).await {
        return Ok(existing);
    }

    let source = track
        .source
        .as_ref()
        .ok_or_else(|| "Subtitle source unavailable.".to_owned())?;

    let vtt_text = match source {
        SubtitleSource::Sidecar { path } => {
            if !path.is_file() {
                return Err("Subtitle file is missing or offline.".into());
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "ass" || ext == "ssa" {
                let ffmpeg = ffmpeg_bin.ok_or("ffmpeg is required to convert .ass subtitles.")?;
                extract_vtt_with_ffmpeg(ffmpeg, path, None, &cached).await?
            } else {
                let raw = tokio::fs::read(path)
                    .await
                    .map_err(|e| format!("Failed to read subtitle: {e}"))?;
                let decoded = decode_text_bytes(&raw);
                let converted = if ext == "vtt" {
                    ensure_vtt_header(&decoded)
                } else {
                    srt_to_vtt(&decoded)
                };
                let _ = fs::create_dir_all(cache_dir);
                let _ = tokio::fs::write(&cached, converted.as_bytes()).await;
                converted
            }
        }
        SubtitleSource::Embedded { stream_index, .. } => {
            let ffmpeg =
                ffmpeg_bin.ok_or("ffmpeg is required to extract embedded subtitles.")?;
            extract_vtt_with_ffmpeg(ffmpeg, movie_path, Some(*stream_index), &cached).await?
        }
    };

    Ok(vtt_text)
}

async fn extract_vtt_with_ffmpeg(
    ffmpeg: &Path,
    input: &Path,
    sub_index: Option<usize>,
    out_path: &Path,
) -> Result<String, String> {
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp_out = out_path.with_extension("vtt.tmp");
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-i"]).arg(input);
    if let Some(idx) = sub_index {
        cmd.args(["-map", &format!("0:s:{idx}")]);
    }
    cmd.args(["-f", "webvtt"])
        .arg(&tmp_out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true);

    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| "Subtitle extraction timed out.".to_owned())?
        .map_err(|e| format!("ffmpeg subtitle extraction failed: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let _ = tokio::fs::remove_file(&tmp_out).await;
        return Err(format!("Could not convert subtitle: {}", err.trim()));
    }
    let _ = tokio::fs::rename(&tmp_out, out_path).await;
    tokio::fs::read_to_string(out_path)
        .await
        .map_err(|e| format!("Failed reading extracted subtitle: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_utf8_and_crlf_srt_to_vtt() {
        let srt = "\u{feff}1\r\n00:00:01,250 --> 00:00:04,500\r\n你好，世界！\r\n第二行\r\n\r\n2\r\n00:01:02,000 --> 00:01:05,750\r\nHello\r\n";
        let vtt = srt_to_vtt(srt);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:01.250 --> 00:00:04.500\n你好，世界！\n第二行\n"));
        assert!(vtt.contains("00:01:02.000 --> 00:01:05.750\nHello\n"));
        assert!(!vtt.contains('\r'));
    }

    #[test]
    fn decodes_big5_traditional_chinese_and_utf16() {
        // "繁體字幕測試" encoded in Big5
        let (big5_bytes, _, _) = BIG5.encode("繁體字幕測試");
        assert_eq!(decode_text_bytes(&big5_bytes), "繁體字幕測試");

        // UTF-16 LE BOM
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "測試".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_text_bytes(&utf16), "測試");

        // UTF-8 BOM
        let utf8_bom = b"\xEF\xBB\xBF\xE6\xB8\xAC\xE8\xA9\xA6";
        assert_eq!(decode_text_bytes(utf8_bom), "測試");
    }

    #[test]
    fn skips_bitmap_subtitles_and_prefers_zh_tw() {
        let sidecars = vec![PathBuf::from("/movies/a.en.srt")];
        let langs = vec!["en".to_owned()];
        let embedded = vec![
            (0, "hdmv_pgs_subtitle".to_owned(), "eng".to_owned(), "PGS".to_owned()),
            (1, "subrip".to_owned(), "zh-TW".to_owned(), "繁體中文".to_owned()),
        ];
        let (tracks, skipped) = build_track_list(&sidecars, &langs, &embedded, None, None);
        assert_eq!(skipped, 1);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[1].id, "emb-1");
        assert!(tracks[1].is_default);
        assert!(!tracks[0].is_default);
    }
}
