use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const PROTECTED_NAMES: &[&str] = &[
    "atrium",
    "finder",
    "crossover",
    "steam",
    "iina",
    "spotify",
    "system settings",
    "system preferences",
    "dolphin",
    "pcsx2",
    "pcsx2-qt",
    "ppssppsdl",
    "ppsspp",
    "ryujinx",
    "ryubing",
    "retroarch",
];

const PROTECTED_BUNDLES: &[&str] = &[
    "com.atrium.mac",
    "com.apple.finder",
    "com.codeweavers.crossover",
    "com.valvesoftware.steam",
    "com.colliderli.iina",
    "com.spotify.client",
    "com.apple.systempreferences",
    "org.dolphin-emu.dolphin",
    "net.pcsx2.pcsx2",
    "org.ppsspp.ppsspp",
    "org.ryujinx.ryujinx",
    "com.libretro.retroarch",
];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkAppAction {
    Hide,
    GracefulQuit,
}

impl Default for WorkAppAction {
    fn default() -> Self {
        Self::Hide
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkAppRule {
    pub app_name: String,
    pub bundle_id: Option<String>,
    #[serde(default)]
    pub action: WorkAppAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningApp {
    pub app_name: String,
    pub bundle_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSnapshot {
    pub hidden_apps: Vec<RunningApp>,
    pub quit_apps: Vec<RunningApp>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplySummary {
    pub hidden_count: usize,
    pub quit_requested_count: usize,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSummary {
    pub restored_hidden_count: usize,
    pub quit_apps_to_restore: Vec<RunningApp>,
    pub warning: Option<String>,
}

pub fn is_protected(app_name: &str, bundle_id: Option<&str>, extra_protected: &[String]) -> bool {
    let name = app_name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return true;
    }
    if PROTECTED_NAMES.contains(&name.as_str()) {
        return true;
    }
    if crate::emulators::presets::emulator_app_names(&[])
        .iter()
        .any(|emu| emu.eq_ignore_ascii_case(&name))
    {
        return true;
    }
    if let Some(bundle) = bundle_id.map(|b| b.trim().to_ascii_lowercase()) {
        if !bundle.is_empty() && PROTECTED_BUNDLES.contains(&bundle.as_str()) {
            return true;
        }
    }
    extra_protected.iter().any(|extra| {
        let e = extra.trim().to_ascii_lowercase();
        !e.is_empty()
            && (name == e
                || bundle_id
                    .is_some_and(|b| !b.trim().is_empty() && b.trim().eq_ignore_ascii_case(&e)))
    })
}

fn parse_running_apps(stdout: &str) -> Vec<RunningApp> {
    let mut apps = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, '\x1f');
        let name = parts.next().unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let raw_bundle = parts.next().map(str::trim).unwrap_or("");
        let bundle_id = (!raw_bundle.is_empty() && raw_bundle != "missing value")
            .then(|| raw_bundle.to_string());
        apps.push(RunningApp {
            app_name: name.to_string(),
            bundle_id,
        });
    }
    apps
}

fn check_osascript_error(stderr: &str) -> String {
    if stderr.contains("(-1743)") || stderr.contains("(-1744)") {
        return "Allow Atrium to control System Events in System Settings → Privacy & Security → Automation.".into();
    }
    let clean = stderr.trim();
    if clean.is_empty() {
        "AppleScript failed.".into()
    } else {
        clean.chars().take(240).collect()
    }
}

fn list_running_user_apps_sync(extra_protected: &[String]) -> Result<Vec<RunningApp>, String> {
    let script = r#"
with timeout of 4 seconds
  tell application "System Events"
    set out to ""
    repeat with p in (every application process whose background only is false)
      set n to ""
      set b to ""
      try
        set n to name of p
      end try
      try
        set b to bundle identifier of p
      end try
      if n is not "" then
        set out to out & n & (character id 31) & b & linefeed
      end if
    end repeat
    return out
  end tell
end timeout
"#;
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(check_osascript_error(&String::from_utf8_lossy(&out.stderr)));
    }
    let mut seen = HashSet::new();
    let mut apps: Vec<RunningApp> = parse_running_apps(&String::from_utf8_lossy(&out.stdout))
        .into_iter()
        .filter(|app| !is_protected(&app.app_name, app.bundle_id.as_deref(), extra_protected))
        .filter(|app| {
            let key = app
                .bundle_id
                .as_deref()
                .unwrap_or(&app.app_name)
                .to_ascii_lowercase();
            seen.insert(key)
        })
        .collect();
    apps.sort_by(|a, b| a.app_name.to_lowercase().cmp(&b.app_name.to_lowercase()));
    Ok(apps)
}

#[tauri::command]
pub async fn list_running_user_apps(
    extra_protected: Option<Vec<String>>,
) -> Result<Vec<RunningApp>, String> {
    let extra = extra_protected.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || list_running_user_apps_sync(&extra))
        .await
        .map_err(|e| e.to_string())?
}

fn app_key(app: &RunningApp) -> String {
    app.bundle_id
        .as_deref()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or(&app.app_name)
        .trim()
        .to_ascii_lowercase()
}

pub fn match_rules(
    running: &[RunningApp],
    rules: &[WorkAppRule],
    extra_protected: &[String],
) -> (Vec<RunningApp>, Vec<RunningApp>) {
    let mut to_hide = Vec::new();
    let mut to_quit = Vec::new();
    let mut claimed = HashSet::new();

    for rule in rules {
        if is_protected(&rule.app_name, rule.bundle_id.as_deref(), extra_protected) {
            continue;
        }
        let rule_bundle = rule
            .bundle_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let rule_name = rule.app_name.trim();

        let matched = running.iter().find(|proc| {
            if let Some(rb) = rule_bundle {
                if proc
                    .bundle_id
                    .as_deref()
                    .is_some_and(|pb| pb.trim().eq_ignore_ascii_case(rb))
                {
                    return true;
                }
            }
            !rule_name.is_empty() && proc.app_name.trim().eq_ignore_ascii_case(rule_name)
        });

        let Some(proc) = matched else {
            continue;
        };
        if is_protected(&proc.app_name, proc.bundle_id.as_deref(), extra_protected) {
            continue;
        }
        if !claimed.insert(app_key(proc)) {
            continue;
        }
        match rule.action {
            WorkAppAction::Hide => to_hide.push(proc.clone()),
            WorkAppAction::GracefulQuit => to_quit.push(proc.clone()),
        }
    }

    (to_hide, to_quit)
}

fn set_app_visible(app_name: &str, visible: bool) -> Result<(), String> {
    if app_name.trim().is_empty() {
        return Ok(());
    }
    let state = if visible { "true" } else { "false" };
    let script = format!(
        r#"
on run argv
  set targetName to item 1 of argv
  with timeout of 3 seconds
    tell application "System Events"
      if exists application process targetName then
        set visible of application process targetName to {state}
      end if
    end tell
  end timeout
end run
"#
    );
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &script, "--", app_name])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(check_osascript_error(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn graceful_quit_app(app: &RunningApp) -> Result<(), String> {
    // Always use standard polite macOS quit — never kill -9, pkill -9, or SIGSTOP.
    let (script, target) = if let Some(bundle_id) = app
        .bundle_id
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    {
        (
            r#"
on run argv
  set bid to item 1 of argv
  ignoring application responses
    if application id bid is running then
      tell application id bid to quit
    end if
  end ignoring
end run
"#,
            bundle_id,
        )
    } else {
        (
            r#"
on run argv
  set appName to item 1 of argv
  ignoring application responses
    if application appName is running then
      tell application appName to quit
    end if
  end ignoring
end run
"#,
            app.app_name.trim(),
        )
    };
    if target.is_empty() {
        return Ok(());
    }
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", script, "--", target])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(check_osascript_error(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn relaunch_app(app: &RunningApp) -> Result<(), String> {
    if let Some(bundle_id) = app
        .bundle_id
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty() && !b.starts_with('-'))
    {
        let status = Command::new("/usr/bin/open")
            .args(["-b", bundle_id])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(());
        }
    }
    let name = app.app_name.trim();
    if name.is_empty() || name.starts_with('-') {
        return Err("Invalid application name.".into());
    }
    let status = Command::new("/usr/bin/open")
        .args(["-a", name])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Could not reopen {name}."))
    }
}

