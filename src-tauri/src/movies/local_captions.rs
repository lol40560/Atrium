use super::{Catalog, Result};
use crate::storage;
use futures_util::StreamExt;
use regex::Regex;
use serde::Serialize;
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};
use tauri::Emitter;
use tempfile::{NamedTempFile, TempDir};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

struct ModelSpec {
    id: &'static str,
    label: &'static str,
    filename: &'static str,
    size_mb: u32,
    url: &'static str,
}

const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: "large-v3-turbo",
        label: "Large v3 Turbo (Best)",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        size_mb: 574,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
    },
    ModelSpec {
        id: "small",
        label: "Small (Faster)",
        filename: "ggml-small.bin",
        size_mb: 466,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
    },
];

static PROGRESS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"progress\s*=\s*(\d{1,3})\s*%").unwrap());

struct ActiveCaptionJob {
    movie_id: String,
    cancel: Arc<AtomicBool>,
    child_pid: Arc<Mutex<Option<u32>>>,
}

static ACTIVE_JOB: LazyLock<Mutex<Option<ActiveCaptionJob>>> = LazyLock::new(|| Mutex::new(None));

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionModelStatus {
    pub id: String,
    pub label: String,
    pub size_mb: u32,
    pub installed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCaptionStatus {
    pub has_whisper: bool,
    pub has_brew: bool,
    pub has_ffmpeg: bool,
    pub active_movie_id: Option<String>,
    pub models: Vec<CaptionModelStatus>,
}

fn find_whisper() -> Option<PathBuf> {
    [
        "/opt/homebrew/bin/whisper-cli",
        "/usr/local/bin/whisper-cli",
        "/opt/homebrew/bin/whisper-cpp",
        "/usr/local/bin/whisper-cpp",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn find_brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

fn find_ffmpeg() -> Option<PathBuf> {
    ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

fn models_dir() -> PathBuf {
    storage::root().join("models")
}

fn model_spec(id: &str) -> &'static ModelSpec {
    MODELS
        .iter()
        .find(|m| m.id == id)
        .unwrap_or(&MODELS[0])
}

pub fn parse_whisper_progress(line: &str) -> Option<u8> {
    let caps = PROGRESS_RE.captures(line)?;
    let pct = caps.get(1)?.as_str().parse::<u16>().ok()?;
    Some(pct.min(100) as u8)
}

pub fn normalize_lang_tag(lang: &str) -> (&'static str, &'static str) {
    match lang.trim().to_ascii_lowercase().as_str() {
        "en" | "eng" | "english" => ("en", "en"),
        "zh" | "zh-tw" | "zh-hant" | "zho" | "chi" => ("zh", "zh"),
        "ja" | "jpn" | "japanese" => ("ja", "ja"),
        "ko" | "kor" | "korean" => ("ko", "ko"),
        "es" | "spa" => ("es", "es"),
        "fr" | "fra" | "fre" => ("fr", "fr"),
        "de" | "deu" | "ger" => ("de", "de"),
        _ => ("auto", "auto"),
    }
}

pub fn save_auto_srt(movie_path: &Path, lang_tag: &str, body: &[u8]) -> Result<PathBuf> {
    let movie_dir = movie_path.parent().ok_or("Invalid movie folder.")?;
    let movie_stem = movie_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid movie filename.")?;

    let mut tmp = NamedTempFile::new_in(movie_dir)
        .map_err(|_| "Cannot write subtitle beside movie. Check folder permissions.".to_owned())?;
    tmp.write_all(body)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;

    for idx in 0..100 {
        let name = if idx == 0 {
            format!("{movie_stem}.{lang_tag}.auto.srt")
        } else {
            format!("{movie_stem}.{lang_tag}.auto.{idx}.srt")
        };
        let dest = movie_dir.join(name);
        match tmp.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = e.file;
            }
            Err(_) => return Err("Could not save generated subtitle.".into()),
        }
    }
    Err("Too many generated subtitle files for this movie.".into())
}

fn emit_progress(app: &tauri::AppHandle, movie_id: &str, stage: &str, percent: u8, message: &str) {
    let _ = app.emit(
        "local-caption-progress",
        json!({
            "movieId": movie_id,
            "stage": stage,
            "percent": percent,
            "message": message,
        }),
    );
}

#[tauri::command]
pub async fn local_caption_status() -> LocalCaptionStatus {
    let dir = models_dir();
    let active_movie_id = ACTIVE_JOB.lock().unwrap().as_ref().map(|j| j.movie_id.clone());
    LocalCaptionStatus {
        has_whisper: find_whisper().is_some(),
        has_brew: find_brew().is_some(),
        has_ffmpeg: find_ffmpeg().is_some(),
        active_movie_id,
        models: MODELS
            .iter()
            .map(|m| CaptionModelStatus {
                id: m.id.into(),
                label: m.label.into(),
                size_mb: m.size_mb,
                installed: dir.join(m.filename).is_file(),
            })
            .collect(),
    }
}

#[tauri::command]
pub async fn cancel_local_captions() -> Result<()> {
    let pid = {
        let guard = ACTIVE_JOB.lock().unwrap();
        let Some(job) = guard.as_ref() else {
            return Ok(());
        };
        job.cancel.store(true, Ordering::SeqCst);
        let p = *job.child_pid.lock().unwrap();
        p
    };
    if let Some(p) = pid {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &p.to_string()])
            .status();
    }
    Ok(())
}

