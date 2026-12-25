use crate::movies::ipc::SubtitleTrackInfo;
use serde::Serialize;
use std::{
    ffi::c_void,
    sync::{LazyLock, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

extern "C" {
    fn atrium_configure_overlay_window(ns_window_ptr: *mut c_void);
    fn atrium_show_overlay_window(ns_window_ptr: *mut c_void, activate: bool);
    fn atrium_hide_overlay_window(ns_window_ptr: *mut c_void);
    fn atrium_register_hotkey(keycode: u32, carbon_mods: u32, cb: extern "C" fn()) -> i32;
    fn atrium_unregister_hotkey();
}

const CMD_KEY: u32 = 256;
const SHIFT_KEY: u32 = 512;
const OPTION_KEY: u32 = 2048;
const CONTROL_KEY: u32 = 4096;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaOverlayPayload {
    pub id: String,
    pub title: String,
    pub year: Option<String>,
    pub overview: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub subtitles: Vec<SubtitleTrackInfo>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOverlayPayload {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub bottle_name: Option<String>,
    pub started_at_unix: Option<u64>,
    pub backend_summary: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayState {
    pub mode: String, // "game" | "media"
    pub visible: bool,
    pub media: Option<MediaOverlayPayload>,
    pub game: Option<GameOverlayPayload>,
}

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static STATE: LazyLock<Mutex<Option<OverlayState>>> = LazyLock::new(|| Mutex::new(None));

extern "C" fn on_hotkey_pressed() {
    if let Some(app) = APP.get() {
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            show_or_toggle_game_overlay(&app_clone);
        });
    }
}

fn keycode_for_token(token: &str) -> Option<u32> {
    match token.to_ascii_uppercase().as_str() {
        "A" => Some(0x00),
        "S" => Some(0x01),
        "D" => Some(0x02),
        "F" => Some(0x03),
        "H" => Some(0x04),
        "G" => Some(0x05),
        "Z" => Some(0x06),
        "X" => Some(0x07),
        "C" => Some(0x08),
        "V" => Some(0x09),
        "B" => Some(0x0B),
        "Q" => Some(0x0C),
        "W" => Some(0x0D),
        "E" => Some(0x0E),
        "R" => Some(0x0F),
        "Y" => Some(0x10),
        "T" => Some(0x11),
        "1" => Some(0x12),
        "2" => Some(0x13),
        "3" => Some(0x14),
        "4" => Some(0x15),
        "6" => Some(0x16),
        "5" => Some(0x17),
        "9" => Some(0x19),
        "7" => Some(0x1A),
        "8" => Some(0x1C),
        "0" => Some(0x1D),
        "O" => Some(0x1F),
        "U" => Some(0x20),
        "I" => Some(0x22),
        "P" => Some(0x23),
        "L" => Some(0x25),
        "J" => Some(0x26),
        "K" => Some(0x28),
        "N" => Some(0x2D),
        "M" => Some(0x2E),
        "SPACE" => Some(0x31),
        "F1" => Some(0x7A),
        "F2" => Some(0x78),
        "F3" => Some(0x63),
        "F4" => Some(0x76),
        "F5" => Some(0x60),
        "F6" => Some(0x61),
        "F7" => Some(0x62),
        "F8" => Some(0x64),
        "F9" => Some(0x65),
        "F10" => Some(0x6D),
        "F11" => Some(0x67),
        "F12" => Some(0x6F),
        _ => None,
    }
}

pub fn parse_hotkey(spec: &str) -> Result<Option<(u32, u32)>, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("off")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return Ok(None);
    }
    let mut mods = 0u32;
    let mut key: Option<u32> = None;
    for raw in trimmed.split('+') {
        let tok = raw.trim();
        if tok.is_empty() {
            return Err("Invalid hotkey format.".into());
        }
        match tok.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" => mods |= CMD_KEY,
            "shift" => mods |= SHIFT_KEY,
            "opt" | "option" | "alt" => mods |= OPTION_KEY,
            "ctrl" | "control" => mods |= CONTROL_KEY,
            _ => {
                if key.is_some() {
                    return Err("Hotkey can contain only one primary key.".into());
                }
                key = Some(
                    keycode_for_token(tok)
                        .ok_or_else(|| format!("Unsupported hotkey key: {tok}"))?,
                );
            }
        }
    }
    let code = key.ok_or("Hotkey must include a primary key.")?;
    Ok(Some((code, mods)))
}