fn snapshot_path() -> PathBuf {
    crate::storage::root().join("workspace_snapshot.json")
}

fn load_snapshot(path: &Path) -> Option<WorkspaceSnapshot> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

pub fn apply_console_on(rules: &[WorkAppRule], extra_protected: &[String]) -> ApplySummary {
    if rules.is_empty() {
        return ApplySummary::default();
    }
    let running = match list_running_user_apps_sync(extra_protected) {
        Ok(apps) => apps,
        Err(warning) => {
            return ApplySummary {
                hidden_count: 0,
                quit_requested_count: 0,
                warning: Some(warning),
            };
        }
    };
    let (to_hide, to_quit) = match_rules(&running, rules, extra_protected);
    let mut hidden_apps = Vec::new();
    let mut quit_apps = Vec::new();
    let mut warning: Option<String> = None;

    for app in to_hide {
        match set_app_visible(&app.app_name, false) {
            Ok(()) => hidden_apps.push(app),
            Err(e) => {
                if warning.is_none() {
                    warning = Some(e);
                }
            }
        }
    }

    for app in to_quit {
        match graceful_quit_app(&app) {
            Ok(()) => quit_apps.push(app),
            Err(e) => {
                if warning.is_none() {
                    warning = Some(e);
                }
            }
        }
    }

    let snapshot = WorkspaceSnapshot {
        hidden_apps,
        quit_apps,
    };
    if !snapshot.hidden_apps.is_empty() || !snapshot.quit_apps.is_empty() {
        let _ = crate::storage::write(&snapshot_path(), &snapshot);
    }

    ApplySummary {
        hidden_count: snapshot.hidden_apps.len(),
        quit_requested_count: snapshot.quit_apps.len(),
        warning,
    }
}

