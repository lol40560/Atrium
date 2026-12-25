use super::{library, vdf_parser};
use crate::crossover::locator::{bottle, home, root};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::Arc,
    time::Duration,
};
use tauri::{Emitter, Manager};
use tokio::sync::Notify;

pub const STATE_UNINSTALLED: u64 = 1;
pub const STATE_UPDATE_REQUIRED: u64 = 2;
pub const STATE_FULLY_INSTALLED: u64 = 4;
pub const STATE_UPDATE_RUNNING: u64 = 256;
pub const STATE_UPDATE_PAUSED: u64 = 512;
pub const STATE_UPDATE_STARTED: u64 = 1024;
pub const STATE_DOWNLOADING: u64 = 1_048_576;
pub const STATE_STAGING: u64 = 2_097_152;
pub const STATE_COMMITTING: u64 = 4_194_304;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamAppState {
    pub status: String,
    pub state_flags: u64,
    pub progress: f64,
    pub bytes_downloaded: u64,
    pub bytes_to_download: u64,
    pub bytes_staged: u64,
    pub bytes_to_stage: u64,
    pub last_played: Option<u64>,
}

fn ratio(done: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }
}

pub fn decode_app_state(
    flags: u64,
    bytes_downloaded: u64,
    bytes_to_download: u64,
    bytes_staged: u64,
    bytes_to_stage: u64,
    last_played: Option<u64>,
) -> SteamAppState {
    let (status, progress) = if flags & STATE_UPDATE_PAUSED != 0 {
        let p = if bytes_to_download > 0 {
            ratio(bytes_downloaded, bytes_to_download)
        } else {
            ratio(bytes_staged, bytes_to_stage)
        };
        ("paused", p)
    } else if flags & (STATE_STAGING | STATE_COMMITTING) != 0 && bytes_to_stage > 0 {
        ("staging", ratio(bytes_staged, bytes_to_stage))
    } else if flags & (STATE_DOWNLOADING | STATE_UPDATE_RUNNING) != 0 && bytes_to_download > 0 {
        ("downloading", ratio(bytes_downloaded, bytes_to_download))
    } else if flags & (STATE_STAGING | STATE_COMMITTING) != 0 {
        ("staging", 0.0)
    } else if flags & (STATE_DOWNLOADING | STATE_UPDATE_RUNNING | STATE_UPDATE_STARTED) != 0 {
        ("downloading", ratio(bytes_downloaded, bytes_to_download))
    } else if flags & STATE_UPDATE_REQUIRED != 0 {
        ("update_required", 0.0)
    } else if flags & STATE_FULLY_INSTALLED != 0 || flags == 0 {
        ("ready", 1.0)
    } else if flags & STATE_UNINSTALLED != 0 {
        ("uninstalled", 0.0)
    } else {
        ("ready", 1.0)
    };

    SteamAppState {
        status: status.into(),
        state_flags: flags,
        progress,
        bytes_downloaded,
        bytes_to_download,
        bytes_staged,
        bytes_to_stage,
        last_played: last_played.filter(|&t| t > 0),
    }
}

pub fn parse_app_state(app_state: &vdf_parser::Value) -> SteamAppState {
    let num = |k: &str| app_state.field(k).and_then(|s| s.parse::<u64>().ok());
    let flags = num("StateFlags").unwrap_or(STATE_FULLY_INSTALLED);
    let bytes_downloaded = num("BytesDownloaded").unwrap_or(0);
    let bytes_to_download = num("BytesToDownload").unwrap_or(0);
    let bytes_staged = num("BytesStaged").unwrap_or(0);
    let bytes_to_stage = num("BytesToStage").unwrap_or(0);
    let last_played = num("LastPlayed").filter(|&t| t > 0);
    decode_app_state(
        flags,
        bytes_downloaded,
        bytes_to_download,
        bytes_staged,
        bytes_to_stage,
        last_played,
    )
}

fn collect_states_in_dirs(
    dirs: Vec<std::path::PathBuf>,
    prefix: &str,
    out: &mut HashMap<String, SteamAppState>,
) {
    for dir in dirs {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(parsed) = vdf_parser::parse(&text) else {
                continue;
            };
            let Some(app_state) = parsed.get("AppState") else {
                continue;
            };
            let Some(id) = app_state
                .field("appid")
                .and_then(|s| s.parse::<u32>().ok())
                .map(|n| n.to_string())
            else {
                continue;
            };
            if id == "228980" {
                continue;
            }
            if let Some(title) = app_state.field("name") {
                let lower = title.to_lowercase();
                if lower.contains("proton") || lower.contains("steam linux runtime") {
                    continue;
                }
            }
            out.insert(format!("{prefix}{id}"), parse_app_state(app_state));
        }
    }
}

pub fn poll_all_states() -> HashMap<String, SteamAppState> {
    let mut out = HashMap::new();
    // Native macOS Steam
    let native_root = home().join("Library/Application Support/Steam");
    let native_dirs = library::steamapps_dirs([native_root], |s| {
        Path::new(s).is_absolute().then(|| s.into())
    });
    collect_states_in_dirs(native_dirs, "mac:steam:", &mut out);

    // CrossOver bottles
    for entry in fs::read_dir(root()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Ok(b) = bottle(&name) {
            let roots = ["Program Files (x86)/Steam", "Program Files/Steam", "Steam"]
                .map(|base| b.join("drive_c").join(base));
            let dirs = library::steamapps_dirs(roots, |s| library::dosdevices(&b, s));
            collect_states_in_dirs(dirs, &format!("cx:{name}:"), &mut out);
        }
    }
    out
}