async fn download_model(
    app: &tauri::AppHandle,
    movie_id: &str,
    spec: &ModelSpec,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create models dir: {e}"))?;
    }
    let tmp_path = dest.with_extension("bin.tmp");
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(600))
        .user_agent("Atrium")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(spec.url)
        .send()
        .await
        .map_err(|e| format!("Model download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Model server returned HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let total = resp.content_length().unwrap_or((spec.size_mb as u64) * 1_048_576);
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("Failed creating model temp file: {e}"))?;
    let mut stream = resp.bytes_stream();
    let mut received: u64 = 0;
    let mut last_pct: u8 = 0;

    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err("CANCELLED".into());
        }
        let bytes = chunk.map_err(|e| format!("Download interrupted: {e}"))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("Disk write error: {e}"))?;
        received += bytes.len() as u64;
        let pct = ((received as f64 / total.max(1) as f64) * 100.0).clamp(0.0, 99.0) as u8;
        if pct != last_pct {
            last_pct = pct;
            emit_progress(
                app,
                movie_id,
                "downloading_model",
                pct,
                &format!("Downloading {} ({pct}%)…", spec.label),
            );
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    tokio::fs::rename(&tmp_path, dest)
        .await
        .map_err(|e| format!("Failed finalizing model file: {e}"))?;
    Ok(())
}

struct JobGuard;
impl Drop for JobGuard {
    fn drop(&mut self) {
        *ACTIVE_JOB.lock().unwrap() = None;
    }
}

