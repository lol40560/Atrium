use crate::crossover::{launcher, locator};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tauri::{Emitter, Manager};

const EXCLUDED_EXES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "steamerrorreporter.exe",
    "gameoverlayui.exe",
    "steamservice.exe",
    "streaming_client.exe",
    "crashhandler.exe",
    "crashhandler64.exe",
    "fossilize_replay.exe",
    "wine.exe",
    "wine64.exe",
    "services.exe",
    "explorer.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "rpcss.exe",
    "conhost.exe",
    "start.exe",
    "winemenubuilder.exe",
    "wineboot.exe",
    "rundll32.exe",
    "spoolsv.exe",
    "cmd.exe",
    "msiexec.exe",
    "tabtip.exe",
    "winecfg.exe",
    "winedbg.exe",
    "regedit.exe",
];

const INSTALLER_PATTERNS: &[(&str, &str)] = &[
    ("vc_redist", "Visual C++ Redistributable"),
    ("vcredist", "Visual C++ Redistributable"),
    ("dxsetup.exe", "DirectX Runtime"),
    ("dxwebsetup", "DirectX Runtime"),
    ("ueprereqsetup", "Unreal Prerequisites"),
    ("ue4prereqsetup", "Unreal Prerequisites"),
    ("dotnet", ".NET Runtime"),
    ("ndp4", ".NET Framework"),
    ("physx", "NVIDIA PhysX Runtime"),
    ("oalinst", "OpenAL Audio Runtime"),
    ("openal", "OpenAL Audio Runtime"),
    ("xnafx", "XNA Framework"),
    ("msiexec.exe", "Windows Installer"),
    ("java.exe", "Java Runtime"),
    ("javaw.exe", "Java Runtime"),
    ("jre-", "Java Runtime"),
    ("jdk-", "Java Runtime"),
    ("eula", "License Agreement Prompt"),
    ("setup.exe", "First-Time Setup Installer"),
    ("install.exe", "First-Time Setup Installer"),
];

fn extract_exe_basenames(cmd: &str) -> Vec<String> {
    let lower = cmd.replace('\\', "/").to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = Vec::new();
    let mut idx = 0;
    while let Some(pos) = lower[idx..].find(".exe") {
        let end = idx + pos + 4;
        let end_ok = end == bytes.len()
            || matches!(
                bytes[end],
                b' ' | b'\t' | b'"' | b'\'' | b')' | b',' | b';'
            );
        if end_ok {
            let prefix = &lower[..end];
            let start = prefix
                .rfind(|c: char| matches!(c, '/' | ' ' | '\t' | '"' | '\'' | '='))
                .map_or(0, |i| i + 1);
            let exe = &prefix[start..end];
            if exe.len() > 4 {
                out.push(exe.to_owned());
            }
        }
        idx = end;
    }
    out
}

/// Detect active first-time installer, redistributable, or EULA executables inside a bottle.
pub fn detect_installer_process(cmd: &str) -> Option<String> {
    let exes = extract_exe_basenames(cmd);
    for exe in &exes {
        if EXCLUDED_EXES.contains(&exe.as_str()) && exe != "msiexec.exe" {
            continue;
        }
        for &(pattern, label) in INSTALLER_PATTERNS {
            if exe == pattern || exe.contains(pattern) {
                return Some(label.to_owned());
            }
        }
    }
    None
}

/// Extract `.exe` basenames (lowercased) from a process command line and return
/// `true` only if at least one executable is NOT a Steam client/overlay helper
/// or Wine system daemon.
pub fn is_steam_game_process(cmd: &str) -> bool {
    let lower = cmd.replace('\\', "/").to_ascii_lowercase();
    if lower.contains("wineserver") && !lower.contains(".exe") {
        return false;
    }
    if detect_installer_process(cmd).is_some() {
        return false;
    }
    extract_exe_basenames(cmd)
        .iter()
        .any(|exe| !EXCLUDED_EXES.contains(&exe.as_str()))
}

