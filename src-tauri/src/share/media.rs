use axum::{
    body::Body,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::SeekFrom,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    process::{Child, Command},
    sync::Mutex,
};

pub const SEG_SECS: u32 = 4;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StreamQuality {
    Original,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "480p")]
    P480,
}

impl StreamQuality {
    pub fn as_str(&self) -> &'static str {
        match self {
            StreamQuality::Original => "original",
            StreamQuality::P1080 => "1080p",
            StreamQuality::P720 => "720p",
            StreamQuality::P480 => "480p",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProbe {
    pub video_codec: String,
    pub pix_fmt: String,
    pub audio_codec: String,
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
    #[serde(skip)]
    pub embedded_subtitles: Vec<(usize, String, String, String)>, // (sub_idx, codec, lang, title)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackMode {
    Direct,
    Hls,
}

#[derive(Clone, Debug)]
pub struct TranscodeSpec {
    pub max_height: Option<u32>,
    pub bitrate: &'static str,
    pub maxrate: &'static str,
    pub bufsize: &'static str,
    pub encoder: &'static str,
    pub label: String,
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    let candidates = [
        format!("/opt/homebrew/bin/{name}"),
        format!("/usr/local/bin/{name}"),
        format!("/usr/bin/{name}"),
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub async fn probe_media(path: &Path) -> MediaProbe {
    let Some(ffprobe) = find_binary("ffprobe") else {
        return MediaProbe::default();
    };
    let cmd = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "stream=index,codec_type,codec_name,pix_fmt,width,height:stream_tags=language,title:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .kill_on_drop(true)
        .output();

    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(8), cmd).await else {
        return MediaProbe::default();
    };
    if !out.status.success() {
        return MediaProbe::default();
    }
    let info: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let streams = info["streams"].as_array().cloned().unwrap_or_default();

    let mut probe = MediaProbe::default();
    probe.duration_secs = info["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);

    let mut sub_idx = 0usize;
    for s in streams {
        match s["codec_type"].as_str() {
            Some("video") if probe.video_codec.is_empty() => {
                probe.video_codec = s["codec_name"]
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                probe.pix_fmt = s["pix_fmt"].as_str().unwrap_or("").to_ascii_lowercase();
                probe.width = s["width"].as_u64().unwrap_or(0) as u32;
                probe.height = s["height"].as_u64().unwrap_or(0) as u32;
            }
            Some("audio") if probe.audio_codec.is_empty() => {
                probe.audio_codec = s["codec_name"]
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_lowercase();
            }
            Some("subtitle") => {
                let codec = s["codec_name"].as_str().unwrap_or("").to_owned();
                let lang = s["tags"]["language"].as_str().unwrap_or("").to_owned();
                let title = s["tags"]["title"].as_str().unwrap_or("").to_owned();
                probe
                    .embedded_subtitles
                    .push((sub_idx, codec, lang, title));
                sub_idx += 1;
            }
            _ => {}
        }
    }
    probe
}

pub fn can_direct_play(path: &Path, probe: &MediaProbe, quality: StreamQuality) -> bool {
    if quality != StreamQuality::Original {
        return false;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let container_ok = matches!(ext.as_str(), "mp4" | "mov" | "m4v");
    let video_ok = probe.video_codec == "h264"
        && (probe.pix_fmt.is_empty() || probe.pix_fmt == "yuv420p" || probe.pix_fmt == "yuvj420p");
    let audio_ok = probe.audio_codec.is_empty()
        || matches!(probe.audio_codec.as_str(), "aac" | "mp3");
    container_ok && video_ok && audio_ok
}

pub fn transcode_spec(quality: StreamQuality) -> TranscodeSpec {
    let encoder = if cfg!(target_arch = "aarch64") {
        "h264_videotoolbox"
    } else {
        "libx264"
    };
    let enc_label = if encoder == "h264_videotoolbox" {
        "VideoToolbox"
    } else {
        "x264"
    };
    match quality {
        StreamQuality::Original => TranscodeSpec {
            max_height: None,
            bitrate: "10M",
            maxrate: "14M",
            bufsize: "20M",
            encoder,
            label: format!("HLS · {enc_label} (Original)"),
        },
        StreamQuality::P1080 => TranscodeSpec {
            max_height: Some(1080),
            bitrate: "4M",
            maxrate: "5.5M",
            bufsize: "8M",
            encoder,
            label: format!("HLS · {enc_label} (1080p)"),
        },
        StreamQuality::P720 => TranscodeSpec {
            max_height: Some(720),
            bitrate: "2.2M",
            maxrate: "3M",
            bufsize: "4.5M",
            encoder,
            label: format!("HLS · {enc_label} (720p)"),
        },
        StreamQuality::P480 => TranscodeSpec {
            max_height: Some(480),
            bitrate: "1.2M",
            maxrate: "1.6M",
            bufsize: "2.5M",
            encoder,
            label: format!("HLS · {enc_label} (480p)"),
        },
    }
}

pub fn display_label_for(mode: &PlaybackMode, quality: StreamQuality) -> String {
    if *mode == PlaybackMode::Direct {
        return "Direct Play".into();
    }
    match quality {
        StreamQuality::Original => "Original Stream".into(),
        StreamQuality::P1080 => "1080p Stream".into(),
        StreamQuality::P720 => "720p Smooth".into(),
        StreamQuality::P480 => "480p Smooth".into(),
    }
}

pub fn select_playback_mode(
    path: &Path,
    probe: &MediaProbe,
    quality: StreamQuality,
    has_ffmpeg: bool,
) -> (PlaybackMode, String) {
    if can_direct_play(path, probe, quality) {
        return (PlaybackMode::Direct, "Direct Play".into());
    }
    if has_ffmpeg {
        let spec = transcode_spec(quality);
        (PlaybackMode::Hls, spec.label)
    } else {
        // Best-effort fallback if ffmpeg is missing
        (PlaybackMode::Direct, "Direct Play (ffmpeg missing)".into())
    }
}

/// Generates a deterministic VOD HLS playlist with fixed SEG_SECS segments.
/// When a room PIN is active, appends `?pin=...` to every segment URI so
/// iOS Safari native HLS and hls.js stay authorized across every slice.
pub fn generate_vod_playlist(duration_secs: f64, pin: Option<&str>) -> String {
    let total = if duration_secs.is_finite() && duration_secs > 0.0 {
        duration_secs
    } else {
        SEG_SECS as f64
    };
    let full_segs = (total / SEG_SECS as f64).floor() as u32;
    let rem = total - (full_segs as f64 * SEG_SECS as f64);
    let pin_suffix = pin
        .filter(|p| !p.is_empty())
        .map(|p| format!("?pin={p}"))
        .unwrap_or_default();

    let mut out = String::new();
    out.push_str("#EXTM3U\n");
    out.push_str("#EXT-X-VERSION:3\n");
    out.push_str(&format!("#EXT-X-TARGETDURATION:{}\n", SEG_SECS + 1));
    out.push_str("#EXT-X-MEDIA-SEQUENCE:0\n");
    out.push_str("#EXT-X-PLAYLIST-TYPE:VOD\n");

    for i in 0..full_segs {
        out.push_str(&format!("#EXTINF:{SEG_SECS}.000,\n"));
        out.push_str(&format!("seg_{i:05}.ts{pin_suffix}\n"));
    }
    if rem > 0.1 || full_segs == 0 {
        let last_dur = if full_segs == 0 { total } else { rem };
        out.push_str(&format!("#EXTINF:{last_dur:.3},\n"));
        out.push_str(&format!("seg_{full_segs:05}.ts{pin_suffix}\n"));
    }
    out.push_str("#EXT-X-ENDLIST\n");
    out
}

pub fn parse_range_header(range: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let val = range.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = val.split_once('-')?;
    if start_s.is_empty() {
        let suffix = end_s.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start = start_s.parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total_len - 1)
    };
    if start > end {
        return None;
    }
    Some((start, end))
}

fn content_type_for_video(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        _ => "video/mp4",
    }
}

pub async fn serve_direct_file(path: &Path, headers: &HeaderMap) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(_) => return (StatusCode::NOT_FOUND, "Video file unavailable").into_response(),
    };
    let total = meta.len();
    let ctype = content_type_for_video(path);

    let (status, start, end) = match headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        Some(r) => match parse_range_header(r, total) {
            Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
            None => {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                    .body(Body::empty())
                    .unwrap();
            }
        },
        None => (StatusCode::OK, 0, total.saturating_sub(1)),
    };