#[tauri::command]
pub async fn generate_local_captions(
    app: tauri::AppHandle,
    catalog: tauri::State<'_, Catalog>,
    id: String,
    language: Option<String>,
    model: Option<String>,
) -> Result<PathBuf> {
    let entry = catalog.get(&id)?;
    let movie_path = entry.movie_meta.file_path.clone();
    if !movie_path.is_file() {
        return Err("Reconnect the movie drive before generating captions.".into());
    }
    let ffmpeg = find_ffmpeg().ok_or("ffmpeg is required (install via Homebrew: brew install ffmpeg).")?;

    let cancel = Arc::new(AtomicBool::new(false));
    let child_pid = Arc::new(Mutex::new(None));
    {
        let mut guard = ACTIVE_JOB.lock().unwrap();
        if guard.is_some() {
            return Err("Another caption generation job is already running.".into());
        }
        *guard = Some(ActiveCaptionJob {
            movie_id: id.clone(),
            cancel: cancel.clone(),
            child_pid: child_pid.clone(),
        });
    }
    let _job_guard = JobGuard;

    let spec = model_spec(model.as_deref().unwrap_or("large-v3-turbo"));
    let (whisper_lang, file_lang_tag) = normalize_lang_tag(language.as_deref().unwrap_or("auto"));

    // Step 1: Ensure whisper-cli is installed
    let whisper = match find_whisper() {
        Some(p) => p,
        None => {
            let brew = find_brew().ok_or(
                "whisper-cli not found. Install Homebrew and run: brew install whisper-cpp",
            )?;
            emit_progress(
                &app,
                &id,
                "installing",
                5,
                "Installing whisper.cpp via Homebrew (one-time)…",
            );
            let child = Command::new(brew)
                .args(["install", "whisper-cpp"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| format!("Failed running Homebrew: {e}"))?;
            *child_pid.lock().unwrap() = child.id();
            let out = child
                .wait_with_output()
                .await
                .map_err(|e| format!("Homebrew failed: {e}"))?;
            *child_pid.lock().unwrap() = None;
            if cancel.load(Ordering::SeqCst) {
                return Err("CANCELLED".into());
            }
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("Could not install whisper-cpp: {}", err.trim()));
            }
            find_whisper().ok_or("whisper-cli still not found after Homebrew install.")?
        }
    };

    // Step 2: Ensure GGML model is downloaded locally
    let model_path = models_dir().join(spec.filename);
    if !model_path.is_file() {
        emit_progress(
            &app,
            &id,
            "downloading_model",
            0,
            &format!("Downloading {} ({} MB, one-time)…", spec.label, spec.size_mb),
        );
        download_model(&app, &id, spec, &model_path, &cancel).await?;
    }

    // Step 3: Extract 16 kHz mono WAV audio
    let tmp_dir = TempDir::new().map_err(|e| format!("Could not create temp dir: {e}"))?;
    let wav_path = tmp_dir.path().join("audio.wav");
    emit_progress(&app, &id, "extracting", 10, "Extracting audio track…");
    let ff_child = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&movie_path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed starting ffmpeg audio extract: {e}"))?;
    *child_pid.lock().unwrap() = ff_child.id();
    let ff_out = ff_child
        .wait_with_output()
        .await
        .map_err(|e| format!("Audio extraction failed: {e}"))?;
    *child_pid.lock().unwrap() = None;
    if cancel.load(Ordering::SeqCst) {
        return Err("CANCELLED".into());
    }
    if !ff_out.status.success() {
        let err = String::from_utf8_lossy(&ff_out.stderr);
        return Err(format!("Could not extract audio: {}", err.trim()));
    }

    // Step 4: Run whisper-cli locally on Metal GPU
    emit_progress(&app, &id, "transcribing", 0, "Transcribing locally on Apple Silicon…");
    let out_prefix = tmp_dir.path().join("caption_out");
    let mut w_child = Command::new(whisper)
        .args(["-m"])
        .arg(&model_path)
        .args(["-f"])
        .arg(&wav_path)
        .args(["-l", whisper_lang, "-osrt", "-of"])
        .arg(&out_prefix)
        .arg("-pp")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed starting whisper-cli: {e}"))?;
    *child_pid.lock().unwrap() = w_child.id();

    if let Some(stderr) = w_child.stderr.take() {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(pct) = parse_whisper_progress(&line) {
                emit_progress(
                    &app,
                    &id,
                    "transcribing",
                    pct,
                    &format!("Transcribing locally ({pct}%)…"),
                );
            }
        }
    }
    let status = w_child
        .wait()
        .await
        .map_err(|e| format!("whisper-cli failed: {e}"))?;
    *child_pid.lock().unwrap() = None;
    if cancel.load(Ordering::SeqCst) {
        return Err("CANCELLED".into());
    }
    if !status.success() {
        return Err("Local caption transcription failed.".into());
    }

    let srt_out = tmp_dir.path().join("caption_out.srt");
    let body = tokio::fs::read(&srt_out)
        .await
        .map_err(|_| "Transcription finished, but output .srt was missing.".to_owned())?;
    let dest = save_auto_srt(&movie_path, file_lang_tag, &body)?;

    // Register inside active catalog & live stream room
    catalog.add_subtitle(&id, dest.clone(), file_lang_tag.into());
    crate::share::add_subtitle_to_active_room(&id, dest.clone(), file_lang_tag.into());

    emit_progress(
        &app,
        &id,
        "done",
        100,
        &format!(
            "Saved {}",
            dest.file_name().and_then(|n| n.to_str()).unwrap_or("captions")
        ),
    );
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whisper_progress_lines() {
        assert_eq!(
            parse_whisper_progress("whisper_print_progress_callback: progress =  42%"),
            Some(42)
        );
        assert_eq!(parse_whisper_progress("progress = 100%"), Some(100));
        assert_eq!(parse_whisper_progress("no progress here"), None);
    }

    #[test]
    fn normalizes_languages_and_saves_non_clobbering_auto_srt() {
        assert_eq!(normalize_lang_tag("zh-TW"), ("zh", "zh"));
        assert_eq!(normalize_lang_tag("English"), ("en", "en"));
        assert_eq!(normalize_lang_tag("xyz"), ("auto", "auto"));

        let tmp = tempfile::tempdir().unwrap();
        let movie = tmp.path().join("Demo.2026.mkv");
        fs::write(&movie, b"v").unwrap();
        let p1 = save_auto_srt(&movie, "en", b"1\n00:00:01,000 --> 00:00:02,000\nhi\n").unwrap();
        let p2 = save_auto_srt(&movie, "en", b"1\n00:00:01,000 --> 00:00:02,000\nhello\n").unwrap();
        assert_eq!(p1.file_name().unwrap(), "Demo.2026.en.auto.srt");
        assert_eq!(p2.file_name().unwrap(), "Demo.2026.en.auto.1.srt");
    }
}