pub fn apply_console_off(auto_restore: bool) -> RestoreSummary {
    let path = snapshot_path();
    let Some(snapshot) = load_snapshot(&path) else {
        return RestoreSummary::default();
    };
    let mut restored_hidden_count = 0usize;
    let mut warning: Option<String> = None;

    for app in &snapshot.hidden_apps {
        match set_app_visible(&app.app_name, true) {
            Ok(()) => restored_hidden_count += 1,
            Err(e) => {
                if warning.is_none() {
                    warning = Some(e);
                }
            }
        }
    }

    let _ = fs::remove_file(&path);

    let quit_apps_to_restore = if auto_restore {
        for app in &snapshot.quit_apps {
            if let Err(e) = relaunch_app(app) {
                if warning.is_none() {
                    warning = Some(e);
                }
            }
        }
        Vec::new()
    } else {
        snapshot.quit_apps
    };

    RestoreSummary {
        restored_hidden_count,
        quit_apps_to_restore,
        warning,
    }
}

#[tauri::command]
pub async fn restore_work_apps(apps: Vec<RunningApp>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut launched = 0usize;
        let mut last_err: Option<String> = None;
        for app in apps {
            if is_protected(&app.app_name, app.bundle_id.as_deref(), &[]) {
                continue;
            }
            match relaunch_app(&app) {
                Ok(()) => launched += 1,
                Err(e) => last_err = Some(e),
            }
        }
        if launched == 0 {
            if let Some(err) = last_err {
                return Err(err);
            }
        }
        Ok(launched)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_allowlist_blocks_core_and_emulator_apps() {
        for name in [
            "Atrium",
            "atrium",
            "Finder",
            "CrossOver",
            "Steam",
            "IINA",
            "Spotify",
            "System Settings",
            "Dolphin",
            "PCSX2",
            "PCSX2-Qt",
            "PPSSPPSDL",
            "Ryujinx",
            "RetroArch",
        ] {
            assert!(is_protected(name, None, &[]), "{name} must be protected");
        }
        assert!(is_protected("Helper", Some("com.apple.finder"), &[]));
        assert!(is_protected("Unknown", Some("com.atrium.mac"), &[]));
        assert!(is_protected("Azahar", None, &["Azahar".into()]));
        assert!(!is_protected("Slack", Some("com.tinyspeck.slackmacgap"), &[]));
        assert!(!is_protected("Visual Studio Code", Some("com.microsoft.VSCode"), &[]));
    }

    #[test]
    fn match_rules_enforces_allowlist_and_matches_by_bundle_id() {
        let running = vec![
            RunningApp {
                app_name: "Finder".into(),
                bundle_id: Some("com.apple.finder".into()),
            },
            RunningApp {
                app_name: "Electron".into(),
                bundle_id: Some("com.microsoft.VSCode".into()),
            },
            RunningApp {
                app_name: "Slack".into(),
                bundle_id: Some("com.tinyspeck.slackmacgap".into()),
            },
            RunningApp {
                app_name: "Ryujinx".into(),
                bundle_id: Some("org.ryujinx.ryujinx".into()),
            },
            RunningApp {
                app_name: "CustomEmu".into(),
                bundle_id: Some("com.example.customemu".into()),
            },
        ];
        let rules = vec![
            WorkAppRule {
                app_name: "Finder".into(),
                bundle_id: Some("com.apple.finder".into()),
                action: WorkAppAction::GracefulQuit,
            },
            WorkAppRule {
                app_name: "Atrium".into(),
                bundle_id: Some("com.atrium.mac".into()),
                action: WorkAppAction::Hide,
            },
            WorkAppRule {
                app_name: "Ryujinx".into(),
                bundle_id: None,
                action: WorkAppAction::GracefulQuit,
            },
            WorkAppRule {
                app_name: "CustomEmu".into(),
                bundle_id: None,
                action: WorkAppAction::Hide,
            },
            WorkAppRule {
                app_name: "Visual Studio Code".into(),
                bundle_id: Some("com.microsoft.VSCode".into()),
                action: WorkAppAction::GracefulQuit,
            },
            WorkAppRule {
                app_name: "Slack".into(),
                bundle_id: None,
                action: WorkAppAction::Hide,
            },
            WorkAppRule {
                app_name: "Xcode".into(),
                bundle_id: Some("com.apple.dt.Xcode".into()),
                action: WorkAppAction::GracefulQuit,
            },
        ];
        let extra = vec!["CustomEmu".into()];
        let (to_hide, to_quit) = match_rules(&running, &rules, &extra);
        assert_eq!(to_hide.len(), 1);
        assert_eq!(to_hide[0].app_name, "Slack");
        assert_eq!(to_quit.len(), 1);
        assert_eq!(to_quit[0].bundle_id.as_deref(), Some("com.microsoft.VSCode"));
    }

    #[test]
    fn parses_running_apps_output() {
        let out = "Visual Studio Code\x1fcom.microsoft.VSCode\nMyTool\x1fmissing value\n\nSlack\x1fcom.tinyspeck.slackmacgap\n";
        let apps = parse_running_apps(out);
        assert_eq!(apps.len(), 3);
        assert_eq!(apps[0].app_name, "Visual Studio Code");
        assert_eq!(apps[0].bundle_id.as_deref(), Some("com.microsoft.VSCode"));
        assert_eq!(apps[1].app_name, "MyTool");
        assert!(apps[1].bundle_id.is_none());
        assert_eq!(apps[2].app_name, "Slack");
    }

    #[test]
    fn snapshot_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("workspace_snapshot.json");
        let snap = WorkspaceSnapshot {
            hidden_apps: vec![RunningApp {
                app_name: "Slack".into(),
                bundle_id: Some("com.tinyspeck.slackmacgap".into()),
            }],
            quit_apps: vec![RunningApp {
                app_name: "Xcode".into(),
                bundle_id: Some("com.apple.dt.Xcode".into()),
            }],
        };
        crate::storage::write(&path, &snap).unwrap();
        let loaded = load_snapshot(&path).unwrap();
        assert_eq!(loaded, snap);
    }
}