    let len = if total == 0 { 0 } else { end - start + 1 };
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to open file").into_response(),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Seek failed").into_response();
    }

    let body_stream = stream::try_unfold((file, len), |(mut f, remaining)| async move {
        if remaining == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        let to_read = remaining.min(64 * 1024) as usize;
        let mut buf = vec![0u8; to_read];
        let n = f.read(&mut buf).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.truncate(n);
        Ok(Some((buf, (f, remaining - n as u64))))
    });

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, ctype)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len.to_string())
        .header(header::CACHE_CONTROL, "no-store");
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }
    builder.body(Body::from_stream(body_stream)).unwrap()
}

struct ActiveHlsJob {
    quality: StreamQuality,
    generation: u64,
    start_seg: u32,
    child: Child,
}

pub struct HlsManager {
    movie_path: PathBuf,
    ffmpeg_bin: PathBuf,
    root_dir: PathBuf,
    inner: Mutex<Option<ActiveHlsJob>>,
}

impl HlsManager {
    pub fn new(movie_path: PathBuf, ffmpeg_bin: PathBuf, root_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            movie_path,
            ffmpeg_bin,
            root_dir,
            inner: Mutex::new(None),
        })
    }

    pub fn quality_dir(&self, quality: StreamQuality, generation: u64) -> PathBuf {
        self.root_dir
            .join(format!("hls-{}-g{generation}", quality.as_str()))
    }

    pub async fn stop_all(&self) {
        let job = self.inner.lock().await.take();
        if let Some(mut j) = job {
            let _ = j.child.kill().await;
            let _ = j.child.wait().await;
        }
    }

    pub fn prewarm_segment(
        self: &Arc<Self>,
        quality: StreamQuality,
        generation: u64,
        seg_index: u32,
    ) {
        let mgr = self.clone();
        tokio::spawn(async move {
            let _ = mgr.get_segment(quality, generation, seg_index).await;
        });
    }

    pub fn cached_ahead_segments(
        &self,
        quality: StreamQuality,
        generation: u64,
        start_seg: u32,
        max_check: u32,
    ) -> u32 {
        let dir = self.quality_dir(quality, generation);
        let mut count = 0u32;
        for offset in 0..max_check {
            let seg = start_seg.saturating_add(offset);
            if dir.join(format!("seg_{seg:05}.ts")).is_file() {
                count += 1;
            } else {
                break;
            }
        }
        count
    }

    pub async fn get_segment(
        &self,
        quality: StreamQuality,
        generation: u64,
        seg_index: u32,
    ) -> Result<PathBuf, String> {
        let dir = self.quality_dir(quality, generation);
        let target = dir.join(format!("seg_{seg_index:05}.ts"));
        if target.is_file() {
            return Ok(target);
        }

        {
            let mut guard = self.inner.lock().await;
            let need_restart = match guard.as_mut() {
                None => true,
                Some(job) => {
                    if job.quality != quality || job.generation != generation {
                        true
                    } else {
                        let exited = job.child.try_wait().ok().flatten().is_some();
                        if exited {
                            !target.is_file()
                        } else {
                            // Keep current encoder alive if target is just ahead of current progress
                            let max_written = highest_segment_in_dir(&dir).unwrap_or(job.start_seg);
                            !(seg_index >= job.start_seg && seg_index <= max_written.saturating_add(8))
                        }
                    }
                }
            };

            if need_restart {
                if let Some(mut old) = guard.take() {
                    let _ = old.child.kill().await;
                    let _ = old.child.wait().await;
                }
                fs::create_dir_all(&dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
                let child = spawn_hls_ffmpeg(
                    &self.ffmpeg_bin,
                    &self.movie_path,
                    &dir,
                    quality,
                    seg_index,
                )?;
                *guard = Some(ActiveHlsJob {
                    quality,
                    generation,
                    start_seg: seg_index,
                    child,
                });
            }
        }

        // Poll up to 18s for atomic segment file to appear.
        for _ in 0..180 {
            if target.is_file() {
                return Ok(target);
            }
            {
                let mut guard = self.inner.lock().await;
                if let Some(job) = guard.as_mut() {
                    if job.child.try_wait().ok().flatten().is_some() && !target.is_file() {
                        return Err("ffmpeg exited before creating segment.".into());
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Err(format!("Timed out waiting for segment {seg_index}"))
    }
}

fn highest_segment_in_dir(dir: &Path) -> Option<u32> {
    let rd = fs::read_dir(dir).ok()?;
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let num = name.strip_prefix("seg_")?.strip_suffix(".ts")?;
            num.parse::<u32>().ok()
        })
        .max()
}

pub fn build_hls_ffmpeg_args(
    movie_path: &Path,
    out_dir: &Path,
    quality: StreamQuality,
    start_seg: u32,
) -> Vec<String> {
    let spec = transcode_spec(quality);
    let start_secs = start_seg * SEG_SECS;
    let vf = match spec.max_height {
        Some(h) => format!("scale=-2:'min(ih,{h})',format=yuv420p"),
        None => "format=yuv420p".into(),
    };
    let mut args = vec!["-v".into(), "error".into(), "-y".into()];
    if start_secs > 0 {
        args.push("-ss".into());
        args.push(start_secs.to_string());
    }
    args.extend([
        "-i".into(),
        movie_path.to_string_lossy().into_owned(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        vf,
        "-c:v".into(),
        spec.encoder.into(),
        "-b:v".into(),
        spec.bitrate.into(),
        "-maxrate".into(),
        spec.maxrate.into(),
        "-bufsize".into(),
        spec.bufsize.into(),
    ]);
    if spec.encoder == "h264_videotoolbox" {
        args.extend(["-profile:v".into(), "high".into(), "-allow_sw".into(), "1".into()]);
    } else {
        args.extend(["-preset".into(), "veryfast".into(), "-pix_fmt".into(), "yuv420p".into()]);
    }
    args.extend([
        "-force_key_frames".into(),
        format!("expr:gte(t,n_forced*{SEG_SECS})"),
        "-c:a".into(),
        "aac".into(),
        "-ac".into(),
        "2".into(),
        "-b:a".into(),
        "192k".into(),
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        SEG_SECS.to_string(),
        "-hls_list_size".into(),
        "0".into(),
        "-hls_flags".into(),
        "temp_file+independent_segments".into(),
        "-hls_segment_type".into(),
        "mpegts".into(),
        "-start_number".into(),
        start_seg.to_string(),
        "-output_ts_offset".into(),
        start_secs.to_string(),
        "-hls_segment_filename".into(),
        out_dir.join("seg_%05d.ts").to_string_lossy().into_owned(),
        out_dir.join("internal.m3u8").to_string_lossy().into_owned(),
    ]);
    args
}

fn sanitize_download_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "atrium-video.mp4".into()
    } else if trimmed.to_ascii_lowercase().ends_with(".mp4") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.mp4")
    }
}