fn read_tail(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > max_bytes {
        let _ = file.seek(SeekFrom::Start(len - max_bytes));
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn inspect_content_log_text(text: &str, app_id: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().rev().take(40).collect();
    let check_line = |line: &str| -> Option<String> {
        let l = line.to_ascii_lowercase();
        if l.contains("family") || l.contains("shared library") || l.contains("library locked") {
            return Some("Family Sharing library appears to be in use.".into());
        }
        if l.contains("no license") || l.contains("purchase") || l.contains("not owned") {
            return Some("Steam reported a license or ownership check.".into());
        }
        if l.contains("cloud") && (l.contains("conflict") || l.contains("fail") || l.contains("error")) {
            return Some("Steam Cloud sync may need your confirmation.".into());
        }
        if l.contains("login") && (l.contains("fail") || l.contains("required") || l.contains("guard")) {
            return Some("Steam may be waiting on a login or Steam Guard prompt.".into());
        }
        if l.contains("disk full") || l.contains("not enough disk") {
            return Some("Steam reported insufficient disk space.".into());
        }
        if l.contains("app launch failed") || l.contains("failed to launch") {
            return Some("Steam reported that the app launch failed.".into());
        }
        None
    };

    for line in &lines {
        if !app_id.is_empty() && line.contains(app_id) {
            if let Some(hint) = check_line(line) {
                return Some(hint);
            }
        }
    }
    for line in &lines {
        if let Some(hint) = check_line(line) {
            return Some(hint);
        }
    }
    None
}

pub fn inspect_content_log(bottle_path: &Path, app_id: &str) -> Option<String> {
    for base in ["Program Files (x86)/Steam", "Program Files/Steam", "Steam"] {
        let log = bottle_path.join("drive_c").join(base).join("logs/content_log.txt");
        if !log.is_file() {
            continue;
        }
        let recent = fs::metadata(&log)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age <= Duration::from_secs(90));
        if !recent {
            continue;
        }
        if let Some(text) = read_tail(&log, 8192) {
            if let Some(hint) = inspect_content_log_text(&text, app_id) {
                return Some(hint);
            }
        }
    }
    None
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AttentionPayload {
    id: String,
    title: String,
    bottle_name: String,
    clue: Option<String>,
}

async fn snapshot_game_processes() -> Option<Vec<String>> {
    let out = tokio::process::Command::new("/bin/ps")
        .args(["-axww", "-o", "command="])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(
        text.lines()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect(),
    )
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallerPayload {
    id: String,
    title: String,
    bottle_name: String,
    installer_name: String,
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_launch_guard(
    app: tauri::AppHandle,
    launches: Arc<Mutex<HashMap<String, Instant>>>,
    id: String,
    title: String,
    bottle_name: String,
    app_id: String,
    custom: String,
    install_dir: String,
) {
    let install_lower = install_dir
        .replace('\\', "/")
        .to_ascii_lowercase()
        .trim_end_matches('/')
        .to_owned();
    let install_rel = install_lower
        .rsplit_once("/steamapps/")
        .map(|(_, v)| v.to_owned());

    tauri::async_runtime::spawn(async move {
        let baseline = snapshot_game_processes().await.unwrap_or_default();
        let baseline_set: std::collections::HashSet<&str> =
            baseline.iter().map(String::as_str).collect();
        let start_at = Instant::now();
        let mut deadline = start_at + Duration::from_secs(18);
        let max_deadline = start_at + Duration::from_secs(300);
        let mut saw_game = false;
        let mut last_installer: Option<String> = None;
        let mut focused_installer = false;

        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let Some(lines) = snapshot_game_processes().await else {
                continue;
            };
            if let Some(installer_name) = lines.iter().find_map(|line| {
                if baseline_set.contains(line.as_str()) {
                    return None;
                }
                detect_installer_process(line)
            }) {
                // Extend grace period while a first-time setup / redistributable runs (up to 300s).
                deadline = (Instant::now() + Duration::from_secs(24)).min(max_deadline);
                if last_installer.as_deref() != Some(installer_name.as_str()) {
                    last_installer = Some(installer_name.clone());
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.emit(
                            "steam-installer-running",
                            InstallerPayload {
                                id: id.clone(),
                                title: title.clone(),
                                bottle_name: bottle_name.clone(),
                                installer_name,
                            },
                        );
                    }
                }
                if !focused_installer {
                    focused_installer = true;
                    let _ = tauri::async_runtime::spawn_blocking(|| {
                        crate::system::game_space::focus_game_window(None, None, true)
                    })
                    .await;
                }
                continue;
            }
            let matched = lines.iter().any(|line| {
                if !is_steam_game_process(line) {
                    return false;
                }
                let lower = line.replace('\\', "/").to_ascii_lowercase();
                if !install_lower.is_empty() && lower.contains(&install_lower) {
                    return true;
                }
                if let Some(ref rel) = install_rel {
                    if lower.contains(&format!("/{rel}")) {
                        return true;
                    }
                }
                // Any newly spawned non-excluded .exe counts as the game starting
                !baseline_set.contains(line.as_str())
            });
            if matched {
                saw_game = true;
                break;
            }
        }

        // Clear launch reservation cleanly so no infinite spinner persists.
        launches.lock().unwrap().remove(&id);

        if saw_game {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.emit("steam-launch-ready", serde_json::json!({ "id": id }));
            }
            return;
        }

        let steam_running = snapshot_game_processes()
            .await
            .is_some_and(|lines| {
                lines.iter().any(|l| {
                    let lower = l.to_ascii_lowercase();
                    lower.contains("steam.exe") || lower.contains("steamwebhelper.exe")
                })
            });
        let bottle_path = locator::bottle(&bottle_name).ok();
        let bottle_active = match (&bottle_path, locator::locate(&custom)) {
            (Some(bp), Ok(cx)) => {
                let bp = bp.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    launcher::running(&cx, &bp).unwrap_or(false)
                })
                .await
                .unwrap_or(false)
            }
            _ => false,
        };

        if steam_running || bottle_active {
            let clue = bottle_path
                .as_deref()
                .and_then(|bp| inspect_content_log(bp, &app_id));
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.emit(
                    "steam-attention-needed",
                    AttentionPayload {
                        id,
                        title,
                        bottle_name,
                        clue,
                    },
                );
            }
        } else if let Some(win) = app.get_webview_window("main") {
            let _ = win.emit("steam-launch-ready", serde_json::json!({ "id": id }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_steam_and_wine_daemons() {
        for cmd in [
            r#"C:\Program Files (x86)\Steam\steam.exe -silent -applaunch 1245620"#,
            r#"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe --type=renderer"#,
            r#"steamerrorreporter.exe"#,
            r#"C:\Program Files (x86)\Steam\GameOverlayUI.exe -pid 1234"#,
            r#"/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wineserver -p"#,
            r#"C:\windows\system32\services.exe"#,
            r#"C:\windows\system32\explorer.exe /desktop"#,
            r#"C:\windows\system32\winedevice.exe"#,
            r#"C:\windows\system32\plugplay.exe"#,
            r#"C:\windows\system32\rpcss.exe"#,
            r#"C:\windows\system32\conhost.exe 0x4"#,
            r#"/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/lib64/wine/x86_64-unix/wine64-preloader C:\windows\system32\svchost.exe -k netsvcs"#,
        ] {
            assert!(!is_steam_game_process(cmd), "should exclude: {cmd}");
        }
    }

    #[test]
    fn detects_real_game_executables() {
        for cmd in [
            r#"C:\Program Files (x86)\Steam\steamapps\common\ELDEN RING\Game\eldenring.exe"#,
            r#"/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/lib64/wine/x86_64-unix/wine64-preloader Z:\Volumes\SSD\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe --launcher-skip"#,
            r#"wine start_protected_game.exe"#,
            r#"Hades.exe"#,
        ] {
            assert!(is_steam_game_process(cmd), "should detect game: {cmd}");
        }
    }

    #[test]
    fn parses_content_log_clues() {
        let log = "[2026-12-25 11:00:00] AppID 1245620 state changed : Fully Installed\n\
                   [2026-12-25 11:00:05] Failed to launch AppID 1245620 - shared library locked (family)\n";
        assert_eq!(
            inspect_content_log_text(log, "1245620").as_deref(),
            Some("Family Sharing library appears to be in use.")
        );

        let cloud_log = "[2026-12-25 11:00:05] Steam Cloud conflict detected for 1091500\n";
        assert_eq!(
            inspect_content_log_text(cloud_log, "1091500").as_deref(),
            Some("Steam Cloud sync may need your confirmation.")
        );

        let ok_log = "[2026-12-25 11:00:00] AppID 1245620 update canceled : None\n";
        assert!(inspect_content_log_text(ok_log, "1245620").is_none());
    }

    #[test]
    fn detects_installer_and_redistributable_processes() {
        assert_eq!(
            detect_installer_process(r#"C:\_CommonRedist\vcredist\2022\vc_redist.x64.exe /passive"#)
                .as_deref(),
            Some("Visual C++ Redistributable")
        );
        assert_eq!(
            detect_installer_process(r#"C:\windows\system32\msiexec.exe /i setup.msi"#).as_deref(),
            Some("Windows Installer")
        );
        assert_eq!(
            detect_installer_process(r#"Z:\Steam\DirectX\DXSETUP.exe /silent"#).as_deref(),
            Some("DirectX Runtime")
        );
        assert_eq!(
            detect_installer_process(
                r#"Engine\Extras\Redist\en-us\UE4PrereqSetup_x64.exe /passive"#
            )
            .as_deref(),
            Some("Unreal Prerequisites")
        );
        assert!(detect_installer_process(
            r#"C:\Program Files (x86)\Steam\steam.exe -silent -applaunch 1245620"#
        )
        .is_none());
        assert!(detect_installer_process(
            r#"C:\Program Files (x86)\Steam\steamapps\common\Hollow Knight\hollow_knight.exe"#
        )
        .is_none());
        assert!(!is_steam_game_process(
            r#"C:\_CommonRedist\vcredist\2022\vc_redist.x64.exe /passive"#
        ));
    }
}
