pub mod ipc;
pub mod local_captions;
pub mod online;
pub(crate) mod scanner;
pub mod subtitles;
use crate::credentials::{key, save_key};
use crate::crossover::locator::{expand, home};
use scanner::Entry;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

const TMDB: &str = "TMDB";
const SUBS: &str = "OpenSubtitles";
#[tauri::command]
pub async fn movie_settings(
    custom: String,
    tmdb: Option<String>,
    subtitles: Option<String>,
) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(value) = tmdb {
            save_key(TMDB, &value)?;
        }
        if let Some(value) = subtitles {
            save_key(SUBS, &value)?;
        }
        let tmdb = !key(TMDB)?.is_empty();
        let subtitles = !key(SUBS)?.is_empty();
        Ok(json!({"tmdb":tmdb,"subtitles":subtitles,"iina":cli(&custom)}))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn pick_movie_folders() -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Choose movie folders")
        .pick_folders()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|f| f.path().to_owned())
        .collect()
}
#[derive(Default)]
pub struct Catalog(Mutex<HashMap<String, Entry>>, tokio::sync::Mutex<()>);
impl Catalog {
    pub(crate) fn get(&self, id: &str) -> Result<Entry> {
        self.0
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| "Movie unavailable. Rescan your folders.".into())
    }

    pub(crate) fn list(&self) -> Vec<Entry> {
        let mut items: Vec<Entry> = self.0.lock().unwrap().values().cloned().collect();
        items.sort_by(|a, b| {
            a.title
                .cmp(&b.title)
                .then_with(|| a.movie_meta.season.cmp(&b.movie_meta.season))
                .then_with(|| a.movie_meta.episode.cmp(&b.movie_meta.episode))
        });
        items
    }

    pub(crate) fn add_subtitle(&self, id: &str, path: PathBuf, lang: String) {
        if let Some(item) = self.0.lock().unwrap().get_mut(id) {
            let meta = &mut item.movie_meta;
            if !meta.subtitle_paths.contains(&path) {
                meta.subtitle_paths.push(path);
                meta.languages.push(lang);
            }
        }
    }
}
#[tauri::command]
pub async fn scan_movies(
    catalog: tauri::State<'_, Catalog>,
    folders: Vec<PathBuf>,
    config: Option<String>,
) -> Result<Value> {
    // An earlier scan must not replace the catalog after a user changes folders.
    let _scan = catalog.1.lock().await;
    let (scan, view) = tauri::async_runtime::spawn_blocking(move || {
        use crate::{
            media::iina_progress,
            storage::{self, volumes},
        };
        let scan = scanner::scan(folders.clone());
        let mut rows = Vec::new();
        let config = config.unwrap_or_default();
        for entry in &scan.movies {
            let mut row = json!(entry);
            let path = &entry.movie_meta.file_path;
            if let Some(position) = iina_progress::position(path, &config) {
                row["movieMeta"]["positionSecs"] = json!(position);
                row["movieMeta"]["runtimeMinutes"] = json!(iina_progress::duration(path));
            }
            rows.push(row);
        }
        volumes::restore(
            &mut rows,
            &storage::root().join("external-movies.json"),
            Some(&folders),
            &volumes::mounted_volumes(),
        );
        for row in &mut rows {
            if row["offlineDrive"].is_string() {
                row["cached"] = online::offline_metadata(row);
            }
        }
        let view = json!({"movies":rows,"warnings":scan.warnings});
        (scan, view)
    })
    .await
    .map_err(|e| e.to_string())?;
    *catalog.0.lock().unwrap() = scan.movies.into_iter().map(|m| (m.id.clone(), m)).collect();
    Ok(view)
}
#[tauri::command]
pub async fn movie_metadata(catalog: tauri::State<'_, Catalog>, id: String) -> Result<Value> {
    online::metadata(&catalog.get(&id)?).await
}
#[tauri::command]
pub async fn find_subtitles(catalog: tauri::State<'_, Catalog>, id: String) -> Result<PathBuf> {
    let entry = catalog.get(&id)?;
    if !entry.movie_meta.file_path.is_file() {
        return Err("Reconnect the movie drive before downloading.".into());
    }
    let result = match subtitles::find_zero_key(&entry).await {
        Ok(ok) => ok,
        Err(zero_err) => {
            if key(SUBS).is_ok_and(|k| !k.is_empty()) {
                online::subtitles(&entry).await?
            } else {
                return Err(zero_err);
            }
        }
    };
    let (path, language) = result;
    if let Some(item) = catalog.0.lock().unwrap().get_mut(&id) {
        let meta = &mut item.movie_meta;
        if !meta.subtitle_paths.contains(&path) {
            meta.subtitle_paths.push(path.clone());
            meta.languages.push(language)
        }
    }
    Ok(path)
}
#[tauri::command]
pub async fn import_subtitle(
    catalog: tauri::State<'_, Catalog>,
    id: String,
    source_path: Option<PathBuf>,
) -> Result<PathBuf> {
    let entry = catalog.get(&id)?;
    let chosen = match source_path {
        Some(p) => p,
        None => {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Import Subtitle File")
                .add_filter("Subtitle", &["srt", "ass", "vtt"])
                .pick_file()
                .await
            else {
                return Err("CANCELLED".into());
            };
            file.path().to_owned()
        }
    };
    let movie_path = entry.movie_meta.file_path.clone();
    let (dest, lang) = tauri::async_runtime::spawn_blocking(move || {
        subtitles::copy_sidecar_subtitle(&movie_path, &chosen)
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(item) = catalog.0.lock().unwrap().get_mut(&id) {
        let meta = &mut item.movie_meta;
        if !meta.subtitle_paths.contains(&dest) {
            meta.subtitle_paths.push(dest.clone());
            meta.languages.push(lang);
        }
    }
    Ok(dest)
}
pub(crate) fn cli(custom: &str) -> Option<PathBuf> {
    let paths = if custom.trim().is_empty() {
        vec![
            PathBuf::from("/Applications/IINA.app/Contents/MacOS/iina-cli"),
            home().join("Applications/IINA.app/Contents/MacOS/iina-cli"),
        ]
    } else {
        vec![expand(custom.trim())]
    };
    paths.into_iter().find(|p| {
        p.is_absolute()
            && p.file_name().is_some_and(|v| v == "iina-cli")
            && p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}
fn arguments(movie: &Path, subtitle: Option<&Path>) -> Vec<String> {
    // --mpv-fullscreen also covers IINA releases that ignore --fullscreen.
    let mut args = vec![
        "--fullscreen".into(),
        "--mpv-fullscreen=yes".into(),
        "--mpv-save-position-on-quit=yes".into(),
        "--mpv-resume-playback=yes".into(),
        "--keep-running".into(),
        "--no-stdin".into(),
    ];
    if let Some(path) = subtitle {
        args.push("--mpv-sub-auto=no".into());
        args.push(format!("--mpv-sub-file={}", path.display()))
    }
    args.push(movie.display().to_string());
    args
}
#[tauri::command]
pub async fn play_movie(
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
    catalog: tauri::State<'_, Catalog>,
    id: String,
    custom: String,
    subtitle: Option<PathBuf>,
    embedded_sid: Option<u32>,
    config: Option<String>,
) -> Result<()> {
    let record = catalog.get(&id)?;
    let item = record.movie_meta.clone();
    if item.downloading {
        return Err("This movie is still downloading.".into());
    }
    let player = cli(&custom).ok_or("Set the iina-cli path in Settings or install IINA.")?;
    if !item.file_path.is_file() {
        return Err("Movie offline. Reconnect the drive and rescan.".into());
    }
    if let Some(path) = &subtitle {
        if !item.subtitle_paths.contains(path) || !path.is_file() || path.is_symlink() {
            return Err("Subtitle unavailable. Rescan the movie folder.".into());
        }
    }
    let mut args = arguments(&item.file_path, subtitle.as_deref());
    let sock_stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let socket_path = PathBuf::from(format!("/tmp/atrium-mpv-{sock_stamp}.sock"));
    args.insert(0, format!("--mpv-input-ipc-server={}", socket_path.display()));
    if let Some(sid) = embedded_sid.filter(|&n| n > 0) {
        args.insert(0, format!("--mpv-sid={sid}"));
    }
    let config_str = config.clone().unwrap_or_default();
    if let Some(config) = config.filter(|s| !s.trim().is_empty()) {
        let dir = crate::media::iina_progress::folder(&config);
        if !dir.is_absolute() {
            return Err("Choose an absolute IINA configuration folder.".into());
        }
        args.insert(0, format!("--mpv-watch-later-directory={}", dir.display()))
    }
    let mut child = tokio::process::Command::new(player)
        .args(args)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let ipc_info = ipc::ActiveMediaInfo {
        id: id.clone(),
        title: record.title.clone(),
        year: item.year.clone(),
        overview: None,
        runtime_minutes: None,
        socket_path: socket_path.clone(),
        subtitle_paths: item.subtitle_paths.clone(),
        languages: item.languages.clone(),
    };
    ipc::spawn_mpv_watcher(app_handle.clone(), ipc_info);
    let full = window.is_fullscreen().unwrap_or(false);
    let movie_id = id;
    let file_path = item.file_path;
    // Keep the console Space alive. The CLI follows IINA until the player exits.
    tauri::async_runtime::spawn(async move {
        let _ = child.wait().await;
        ipc::cleanup_session(&app_handle, &socket_path);
        if full && !window.is_fullscreen().unwrap_or(false) {
            let _ = window.set_fullscreen(true);
        }
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        // Give IINA/mpv a moment to flush watch_later before re-reading progress.
        tokio::time::sleep(Duration::from_millis(250)).await;
        let updated = tauri::async_runtime::spawn_blocking(move || {
            let pos = crate::media::iina_progress::position(&file_path, &config_str);
            let dur = crate::media::iina_progress::duration(&file_path);
            (pos, dur)
        })
        .await
        .ok();
        use tauri::Emitter;
        if let Some((position, runtime)) = updated {
            let _ = window.emit(
                "movie-progress-updated",
                json!({
                    "id": movie_id,
                    "positionSecs": position,
                    "runtimeMinutes": runtime,
                }),
            );
        }
        let _ = window.emit("movie-exited", ());
    });
    Ok(())
}
#[tauri::command]
pub async fn probe_movie(catalog: tauri::State<'_, Catalog>, id: String) -> Result<Value> {
    let item = catalog.get(&id)?.movie_meta;
    let Some(bin) = ["/opt/homebrew/bin/ffprobe", "/usr/local/bin/ffprobe"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
    else {
        return Ok(Value::Null);
    };
    let cmd = tokio::process::Command::new(bin)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "stream=codec_type,width,height,codec_name:stream_tags=language,title:format=duration",
            "-of",
            "json",
        ])
        .arg(item.file_path)
        .kill_on_drop(true)
        .output();
    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(6), cmd).await else {
        return Ok(Value::Null);
    };
    let info: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let streams = info["streams"].as_array().cloned().unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .unwrap_or(&Value::Null);
    let width = video["width"].as_u64().unwrap_or(0);
    let resolution = match width {
        7000.. => Some("8K"),
        3600.. => Some("4K"),
        1900.. => Some("1080p"),
        1250.. => Some("720p"),
        _ => None,
    };
    let codec = video["codec_name"].as_str().map(|n| {
        if n == "h264" {
            "H.264".into()
        } else {
            n.to_uppercase()
        }
    });
    let mut embedded_subtitles = Vec::new();
    let mut sid: u32 = 0;
    for s in &streams {
        if s["codec_type"] == "subtitle" {
            sid += 1;
            let lang = s["tags"]["language"].as_str().unwrap_or("und");
            let title = s["tags"]["title"].as_str().unwrap_or("");
            let sub_codec = s["codec_name"].as_str().unwrap_or("");
            embedded_subtitles.push(json!({
                "sid": sid,
                "language": lang,
                "title": title,
                "codec": sub_codec,
            }));
        }
    }
    let minutes = info["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|d| (d / 60.).ceil() as u64);
    Ok(json!({
        "resolution": resolution,
        "codec": codec,
        "runtimeMinutes": minutes,
        "width": width,
        "height": video["height"],
        "embeddedSubtitles": embedded_subtitles,
    }))
}
#[test]
fn player_arguments_are_separate() {
    let args = arguments(
        Path::new("/Volumes/Movie SSD/Test.mkv"),
        Some(Path::new("/Volumes/Movie SSD/Test.zh-TW.srt")),
    );
    assert!(args.contains(&"--keep-running".into()));
    assert!(args.contains(&"--mpv-save-position-on-quit=yes".into()));
    assert!(args.contains(&"--mpv-sub-file=/Volumes/Movie SSD/Test.zh-TW.srt".into()));
    assert_eq!(args.last().unwrap(), "/Volumes/Movie SSD/Test.mkv");
    assert!(!arguments(Path::new("/test.mov"), None)
        .iter()
        .any(|a| a.contains("sub-file")))
}