pub async fn stream_download_mp4(
    movie_path: &Path,
    probe: &MediaProbe,
    ffmpeg_bin: Option<&Path>,
    download_name: &str,
) -> Response {
    let safe_name = sanitize_download_name(download_name);
    let disposition = format!("attachment; filename=\"{safe_name}\"");

    if can_direct_play(movie_path, probe, StreamQuality::Original) {
        let meta = match tokio::fs::metadata(movie_path).await {
            Ok(m) => m,
            Err(_) => return (StatusCode::NOT_FOUND, "Video file unavailable").into_response(),
        };
        let file = match tokio::fs::File::open(movie_path).await {
            Ok(f) => f,
            Err(_) => {
                return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to open file").into_response()
            }
        };
        let body_stream = stream::try_unfold((file, meta.len()), |(mut f, rem)| async move {
            if rem == 0 {
                return Ok::<_, std::io::Error>(None);
            }
            let mut buf = vec![0u8; rem.min(64 * 1024) as usize];
            let n = f.read(&mut buf).await?;
            if n == 0 {
                return Ok(None);
            }
            buf.truncate(n);
            Ok(Some((buf, (f, rem - n as u64))))
        });
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "video/mp4")
            .header(header::CONTENT_LENGTH, meta.len().to_string())
            .header(header::CONTENT_DISPOSITION, disposition)
            .body(Body::from_stream(body_stream))
            .unwrap();
    }

    let Some(ffmpeg) = ffmpeg_bin else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "ffmpeg is required to export a phone-compatible MP4.",
        )
            .into_response();
    };
    let spec = transcode_spec(StreamQuality::P720);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-i"])
        .arg(movie_path)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-sn",
            "-dn",
            "-vf",
            "scale=-2:'min(ih,720)',format=yuv420p",
            "-c:v",
            spec.encoder,
            "-b:v",
            spec.bitrate,
            "-maxrate",
            spec.maxrate,
            "-bufsize",
            spec.bufsize,
        ]);
    if spec.encoder == "h264_videotoolbox" {
        cmd.args(["-profile:v", "high", "-allow_sw", "1"]);
    } else {
        cmd.args(["-preset", "veryfast", "-pix_fmt", "yuv420p"]);
    }
    cmd.args([
        "-c:a",
        "aac",
        "-ac",
        "2",
        "-b:a",
        "128k",
        "-movflags",
        "frag_keyframe+empty_moov",
        "-f",
        "mp4",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed starting MP4 export: {e}"),
            )
                .into_response()
        }
    };
    let Some(stdout) = child.stdout.take() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed capturing export").into_response();
    };
    let body_stream = stream::try_unfold((stdout, child), |(mut out, _child)| async move {
        let mut buf = vec![0u8; 64 * 1024];
        let n = out.read(&mut buf).await?;
        if n == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        buf.truncate(n);
        Ok(Some((buf, (out, _child))))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::CONTENT_DISPOSITION, disposition)
        .body(Body::from_stream(body_stream))
        .unwrap()
}