async fn steam_or_crossover_active() -> bool {
    if crate::storage::playtime::busy() {
        return true;
    }
    let Ok(out) = tokio::process::Command::new("/bin/ps")
        .args(["-axww", "-o", "comm="])
        .output()
        .await
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    String::from_utf8_lossy(&out.stdout).lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        let exe = lower.rsplit('/').next().unwrap_or("");
        lower.contains("/crossover.app/")
            || matches!(
                exe,
                "steam_osx" | "steam" | "wine" | "wine64" | "wineserver" | "wine64-preloader"
            )
    })
}

pub fn start_poller(app: tauri::AppHandle) -> Arc<Notify> {
    let notify = Arc::new(Notify::new());
    let signal = notify.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_snapshot: HashMap<String, SteamAppState> = HashMap::new();
        loop {
            let has_busy = last_snapshot.values().any(|s| s.status != "ready");
            let active = has_busy || steam_or_crossover_active().await;
            if active {
                let next = tauri::async_runtime::spawn_blocking(poll_all_states)
                    .await
                    .unwrap_or_default();
                if next != last_snapshot {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.emit("steam-state-update", &next);
                    }
                    last_snapshot = next;
                }
                let _ = tokio::time::timeout(Duration::from_secs(2), signal.notified()).await;
            } else {
                let _ = tokio::time::timeout(Duration::from_secs(10), signal.notified()).await;
            }
        }
    });
    notify
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ready_state() {
        let s = decode_app_state(STATE_FULLY_INSTALLED, 0, 0, 0, 0, Some(1700000000));
        assert_eq!(s.status, "ready");
        assert_eq!(s.progress, 1.0);
        assert_eq!(s.last_played, Some(1700000000));
    }

    #[test]
    fn decodes_downloading_and_progress_math() {
        let s = decode_app_state(
            STATE_UPDATE_RUNNING | STATE_DOWNLOADING,
            420,
            1000,
            0,
            0,
            None,
        );
        assert_eq!(s.status, "downloading");
        assert!((s.progress - 0.42).abs() < 1e-9);

        // Zero denominator safe
        let zero = decode_app_state(STATE_DOWNLOADING, 100, 0, 0, 0, None);
        assert_eq!(zero.status, "downloading");
        assert_eq!(zero.progress, 0.0);

        // Clamps above 1.0
        let over = decode_app_state(STATE_DOWNLOADING, 1200, 1000, 0, 0, None);
        assert_eq!(over.progress, 1.0);
    }

    #[test]
    fn decodes_staging_and_committing() {
        let s = decode_app_state(
            STATE_FULLY_INSTALLED | STATE_STAGING,
            1000,
            1000,
            880,
            1000,
            None,
        );
        assert_eq!(s.status, "staging");
        assert!((s.progress - 0.88).abs() < 1e-9);

        let c = decode_app_state(STATE_COMMITTING, 0, 0, 50, 100, None);
        assert_eq!(c.status, "staging");
        assert!((c.progress - 0.5).abs() < 1e-9);
    }

    #[test]
    fn decodes_paused_preserving_progress() {
        let s = decode_app_state(
            STATE_UPDATE_PAUSED | STATE_DOWNLOADING | STATE_UPDATE_RUNNING,
            640,
            1000,
            0,
            0,
            None,
        );
        assert_eq!(s.status, "paused");
        assert!((s.progress - 0.64).abs() < 1e-9);

        let staged_pause = decode_app_state(
            STATE_UPDATE_PAUSED | STATE_STAGING,
            0,
            0,
            300,
            1000,
            None,
        );
        assert_eq!(staged_pause.status, "paused");
        assert!((staged_pause.progress - 0.3).abs() < 1e-9);
    }

    #[test]
    fn decodes_update_required_and_uninstalled() {
        let u = decode_app_state(
            STATE_FULLY_INSTALLED | STATE_UPDATE_REQUIRED,
            0,
            0,
            0,
            0,
            None,
        );
        assert_eq!(u.status, "update_required");
        assert_eq!(u.progress, 0.0);

        let rm = decode_app_state(STATE_UNINSTALLED, 0, 0, 0, 0, None);
        assert_eq!(rm.status, "uninstalled");
        assert_eq!(rm.progress, 0.0);
    }

    #[test]
    fn parses_app_state_from_vdf_and_defaults_missing_flags() {
        let parsed = vdf_parser::parse(
            r#"AppState {
                appid 1091500
                name "Cyberpunk 2077"
                StateFlags 1048834
                BytesDownloaded 64
                BytesToDownload 100
                BytesStaged 0
                BytesToStage 0
                LastPlayed 1700000123
            }"#,
        )
        .unwrap();
        let st = parse_app_state(parsed.get("AppState").unwrap());
        assert_eq!(st.status, "downloading");
        assert!((st.progress - 0.64).abs() < 1e-9);
        assert_eq!(st.last_played, Some(1700000123));

        let minimal = vdf_parser::parse(r#"AppState { appid 42 name "Test" }"#).unwrap();
        let st2 = parse_app_state(minimal.get("AppState").unwrap());
        assert_eq!(st2.status, "ready");
        assert_eq!(st2.progress, 1.0);
        assert_eq!(st2.last_played, None);
    }
}
