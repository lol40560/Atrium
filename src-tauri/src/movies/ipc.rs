use crate::system::overlay::{self, MediaOverlayPayload};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tauri::Manager;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrackInfo {
    pub id: Option<i64>,
    pub label: String,
    pub lang: String,
    pub selected: bool,
    pub sidecar_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ActiveMediaInfo {
    pub id: String,
    pub title: String,
    pub year: Option<String>,
    pub overview: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub socket_path: PathBuf,
    pub subtitle_paths: Vec<PathBuf>,
    pub languages: Vec<String>,
}

#[derive(Clone, Debug)]
struct LiveMedia {
    info: ActiveMediaInfo,
    paused: bool,
    position_secs: f64,
    duration_secs: f64,
    tracks: Vec<SubtitleTrackInfo>,
    pause_seq: u64,
}

static ACTIVE: LazyLock<Mutex<Option<LiveMedia>>> = LazyLock::new(|| Mutex::new(None));

pub fn parse_mpv_sub_tracks(
    track_list: &[Value],
    sidecars: &[PathBuf],
    sidecar_langs: &[String],
) -> Vec<SubtitleTrackInfo> {
    let mut out = Vec::new();
    let mut seen_external = std::collections::HashSet::new();

    for t in track_list {
        if t["type"].as_str() != Some("sub") {
            continue;
        }
        let id = t["id"].as_i64();
        let lang = t["lang"].as_str().unwrap_or("").trim().to_owned();
        let title = t["title"].as_str().unwrap_or("").trim();
        let ext_file = t["external-filename"].as_str().map(String::from);
        if let Some(ref ef) = ext_file {
            seen_external.insert(ef.to_ascii_lowercase());
        }
        let label = if !title.is_empty() {
            title.to_owned()
        } else if !lang.is_empty() {
            lang.to_uppercase()
        } else if let Some(n) = id {
            format!("Subtitle {n}")
        } else {
            "Subtitle".into()
        };
        out.push(SubtitleTrackInfo {
            id,
            label,
            lang,
            selected: t["selected"].as_bool().unwrap_or(false),
            sidecar_path: ext_file,
        });
    }

    for (i, path) in sidecars.iter().enumerate() {
        let path_str = path.to_string_lossy().into_owned();
        if seen_external.contains(&path_str.to_ascii_lowercase()) {
            continue;
        }
        let lang = sidecar_langs.get(i).cloned().unwrap_or_default();
        let label = if !lang.is_empty() {
            lang.clone()
        } else {
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Subtitle")
                .to_owned()
        };
        out.push(SubtitleTrackInfo {
            id: None,
            label,
            lang,
            selected: false,
            sidecar_path: Some(path_str),
        });
    }

    out
}

fn build_payload(live: &LiveMedia) -> MediaOverlayPayload {
    let dur = if live.duration_secs > 1.0 {
        live.duration_secs
    } else {
        live.info.runtime_minutes.unwrap_or(0) as f64 * 60.0
    };
    MediaOverlayPayload {
        id: live.info.id.clone(),
        title: live.info.title.clone(),
        year: live.info.year.clone(),
        overview: live.info.overview.clone(),
        position_secs: live.position_secs,
        duration_secs: dur,
        subtitles: live.tracks.clone(),
    }
}

async fn send_command(socket_path: &Path, payload: Value) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket_path)
        .await
        .map_err(|e| format!("Player IPC unavailable: {e}"))?;
    let mut line = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .await
        .map_err(|e| e.to_string())?;
    let _ = stream.flush().await;
    Ok(())
}

pub fn active_movie_id() -> Option<String> {
    ACTIVE.lock().unwrap().as_ref().map(|l| l.info.id.clone())
}

pub fn active_playback_snapshot() -> Option<(String, f64, bool)> {
    ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| (l.info.id.clone(), l.position_secs, l.paused))
}

pub async fn send_active_command(payload: Value) -> Result<(), String> {
    let sock = ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.info.socket_path.clone())
        .ok_or("No active movie session.")?;
    send_command(&sock, payload).await
}

pub fn cleanup_session(app: &tauri::AppHandle, socket_path: &Path) {
    let ended_id = {
        let mut guard = ACTIVE.lock().unwrap();
        let matches = guard
            .as_ref()
            .is_some_and(|l| l.info.socket_path == socket_path);
        if matches {
            guard.take().map(|l| l.info.id)
        } else {
            None
        }
    };
    if let Some(movie_id) = ended_id {
        overlay::hide_overlay_window(app);
        crate::share::on_iina_event(&movie_id, crate::share::sync::IinaSyncEvent::Ended);
    }
    let _ = std::fs::remove_file(socket_path);
}