fn spawn_hls_ffmpeg(
    ffmpeg_bin: &Path,
    movie_path: &Path,
    out_dir: &Path,
    quality: StreamQuality,
    start_seg: u32,
) -> Result<Child, String> {
    let args = build_hls_ffmpeg_args(movie_path, out_dir, quality, start_seg);
    Command::new(ffmpeg_bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed spawning ffmpeg: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_deterministic_vod_playlist() {
        let m3u8 = generate_vod_playlist(10.5, None);
        assert!(m3u8.contains("#EXTM3U"));
        assert!(m3u8.contains("#EXT-X-PLAYLIST-TYPE:VOD"));
        assert!(m3u8.contains("#EXTINF:4.000,\nseg_00000.ts\n"));
        assert!(m3u8.contains("#EXTINF:4.000,\nseg_00001.ts\n"));
        assert!(m3u8.contains("#EXTINF:2.500,\nseg_00002.ts\n"));
        assert!(m3u8.contains("#EXT-X-ENDLIST"));

        let pinned = generate_vod_playlist(6.0, Some("4321"));
        assert!(pinned.contains("seg_00000.ts?pin=4321\n"));
        assert!(pinned.contains("seg_00001.ts?pin=4321\n"));
    }

    #[test]
    fn selects_direct_play_vs_hls_accurately() {
        let mp4_probe = MediaProbe {
            video_codec: "h264".into(),
            pix_fmt: "yuv420p".into(),
            audio_codec: "aac".into(),
            width: 1920,
            height: 1080,
            duration_secs: 600.0,
            embedded_subtitles: vec![],
        };
        assert!(can_direct_play(Path::new("/m/a.mp4"), &mp4_probe, StreamQuality::Original));
        assert!(!can_direct_play(Path::new("/m/a.mp4"), &mp4_probe, StreamQuality::P720));
        assert!(!can_direct_play(Path::new("/m/a.mp4"), &mp4_probe, StreamQuality::P480));
        assert!(!can_direct_play(Path::new("/m/a.mkv"), &mp4_probe, StreamQuality::Original));

        assert_eq!(transcode_spec(StreamQuality::P480).bitrate, "1.2M");
        assert_eq!(transcode_spec(StreamQuality::P720).bitrate, "2.2M");
        assert_eq!(transcode_spec(StreamQuality::P1080).bitrate, "4M");

        let dts_probe = MediaProbe {
            audio_codec: "dts".into(),
            ..mp4_probe.clone()
        };
        assert!(!can_direct_play(Path::new("/m/a.mp4"), &dts_probe, StreamQuality::Original));
    }

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_range_header("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range_header("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range_header("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range_header("bytes=1000-1200", 1000), None);
        assert_eq!(parse_range_header("bytes=0-9999", 500), Some((0, 499)));
    }
}