fn apply_hotkey(spec: &str) -> Result<String, String> {
    match parse_hotkey(spec)? {
        None => {
            unsafe {
                atrium_unregister_hotkey();
            }
            Ok("Off".into())
        }
        Some((keycode, mods)) => {
            let status = unsafe { atrium_register_hotkey(keycode, mods, on_hotkey_pressed) };
            if status != 0 {
                return Err(format!("macOS could not register hotkey ({status})."));
            }
            Ok(spec.trim().to_owned())
        }
    }
}

pub fn init(app: tauri::AppHandle) {
    let _ = APP.set(app);
    let _ = apply_hotkey("Cmd+Shift+G");
}

pub fn shutdown() {
    unsafe {
        atrium_unregister_hotkey();
    }
}

fn ensure_overlay_window(app: &tauri::AppHandle) -> Option<WebviewWindow> {
    if let Some(win) = app.get_webview_window("overlay") {
        if let Ok(ns_win) = win.ns_window() {
            unsafe {
                atrium_configure_overlay_window(ns_win);
            }
        }
        return Some(win);
    }
    let win = WebviewWindowBuilder::new(
        app,
        "overlay",
        WebviewUrl::App("index.html?overlay=1".into()),
    )
    .title("Atrium Overlay")
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .visible(false)
    .shadow(false)
    .inner_size(1280.0, 800.0)
    .position(0.0, 0.0)
    .build()
    .ok()?;
    if let Ok(ns_win) = win.ns_window() {
        unsafe {
            atrium_configure_overlay_window(ns_win);
        }
    }
    Some(win)
}

fn push_state(app: &tauri::AppHandle, next: OverlayState, activate: bool) {
    *STATE.lock().unwrap() = Some(next.clone());
    if let Some(win) = ensure_overlay_window(app) {
        let _ = win.emit("overlay-state", &next);
        if let Ok(ns_win) = win.ns_window() {
            unsafe {
                atrium_show_overlay_window(ns_win, activate);
            }
        } else {
            let _ = win.show();
        }
    }
}

pub fn update_media_state(app: &tauri::AppHandle, payload: MediaOverlayPayload) {
    let should_emit = {
        let mut guard = STATE.lock().unwrap();
        if let Some(s) = guard.as_mut() {
            if s.mode == "media" {
                s.media = Some(payload);
                s.visible
            } else {
                false
            }
        } else {
            false
        }
    };
    if should_emit {
        if let Some(snapshot) = STATE.lock().unwrap().clone() {
            if let Some(win) = app.get_webview_window("overlay") {
                let _ = win.emit("overlay-state", snapshot);
            }
        }
    }
}

pub fn show_media_overlay(app: &tauri::AppHandle, payload: MediaOverlayPayload) {
    let next = OverlayState {
        mode: "media".into(),
        visible: true,
        media: Some(payload),
        game: None,
    };
    push_state(app, next, false);
}

pub fn hide_overlay_window(app: &tauri::AppHandle) {
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.visible = false;
    }
    if let Some(win) = app.get_webview_window("overlay") {
        let snapshot = STATE.lock().unwrap().clone();
        if let Some(st) = snapshot {
            let _ = win.emit("overlay-state", st);
        }
        if let Ok(ns_win) = win.ns_window() {
            unsafe {
                atrium_hide_overlay_window(ns_win);
            }
        } else {
            let _ = win.hide();
        }
    }
}