pub fn spawn_mpv_watcher(app: tauri::AppHandle, info: ActiveMediaInfo) {
    let initial_tracks = parse_mpv_sub_tracks(&[], &info.subtitle_paths, &info.languages);
    *ACTIVE.lock().unwrap() = Some(LiveMedia {
        info: info.clone(),
        paused: false,
        position_secs: 0.0,
        duration_secs: info.runtime_minutes.unwrap_or(0) as f64 * 60.0,
        tracks: initial_tracks,
        pause_seq: 0,
    });

    let sock = info.socket_path.clone();
    tauri::async_runtime::spawn(async move {
        let mut connected = None;
        for _ in 0..24 {
            if let Ok(stream) = UnixStream::connect(&sock).await {
                connected = Some(stream);
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let Some(stream) = connected else {
            return;
        };
        let (read_half, mut write_half) = stream.into_split();
        for (req_id, prop) in [
            (1, "pause"),
            (2, "time-pos"),
            (3, "duration"),
            (4, "track-list"),
            (5, "sid"),
        ] {
            let cmd = format!(
                "{}\n",
                json!({ "command": ["observe_property", req_id, prop] })
            );
            if write_half.write_all(cmd.as_bytes()).await.is_err() {
                break;
            }
        }
        let _ = write_half.flush().await;

        let mut lines = BufReader::new(read_half).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg["event"].as_str() != Some("property-change") {
                continue;
            }
            let name = msg["name"].as_str().unwrap_or("");
            let data = &msg["data"];
            match name {
                "time-pos" => {
                    if let Some(pos) = data.as_f64() {
                        let (payload, sync_evt) = {
                            let mut guard = ACTIVE.lock().unwrap();
                            if let Some(live) = guard.as_mut() {
                                let jumped = (pos - live.position_secs).abs() > 1.8;
                                live.position_secs = pos;
                                let evt = if jumped {
                                    crate::share::sync::IinaSyncEvent::Seek(pos, live.paused)
                                } else {
                                    crate::share::sync::IinaSyncEvent::Position(pos, live.paused)
                                };
                                (live.paused.then(|| build_payload(live)), Some((live.info.id.clone(), evt)))
                            } else {
                                (None, None)
                            }
                        };
                        if let Some(p) = payload {
                            overlay::update_media_state(&app, p);
                        }
                        if let Some((mid, evt)) = sync_evt {
                            crate::share::on_iina_event(&mid, evt);
                        }
                    }
                }
                "duration" => {
                    if let Some(dur) = data.as_f64() {
                        if let Some(live) = ACTIVE.lock().unwrap().as_mut() {
                            live.duration_secs = dur;
                        }
                    }
                }
                "track-list" => {
                    if let Some(arr) = data.as_array() {
                        let payload = {
                            let mut guard = ACTIVE.lock().unwrap();
                            if let Some(live) = guard.as_mut() {
                                live.tracks = parse_mpv_sub_tracks(
                                    arr,
                                    &live.info.subtitle_paths,
                                    &live.info.languages,
                                );
                                live.paused.then(|| build_payload(live))
                            } else {
                                None
                            }
                        };
                        if let Some(p) = payload {
                            overlay::update_media_state(&app, p);
                        }
                    }
                }
                "sid" => {
                    let selected_id = data.as_i64();
                    let payload = {
                        let mut guard = ACTIVE.lock().unwrap();
                        if let Some(live) = guard.as_mut() {
                            for t in &mut live.tracks {
                                t.selected = selected_id.is_some() && t.id == selected_id;
                            }
                            live.paused.then(|| build_payload(live))
                        } else {
                            None
                        }
                    };
                    if let Some(p) = payload {
                        overlay::update_media_state(&app, p);
                    }
                }
                "pause" => {
                    let is_paused = data.as_bool().unwrap_or(false);
                    if !is_paused {
                        let sync_info = {
                            let mut guard = ACTIVE.lock().unwrap();
                            if let Some(live) = guard.as_mut() {
                                live.paused = false;
                                live.pause_seq = live.pause_seq.wrapping_add(1);
                                Some((live.info.id.clone(), live.position_secs))
                            } else {
                                None
                            }
                        };
                        overlay::hide_overlay_window(&app);
                        if let Some((mid, pos)) = sync_info {
                            crate::share::on_iina_event(
                                &mid,
                                crate::share::sync::IinaSyncEvent::Pause(false, pos),
                            );
                        }
                    } else {
                        let (seq, sync_info) = {
                            let mut guard = ACTIVE.lock().unwrap();
                            if let Some(live) = guard.as_mut() {
                                live.paused = true;
                                live.pause_seq = live.pause_seq.wrapping_add(1);
                                (
                                    Some(live.pause_seq),
                                    Some((live.info.id.clone(), live.position_secs)),
                                )
                            } else {
                                (None, None)
                            }
                        };
                        if let Some((mid, pos)) = sync_info {
                            crate::share::on_iina_event(
                                &mid,
                                crate::share::sync::IinaSyncEvent::Pause(true, pos),
                            );
                        }
                        if let Some(expected_seq) = seq {
                            let app_clone = app.clone();
                            tauri::async_runtime::spawn(async move {
                                // 1.1s debounce prevents overlay flashing during quick seeks.
                                tokio::time::sleep(Duration::from_millis(1100)).await;
                                let payload = {
                                    let guard = ACTIVE.lock().unwrap();
                                    guard.as_ref().and_then(|live| {
                                        (live.paused && live.pause_seq == expected_seq)
                                            .then(|| build_payload(live))
                                    })
                                };
                                if let Some(p) = payload {
                                    overlay::show_media_overlay(&app_clone, p);
                                }
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        cleanup_session(&app, &sock);
    });
}

#[tauri::command]
pub async fn media_overlay_resume(app: tauri::AppHandle) -> Result<(), String> {
    let sock = ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.info.socket_path.clone());
    overlay::hide_overlay_window(&app);
    if let Some(path) = sock {
        send_command(&path, json!({ "command": ["set_property", "pause", false] })).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn media_overlay_set_subtitle(
    app: tauri::AppHandle,
    sid: Option<i64>,
    sidecar_path: Option<String>,
) -> Result<Vec<SubtitleTrackInfo>, String> {
    let sock = ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.info.socket_path.clone())
        .ok_or("No active movie session.")?;

    if let Some(id) = sid {
        send_command(&sock, json!({ "command": ["set_property", "sid", id] })).await?;
    } else if let Some(ref sp) = sidecar_path {
        let candidate = PathBuf::from(sp);
        let allowed = ACTIVE.lock().unwrap().as_ref().is_some_and(|l| {
            l.info
                .subtitle_paths
                .iter()
                .any(|p| p == &candidate)
        });
        if !allowed || !candidate.is_file() {
            return Err("Subtitle file is unavailable.".into());
        }
        send_command(
            &sock,
            json!({ "command": ["sub-add", sp, "select"] }),
        )
        .await?;
    } else {
        send_command(&sock, json!({ "command": ["set_property", "sid", "no"] })).await?;
    }

    let (tracks, payload) = {
        let mut guard = ACTIVE.lock().unwrap();
        if let Some(live) = guard.as_mut() {
            for t in &mut live.tracks {
                if let Some(id) = sid {
                    t.selected = t.id == Some(id);
                } else if let Some(ref sp) = sidecar_path {
                    t.selected = t.sidecar_path.as_deref() == Some(sp.as_str());
                } else {
                    t.selected = false;
                }
            }
            (live.tracks.clone(), build_payload(live))
        } else {
            return Ok(vec![]);
        }
    };
    overlay::update_media_state(&app, payload);
    Ok(tracks)
}

#[tauri::command]
pub async fn media_overlay_quit_to_atrium(app: tauri::AppHandle) -> Result<(), String> {
    let sock = ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.info.socket_path.clone());
    overlay::hide_overlay_window(&app);
    if let Some(path) = sock {
        let _ = send_command(&path, json!({ "command": ["quit-watch-later"] })).await;
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_embedded_and_sidecar_subtitle_tracks() {
        let tracks = vec![
            json!({ "type": "video", "id": 1 }),
            json!({ "type": "sub", "id": 1, "lang": "eng", "title": "English SDH", "selected": false }),
            json!({ "type": "sub", "id": 2, "lang": "zho", "selected": true, "external-filename": "/movies/a.zh-TW.srt" }),
        ];
        let sidecars = vec![
            PathBuf::from("/movies/a.zh-TW.srt"),
            PathBuf::from("/movies/a.jpn.srt"),
        ];
        let langs = vec!["zh-TW".to_owned(), "Japanese".to_owned()];

        let out = parse_mpv_sub_tracks(&tracks, &sidecars, &langs);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].label, "English SDH");
        assert_eq!(out[0].id, Some(1));
        assert!(!out[0].selected);
        assert_eq!(out[1].id, Some(2));
        assert!(out[1].selected);
        assert_eq!(out[2].id, None);
        assert_eq!(out[2].label, "Japanese");
        assert_eq!(out[2].sidecar_path.as_deref(), Some("/movies/a.jpn.srt"));
    }
}
