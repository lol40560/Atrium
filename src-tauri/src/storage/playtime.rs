use crate::steam::playtime_sync::SteamPlaytimeEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{LazyLock, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub total_seconds: u64,
    #[serde(default)]
    pub local_seconds: Option<u64>,
    #[serde(default)]
    pub steam_synced_seconds: u64,
    #[serde(default)]
    pub last_session_seconds: u64,
    #[serde(default)]
    pub session_count: u64,
    #[serde(default)]
    pub steam_last_played: Option<u64>,
}

impl Record {
    pub fn local(&self) -> u64 {
        self.local_seconds.unwrap_or(self.total_seconds)
    }

    pub fn add_local_seconds(&mut self, delta: u64) {
        let next_local = self.local().saturating_add(delta);
        self.local_seconds = Some(next_local);
        self.total_seconds = next_local.max(self.steam_synced_seconds);
    }

    pub fn apply_steam_sync(&mut self, synced_seconds: u64, last_played: Option<u64>) -> bool {
        let mut changed = false;
        // Preserve legacy total_seconds as local_seconds on first sync migration.
        if self.local_seconds.is_none() {
            self.local_seconds = Some(self.total_seconds);
        }
        if synced_seconds > self.steam_synced_seconds {
            self.steam_synced_seconds = synced_seconds;
            changed = true;
        }
        if let Some(ts) = last_played.filter(|&t| t > 0) {
            if self.steam_last_played.is_none_or(|prev| ts > prev) {
                self.steam_last_played = Some(ts);
                changed = true;
            }
        }
        let next_total = self.local().max(self.steam_synced_seconds);
        if next_total != self.total_seconds {
            self.total_seconds = next_total;
            changed = true;
        }
        changed
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveGame {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub bottle_name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSessionInfo {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub bottle_name: Option<String>,
    pub phase: String,
    pub started_at_unix: Option<u64>,
    pub installer_name: Option<String>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EmulatorCrashPayload {
    id: String,
    title: String,
    emulator_id: String,
    emulator_name: String,
    exit_code: Option<i32>,
    hint: String,
}

type Ledger = HashMap<String, Record>;

fn load(path: &Path) -> Ledger {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn file() -> std::path::PathBuf {
    super::root().join("playtime.json")
}

struct Session {
    title: String,
    kind: String,
    bottle_name: Option<String>,
    path: String,
    wine: bool,
    managed: bool,
    pid: Option<u32>,
    exe_names: Vec<String>,
    cmd_keywords: Vec<String>,
    requested: Instant,
    started: Option<Instant>,
    started_unix: Option<u64>,
    installer_name: Option<String>,
    installer_focused: bool,
    counted: u64,
    missing_since: Option<Instant>,
    credited_on_missing: bool,
    grace_secs: u64,
    dedicated_space: bool,
    was_fullscreen: bool,
    app_name_hint: Option<String>,
}

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);
static LEDGER: LazyLock<Mutex<Ledger>> = LazyLock::new(|| Mutex::new(load(&file())));

pub fn init(app: tauri::AppHandle) {
    let _ = APP.set(app);
}

fn snapshot_sessions(active: &HashMap<String, Session>) -> Vec<ActiveSessionInfo> {
    active
        .iter()
        .map(|(id, s)| {
            let phase = if s.installer_name.is_some() {
                "installing"
            } else if s.started.is_some() {
                "running"
            } else {
                "launching"
            };
            ActiveSessionInfo {
                id: id.clone(),
                title: s.title.clone(),
                kind: s.kind.clone(),
                bottle_name: s.bottle_name.clone(),
                phase: phase.into(),
                started_at_unix: s.started_unix,
                installer_name: s.installer_name.clone(),
            }
        })
        .collect()
}

fn emit_sessions() {
    if let Some(app) = APP.get() {
        if let Some(win) = app.get_webview_window("main") {
            let list = snapshot_sessions(&SESSIONS.lock().unwrap());
            let _ = win.emit("active-sessions-changed", list);
        }
    }
}

pub fn is_game_active(id: &str) -> bool {
    SESSIONS.lock().unwrap().contains_key(id)
}

#[tauri::command]
pub fn active_sessions() -> Vec<ActiveSessionInfo> {
    snapshot_sessions(&SESSIONS.lock().unwrap())
}

#[tauri::command]
pub async fn focus_active_game(id: String) -> Result<(), String> {
    let (pid, app_name, is_wine) = {
        let active = SESSIONS.lock().unwrap();
        let s = active.get(&id).ok_or("This game is not currently running.")?;
        (s.pid, s.app_name_hint.clone(), s.wine)
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::system::game_space::focus_game_window(pid, app_name, is_wine)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn emit_updated() {
    if let Some(app) = APP.get() {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.emit("playtime-updated", ());
        }
    }
}

#[tauri::command]
pub fn playtime() -> Ledger {
    LEDGER.lock().unwrap().clone()
}

#[tauri::command]
pub fn active_game() -> Option<ActiveGame> {
    let active = SESSIONS.lock().unwrap();
    active
        .iter()
        .find(|(_, s)| matches!(s.kind.as_str(), "crossover_steam" | "emulator_rom"))
        .map(|(id, s)| ActiveGame {
            id: id.clone(),
            title: s.title.clone(),
            kind: s.kind.clone(),
            bottle_name: s.bottle_name.clone(),
        })
}

#[tauri::command]
pub async fn stop_active_game(id: String, custom: String) -> Result<(), String> {
    let (bottle_name, pid, path, exe_names, cmd_keywords, wine) = {
        let mut active = SESSIONS.lock().unwrap();
        let mut ledger = LEDGER.lock().unwrap();
        if let Some(mut s) = active.remove(&id) {
            if let Some(row) = ledger.get_mut(&id) {
                credit(row, &mut s);
                let _ = super::write(&file(), &*ledger);
            }
            (
                s.bottle_name,
                s.pid,
                s.path,
                s.exe_names,
                s.cmd_keywords,
                s.wine,
            )
        } else {
            return Ok(());
        }
    };
    emit_sessions();
    emit_updated();

    if let Some(name) = bottle_name {
        tauri::async_runtime::spawn_blocking(move || {
            let app = crate::crossover::locator::locate(&custom)?;
            let b = crate::crossover::locator::bottle(&name)?;
            crate::crossover::launcher::stop(&app, &b)
        })
        .await
        .map_err(|e| e.to_string())??;
    } else if !wine {
        let mut pids = Vec::new();
        if let Some(p) = pid {
            pids.push(p);
        }
        if !exe_names.is_empty() || !path.is_empty() {
            if let Ok(out) = tokio::process::Command::new("/bin/ps")
                .args(["-axww", "-o", "pid=,command="])
                .output()
                .await
            {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for (matched_pid, cmd) in text.lines().filter_map(parse_ps_line) {
                        if matches_native(cmd, &path, &exe_names, &cmd_keywords)
                            && !pids.contains(&matched_pid)
                        {
                            pids.push(matched_pid);
                        }
                    }
                }
            }
        }
        for target_pid in pids {
            let pid_str = target_pid.to_string();
            let _ = tokio::process::Command::new("/bin/kill")
                .args(["-TERM", &pid_str])
                .status()
                .await;
            tokio::time::sleep(Duration::from_millis(800)).await;
            let alive = tokio::process::Command::new("/bin/kill")
                .args(["-0", &pid_str])
                .status()
                .await
                .is_ok_and(|s| s.success());
            if alive {
                let _ = tokio::process::Command::new("/bin/kill")
                    .args(["-KILL", &pid_str])
                    .status()
                    .await;
            }
        }
    }
    Ok(())
}

pub fn merge_steam_sync(entries: &HashMap<String, SteamPlaytimeEntry>) -> bool {
    let changed = {
        let mut ledger = LEDGER.lock().unwrap();
        let mut dirty = false;
        for (id, entry) in entries {
            let row = ledger.entry(id.clone()).or_default();
            if row.apply_steam_sync(entry.playtime_seconds, entry.last_played) {
                dirty = true;
            }
        }
        if dirty {
            let _ = super::write(&file(), &*ledger);
        }
        dirty
    };
    if changed {
        emit_updated();
    }
    changed
}

fn spawn_steam_resync() {
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let _ = tauri::async_runtime::spawn_blocking(
            crate::steam::playtime_sync::sync_all_steam_playtime,
        )
        .await;
    });
}

fn native_handoff_rules(path: &Path, bundle_id: Option<&str>) -> (Vec<String>, Vec<String>) {
    let mut exe_names = Vec::new();
    let mut cmd_keywords = Vec::new();

    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        let s = stem.to_ascii_lowercase();
        if !s.is_empty() {
            exe_names.push(s);
        }
    }
    if let Ok(info) = plist::Value::from_file(path.join("Contents/Info.plist")) {
        if let Some(exec) = info
            .as_dictionary()
            .and_then(|d| d.get("CFBundleExecutable"))
            .and_then(|v| v.as_string())
        {
            let lower = exec.to_ascii_lowercase();
            if !lower.is_empty() && !exe_names.contains(&lower) {
                exe_names.push(lower);
            }
        }
    }

    let hint = format!(
        "{} {} {}",
        path.to_string_lossy().to_ascii_lowercase(),
        bundle_id.unwrap_or("").to_ascii_lowercase(),
        exe_names.join(" ")
    );
    if hint.contains("roblox") {
        for name in [
            "robloxplayer",
            "roblox",
            "robloxplayerinstaller",
            "robloxstudio",
        ] {
            if !exe_names.iter().any(|x| x == name) {
                exe_names.push(name.into());
            }
        }
    }
    if hint.contains("minecraft") {
        for name in ["minecraft", "minecraft launcher"] {
            if !exe_names.iter().any(|x| x == name) {
                exe_names.push(name.into());
            }
        }
        cmd_keywords.push("minecraft".into());
        cmd_keywords.push("mojang".into());
    }
    if hint.contains("league of legends") || hint.contains("riotclient") {
        for name in ["leagueoflegends", "riotclientservices"] {
            if !exe_names.iter().any(|x| x == name) {
                exe_names.push(name.into());
            }
        }
    }
    (exe_names, cmd_keywords)
}

fn exe_basename(cmd: &str) -> &str {
    // Handles both `/Applications/Foo.app/Contents/MacOS/Foo arg` and bare names.
    let first = if let Some(idx) = cmd.find("/contents/macos/") {
        let rest = &cmd[idx + "/contents/macos/".len()..];
        rest.split_whitespace().next().unwrap_or(rest)
    } else {
        cmd.split_whitespace()
            .next()
            .unwrap_or(cmd)
            .rsplit('/')
            .next()
            .unwrap_or(cmd)
    };
    first
}

fn matches_native(cmd: &str, path: &str, exe_names: &[String], cmd_keywords: &[String]) -> bool {
    let lower = cmd.trim().replace('\\', "/").to_ascii_lowercase();
    if !path.is_empty() && lower.starts_with(path) {
        return true;
    }
    let base = exe_basename(&lower);
    if exe_names.iter().any(|name| name == base) {
        return true;
    }
    // Check if an executable name appears as `/<name>` inside a MacOS bundle path.
    if lower.contains(".app/contents/macos/")
        && exe_names
            .iter()
            .any(|name| lower.contains(&format!("/macos/{name}")))
    {
        return true;
    }
    // Handle Java-launched games like Minecraft where argv carries the game jar/directory.
    if cmd_keywords.iter().any(|kw| lower.contains(kw))
        && (lower.contains("java") || lower.contains(".jar") || lower.contains("minecraft"))
    {
        return true;
    }
    false
}

fn matches_wine(cmd: &str, path: &str) -> bool {
    let cmd = cmd.trim().replace('\\', "/").to_ascii_lowercase();
    let rel = path
        .rsplit_once("/steamapps/")
        .map(|(_, v)| v)
        .unwrap_or(path);
    cmd.contains(".exe") && (cmd.contains(path) || cmd.contains(&format!("/{rel}")))
}

fn matches_session(cmd: &str, s: &Session) -> bool {
    if s.wine {
        matches_wine(cmd, &s.path)
    } else {
        matches_native(cmd, &s.path, &s.exe_names, &s.cmd_keywords)
    }
}

fn credit(row: &mut Record, session: &mut Session) {
    let Some(start) = session.started else { return };
    let seconds = start.elapsed().as_secs();
    let delta = seconds.saturating_sub(session.counted);
    row.add_local_seconds(delta);
    row.last_session_seconds = seconds;
    session.counted = seconds;
}

fn maybe_record_thermal(id: &str, session_seconds: u64) {
    if session_seconds >= 300 {
        let id = id.to_owned();
        tauri::async_runtime::spawn_blocking(move || {
            crate::compat::verdicts::record_session_thermal_if_needed(id);
        });
    }
}

pub fn flush() {
    let mut active = SESSIONS.lock().unwrap();
    if active.is_empty() {
        return;
    }
    let mut ledger = LEDGER.lock().unwrap();
    for (id, s) in active.iter_mut() {
        if let Some(row) = ledger.get_mut(id) {
            credit(row, s);
        }
    }
    let _ = super::write(&file(), &*ledger);
}

pub fn parse_ps_line(line: &str) -> Option<(u32, &str)> {
    let trimmed = line.trim_start();
    let split = trimmed.find(|c: char| c.is_whitespace())?;
    let pid = trimmed[..split].parse::<u32>().ok()?;
    let cmd = trimmed[split..].trim_start();
    (!cmd.is_empty()).then_some((pid, cmd))
}

pub fn track(item: &Value, dedicated_space: bool, was_fullscreen: bool) {
    let Some(path) = super::volumes::location(item) else {
        return;
    };
    let Some(path_str) = path.to_str() else {
        return;
    };
    let id = item["id"].as_str().unwrap().to_owned();
    let title = item["title"].as_str().unwrap_or("Game").to_owned();
    let kind = item["kind"].as_str().unwrap_or("macos_native").to_owned();
    let wine = item["crossoverMeta"].is_object();
    let bottle_name = item["crossoverMeta"]["bottleName"].as_str().map(String::from);
    let is_steam = wine || item["nativeMeta"]["steamAppId"].is_string();
    let bundle_id = item["nativeMeta"]["bundleId"].as_str();
    let (exe_names, cmd_keywords) = if wine {
        (vec![], vec![])
    } else {
        native_handoff_rules(path, bundle_id)
    };
    let grace_secs = if wine { 6 } else { 20 };
    let app_name_hint = if wine {
        None
    } else {
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(String::from)
            .or_else(|| Some(title.clone()))
    };

    let mut active = SESSIONS.lock().unwrap();
    if active.contains_key(&id) {
        return;
    }
    let start_worker = active.values().all(|s| s.managed);
    active.insert(
        id,
        Session {
            title,
            kind,
            bottle_name,
            path: format!("{}/", path_str.to_ascii_lowercase().trim_end_matches('/')),
            wine,
            managed: false,
            pid: None,
            exe_names,
            cmd_keywords,
            requested: Instant::now(),
            started: None,
            started_unix: None,
            installer_name: None,
            installer_focused: false,
            counted: 0,
            missing_since: None,
            credited_on_missing: false,
            grace_secs,
            dedicated_space,
            was_fullscreen,
            app_name_hint,
        },
    );
    drop(active);
    emit_sessions();

    if is_steam {
        // Trigger poller so status updates immediately.
        let _ = is_steam;
    }
    if !start_worker {
        return;
    }
    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let Ok(out) = tokio::process::Command::new("/bin/ps")
                .args(["-axww", "-o", "pid=,command="])
                .output()
                .await
            else {
                continue;
            };
            if !out.status.success() {
                continue;
            }
            let text = String::from_utf8_lossy(&out.stdout);
            let parsed_lines: Vec<(u32, &str)> = text.lines().filter_map(parse_ps_line).collect();
            let mut steam_ended = false;
            let mut dirty = false;
            let mut sessions_changed = false;
            let mut promote_queue: Vec<(Option<u32>, Option<String>)> = Vec::new();
            let mut focus_installer = false;
            let mut return_info: Option<bool> = None;
            {
                let mut active = SESSIONS.lock().unwrap();
                let mut ledger = LEDGER.lock().unwrap();
                let before_len = active.len();
                active.retain(|id, s| {
                    if s.managed {
                        return true;
                    }
                    if s.wine && s.started.is_none() {
                        if let Some(installer) = parsed_lines
                            .iter()
                            .find_map(|(_, cmd)| crate::steam::guard::detect_installer_process(cmd))
                        {
                            if s.installer_name.as_deref() != Some(installer.as_str()) {
                                s.installer_name = Some(installer);
                                sessions_changed = true;
                            }
                            if !s.installer_focused {
                                s.installer_focused = true;
                                focus_installer = true;
                            }
                            // Extend waiting timeout while an installer/EULA runs.
                            return s.requested.elapsed() < Duration::from_secs(360);
                        } else if s.installer_name.is_some() {
                            s.installer_name = None;
                            sessions_changed = true;
                        }
                    }
                    if let Some((matched_pid, _)) =
                        parsed_lines.iter().find(|(_, cmd)| matches_session(cmd, s))
                    {
                        s.missing_since = None;
                        s.credited_on_missing = false;
                        if s.installer_name.is_some() {
                            s.installer_name = None;
                            sessions_changed = true;
                        }
                        let row = ledger.entry(id.clone()).or_default();
                        if s.started.is_none() {
                            s.started = Some(Instant::now());
                            s.started_unix = Some(now_unix());
                            s.pid = Some(*matched_pid);
                            row.session_count += 1;
                            row.last_session_seconds = 0;
                            dirty = true;
                            sessions_changed = true;
                            if s.dedicated_space {
                                promote_queue.push((Some(*matched_pid), s.app_name_hint.clone()));
                            }
                        }
                        if s.started.unwrap().elapsed().as_secs() >= s.counted + 30 {
                            credit(row, s);
                            dirty = true;
                        }
                        true
                    } else if s.started.is_none() {
                        let keep = s.requested.elapsed() < Duration::from_secs(120);
                        if !keep && (s.wine || id.starts_with("mac:steam:")) {
                            steam_ended = true;
                        }
                        keep
                    } else {
                        let since = *s.missing_since.get_or_insert_with(Instant::now);
                        if !s.credited_on_missing {
                            credit(ledger.get_mut(id).unwrap(), s);
                            s.credited_on_missing = true;
                            dirty = true;
                        }
                        let keep = since.elapsed() < Duration::from_secs(s.grace_secs);
                        if !keep {
                            maybe_record_thermal(id, s.counted);
                            if s.wine || id.starts_with("mac:steam:") {
                                steam_ended = true;
                            }
                            if s.dedicated_space {
                                return_info = Some(s.was_fullscreen);
                            }
                        }
                        keep
                    }
                });
                if active.len() != before_len {
                    sessions_changed = true;
                }
                if dirty {
                    let _ = super::write(&file(), &*ledger);
                }
            }
            if focus_installer {
                let _ = tauri::async_runtime::spawn_blocking(|| {
                    crate::system::game_space::focus_game_window(None, None, true)
                })
                .await;
            }
            for (pid, name_hint) in promote_queue {
                crate::system::game_space::promote_to_dedicated_space(pid, name_hint);
            }
            if sessions_changed {
                emit_sessions();
            }
            if dirty {
                emit_updated();
            }
            if steam_ended {
                spawn_steam_resync();
            }
            let all_managed = SESSIONS.lock().unwrap().values().all(|s| s.managed);
            let none_left = SESSIONS.lock().unwrap().is_empty();
            if none_left {
                if let (Some(was_full), Some(app)) = (return_info, APP.get()) {
                    crate::system::game_space::return_to_atrium(app, was_full);
                }
            }
            if all_managed {
                break;
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn track_child(
    id: String,
    title: String,
    emulator_id: String,
    emulator_name: String,
    mut child: tokio::process::Child,
    dedicated_space: bool,
    was_fullscreen: bool,
) {
    let pid = child.id();
    if dedicated_space {
        crate::system::game_space::promote_to_dedicated_space(pid, Some(emulator_name.clone()));
    }
    let prev_record = {
        let mut active = SESSIONS.lock().unwrap();
        let mut ledger = LEDGER.lock().unwrap();
        active.insert(
            id.clone(),
            Session {
                title: title.clone(),
                kind: "emulator_rom".into(),
                bottle_name: None,
                path: String::new(),
                wine: false,
                managed: true,
                pid,
                exe_names: vec![],
                cmd_keywords: vec![],
                requested: Instant::now(),
                started: Some(Instant::now()),
                started_unix: Some(now_unix()),
                installer_name: None,
                installer_focused: false,
                counted: 0,
                missing_since: None,
                credited_on_missing: false,
                grace_secs: 0,
                dedicated_space,
                was_fullscreen,
                app_name_hint: Some(emulator_name.clone()),
            },
        );
        let row = ledger.entry(id.clone()).or_default();
        let prev = row.clone();
        row.session_count += 1;
        row.last_session_seconds = 0;
        let _ = super::write(&file(), &*ledger);
        prev
    };
    emit_sessions();
    let launched_at = Instant::now();
    tauri::async_runtime::spawn(async move {
        loop {
            let interval = if launched_at.elapsed() < Duration::from_millis(3500) {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(3)
            };
            tokio::time::sleep(interval).await;
            let wait_result = child.try_wait();
            let exited = matches!(wait_result, Ok(Some(_)) | Err(_));
            if exited {
                let exit_status = match wait_result {
                    Ok(Some(s)) => Some(s),
                    _ => None,
                };
                let fast_crash = launched_at.elapsed() < Duration::from_secs(3)
                    && exit_status.is_some_and(|s| !s.success());
                let mut dirty = false;
                let mut return_home = false;
                {
                    let mut active = SESSIONS.lock().unwrap();
                    let mut ledger = LEDGER.lock().unwrap();
                    if let Some(mut s) = active.remove(&id) {
                        if fast_crash {
                            ledger.insert(id.clone(), prev_record.clone());
                            dirty = true;
                        } else if let Some(row) = ledger.get_mut(&id) {
                            credit(row, &mut s);
                            maybe_record_thermal(&id, s.counted);
                            dirty = true;
                            if dedicated_space && active.is_empty() {
                                return_home = true;
                            }
                        }
                        if dirty {
                            let _ = super::write(&file(), &*ledger);
                        }
                    }
                }
                emit_sessions();
                if dirty {
                    emit_updated();
                }
                if return_home {
                    if let Some(app) = APP.get() {
                        crate::system::game_space::return_to_atrium(app, was_fullscreen);
                    }
                }
                if fast_crash {
                    if let Some(app) = APP.get() {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.emit(
                                "emulator-fast-crash",
                                EmulatorCrashPayload {
                                    id,
                                    title,
                                    emulator_id,
                                    emulator_name: emulator_name.clone(),
                                    exit_code: exit_status.and_then(|s| s.code()),
                                    hint: format!(
                                        "{emulator_name} exited immediately. This usually means missing BIOS, keys, or an invalid core."
                                    ),
                                },
                            );
                        }
                    }
                }
                break;
            }
            let mut dirty = false;
            {
                let mut active = SESSIONS.lock().unwrap();
                let mut ledger = LEDGER.lock().unwrap();
                if let Some(s) = active.get_mut(&id) {
                    if s.started.unwrap().elapsed().as_secs() >= s.counted + 30 {
                        if let Some(row) = ledger.get_mut(&id) {
                            credit(row, s);
                            let _ = super::write(&file(), &*ledger);
                            dirty = true;
                        }
                    }
                } else {
                    break;
                }
            }
            if dirty {
                emit_updated();
            }
        }
    });
}

pub fn busy() -> bool {
    !SESSIONS.lock().unwrap().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("playtime.json");
        let mut ledger = Ledger::new();
        ledger.insert(
            "mac:game".into(),
            Record {
                session_count: 2,
                total_seconds: 400,
                local_seconds: Some(400),
                steam_synced_seconds: 0,
                last_session_seconds: 25,
                steam_last_played: None,
            },
        );
        super::super::write(&path, &ledger).unwrap();
        let data = load(&path);
        assert_eq!(data["mac:game"].total_seconds, 400);
        assert_eq!(data["mac:game"].session_count, 2);
        assert_eq!(data["mac:game"].last_session_seconds, 25);
    }

    #[test]
    fn legacy_record_and_steam_sync_merge_without_double_count() {
        let legacy: Record =
            serde_json::from_str(r#"{"totalSeconds":600,"lastSessionSeconds":120,"sessionCount":2}"#)
                .unwrap();
        let mut rec = legacy;
        // Steam synced is higher -> display Steam total, keep local intact
        assert!(rec.apply_steam_sync(3600, Some(1700000000)));
        assert_eq!(rec.local(), 600);
        assert_eq!(rec.steam_synced_seconds, 3600);
        assert_eq!(rec.total_seconds, 3600);
        assert_eq!(rec.steam_last_played, Some(1700000000));

        // Re-syncing identical values is a no-op
        assert!(!rec.apply_steam_sync(3600, Some(1700000000)));
        assert_eq!(rec.total_seconds, 3600);

        // Local playtime grows without double-counting Steam synced seconds
        rec.add_local_seconds(100);
        assert_eq!(rec.local(), 700);
        assert_eq!(rec.total_seconds, 3600);
        rec.add_local_seconds(3000);
        assert_eq!(rec.local(), 3700);
        assert_eq!(rec.total_seconds, 3700);
    }

    #[test]
    fn game_process_excludes_steam_client() {
        assert!(matches_wine(
            r#"wine C:\Steam\steamapps\common\A\game.exe"#,
            "/path/steamapps/common/a/"
        ));
        assert!(!matches_wine(
            "steam.exe -applaunch 55",
            "/path/steamapps/common/a/"
        ));
    }

    #[test]
    fn parses_ps_pid_and_command() {
        assert_eq!(
            parse_ps_line("  4242 /Applications/Roblox.app/Contents/MacOS/RobloxPlayer --arg"),
            Some((4242, "/Applications/Roblox.app/Contents/MacOS/RobloxPlayer --arg"))
        );
        assert_eq!(parse_ps_line("badline"), None);
    }

    #[test]
    fn native_handoff_tracks_roblox_and_minecraft() {
        let (roblox_exes, roblox_kw) =
            native_handoff_rules(Path::new("/Applications/Roblox.app"), Some("com.roblox.Roblox"));
        assert!(matches_native(
            "/Applications/Roblox.app/Contents/MacOS/RobloxPlayer --launch",
            "/applications/roblox.app/",
            &roblox_exes,
            &roblox_kw
        ));
        assert!(matches_native(
            "/Users/me/Library/Roblox/Versions/abc/RobloxPlayer.app/Contents/MacOS/RobloxPlayer",
            "/applications/roblox.app/",
            &roblox_exes,
            &roblox_kw
        ));

        let (mc_exes, mc_kw) = native_handoff_rules(
            Path::new("/Applications/Minecraft.app"),
            Some("com.mojang.minecraftlauncher"),
        );
        assert!(matches_native(
            "/Library/Java/runtime/bin/java -Xmx4G -jar minecraft-client.jar",
            "/applications/minecraft.app/",
            &mc_exes,
            &mc_kw
        ));
        assert!(!matches_native(
            "/Applications/Safari.app/Contents/MacOS/Safari",
            "/applications/roblox.app/",
            &roblox_exes,
            &roblox_kw
        ));
    }
}