pub fn show_or_toggle_game_overlay(app: &tauri::AppHandle) {
    let already_visible_game = STATE
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| s.visible && s.mode == "game");
    if already_visible_game {
        hide_overlay_window(app);
        return;
    }
    let sessions = crate::storage::playtime::active_sessions();
    let active = sessions
        .iter()
        .find(|s| s.phase == "running")
        .or_else(|| sessions.first());
    let game = active.map(|s| GameOverlayPayload {
        id: s.id.clone(),
        title: s.title.clone(),
        kind: s.kind.clone(),
        bottle_name: s.bottle_name.clone(),
        started_at_unix: s.started_at_unix,
        backend_summary: s
            .bottle_name
            .as_ref()
            .map(|b| format!("CrossOver · {b}")),
    });
    let next = OverlayState {
        mode: "game".into(),
        visible: true,
        media: None,
        game,
    };
    push_state(app, next, true);
}

#[tauri::command]
pub async fn set_overlay_hotkey(hotkey: String) -> Result<String, String> {
    apply_hotkey(&hotkey)
}

#[tauri::command]
pub fn get_overlay_state() -> Option<OverlayState> {
    STATE.lock().unwrap().clone()
}

#[tauri::command]
pub async fn toggle_game_overlay(app: tauri::AppHandle) -> Result<(), String> {
    show_or_toggle_game_overlay(&app);
    Ok(())
}

#[tauri::command]
pub async fn hide_overlay(
    app: tauri::AppHandle,
    refocus_game_id: Option<String>,
) -> Result<(), String> {
    hide_overlay_window(&app);
    if let Some(id) = refocus_game_id {
        let _ = crate::storage::playtime::focus_active_game(id).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn overlay_return_to_atrium(
    app: tauri::AppHandle,
    kind: String,
) -> Result<(), String> {
    hide_overlay_window(&app);
    if kind == "media" {
        let _ = crate::movies::ipc::media_overlay_quit_to_atrium(app.clone()).await;
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_system_volume() -> Result<u8, String> {
    let out = tokio::process::Command::new("/usr/bin/osascript")
        .args(["-e", "output volume of (get volume settings)"])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not read system volume.".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let val = text.trim().parse::<u8>().unwrap_or(50);
    Ok(val.min(100))
}

#[tauri::command]
pub async fn set_system_volume(level: u8) -> Result<(), String> {
    let clamped = level.min(100);
    let script = format!("set volume output volume {clamped}");
    let status = tokio::process::Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not set system volume.".into())
    }
}

#[tauri::command]
pub async fn take_game_screenshot() -> Result<String, String> {
    let dir = crate::crossover::locator::home().join("Pictures/Atrium");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("Atrium-{stamp}.png"));
    let status = tokio::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", &path.to_string_lossy()])
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(path.to_string_lossy().into_owned())
    } else {
        Err("macOS could not capture a screenshot.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_disabled_hotkeys() {
        assert_eq!(parse_hotkey("Cmd+Shift+G").unwrap(), Some((0x05, CMD_KEY | SHIFT_KEY)));
        assert_eq!(parse_hotkey("Opt+Space").unwrap(), Some((0x31, OPTION_KEY)));
        assert_eq!(parse_hotkey("Ctrl+Shift+O").unwrap(), Some((0x1F, CONTROL_KEY | SHIFT_KEY)));
        assert_eq!(parse_hotkey("F12").unwrap(), Some((0x6F, 0)));
        assert_eq!(parse_hotkey("off").unwrap(), None);
        assert_eq!(parse_hotkey("").unwrap(), None);
        assert!(parse_hotkey("Cmd+Shift").is_err());
        assert!(parse_hotkey("Cmd+G+H").is_err());
        assert!(parse_hotkey("Cmd+InvalidKey").is_err());
    }
}
