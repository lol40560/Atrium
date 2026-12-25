use crate::system::workspace::{self, RunningApp, WorkAppRule};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    ffi::{c_char, c_void, CStr},
    process::{Child, Command, Stdio},
    sync::Mutex,
};
use tauri::Manager;
extern "C" {
    fn atrium_outputs(
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, u32, *const c_char, bool),
    ) -> i32;
    fn atrium_set_output(device: u32) -> i32;
}
extern "C" fn output(context: *mut c_void, id: u32, label: *const c_char, active: bool) {
    // SAFETY: atrium_outputs calls this synchronously with the live Vec and a NUL-terminated string.
    unsafe {
        let rows = &mut *context.cast::<Vec<Value>>();
        let name = CStr::from_ptr(label).to_string_lossy();
        rows.push(json!({"id":id,"name":name,"active":active}));
    }
}
fn devices(select: Option<u32>) -> Result<Vec<Value>, String> {
    let mut rows = Vec::<Value>::new();
    // SAFETY: the helper holds no references after this call. Only output device IDs are accepted.
    unsafe {
        if let Some(id) = select {
            if atrium_set_output(id) != 0 {
                return Err("Output unavailable. Reconnect it and retry.".into());
            }
        }
        if atrium_outputs((&mut rows as *mut Vec<Value>).cast(), output) != 0 {
            return Err("Could not read CoreAudio outputs.".into());
        }
    }
    Ok(rows)
}
#[tauri::command]
pub async fn audio_outputs(select: Option<u32>) -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || devices(select))
        .await
        .map_err(|e| e.to_string())?
}
fn parse_hid(data: &[u8]) -> Vec<Value> {
    let Ok(rows) = plist::from_bytes::<Vec<plist::Dictionary>>(data) else {
        return vec![];
    };
    rows.iter()
        .filter_map(|d| {
            let name = d.get("Product")?.as_string()?;
            let lower = name.to_lowercase();
            let usage = |k: &str| d.get(k).and_then(|v| v.as_unsigned_integer());
            if !(usage("PrimaryUsagePage") == Some(1)
                && matches!(usage("PrimaryUsage"), Some(4 | 5)))
                && ![
                    "gamepad",
                    "controller",
                    "dualsense",
                    "dualshock",
                    "joy-con",
                    "xbox",
                ]
                .iter()
                .any(|n| lower.contains(n))
            {
                return None;
            }
            let battery = usage("BatteryPercent").filter(|n| *n <= 100);
            Some(json!({"name":name,"battery":battery}))
        })
        .collect()
}
#[tauri::command]
pub async fn controllers() -> Vec<Value> {
    match tokio::process::Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "AppleDeviceManagementHIDEventService", "-a"])
        .output()
        .await
    {
        Ok(out) => parse_hid(&out.stdout),
        Err(_) => vec![],
    }
}
#[tauri::command]
pub async fn high_pressure() -> bool {
    // Use the kernel pressure level rather than unused physical pages (which exclude file cache).
    let query = tokio::process::Command::new("/usr/bin/memory_pressure")
        .arg("-Q")
        .output()
        .await;
    if let Ok(out) = query {
        if low_available(&String::from_utf8_lossy(&out.stdout)) {
            return true;
        }
    }
    let level = tokio::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.memorystatus_vm_pressure_level"])
        .output()
        .await;
    if let Ok(out) = level {
        if out.status.success() {
            return matches!(String::from_utf8_lossy(&out.stdout).trim(), "2" | "4");
        }
    }
    false
}
fn low_available(report: &str) -> bool {
    report
        .lines()
        .filter_map(|s| {
            s.strip_prefix("System-wide memory free percentage: ")?
                .strip_suffix('%')?
                .parse::<u8>()
                .ok()
        })
        .any(|v| v < 20)
}
#[tauri::command]
pub async fn ambient_allowed(app: tauri::AppHandle) -> bool {
    if app.get_webview_window("youtube-tv").is_some()
        || !app
            .get_webview_window("main")
            .is_some_and(|w| w.is_focused().unwrap_or(false))
        || crate::storage::playtime::busy()
    {
        return false;
    }
    let Ok(out) = tokio::process::Command::new("/bin/ps")
        .args(["-axww", "-o", "comm="])
        .output()
        .await
    else {
        return false;
    };
    out.status.success()
        && !String::from_utf8_lossy(&out.stdout).lines().any(|p| {
            let p = p.to_ascii_lowercase();
            p.contains("/crossover.app/")
                || p.contains("/iina.app/")
                || [
                    "iina",
                    "iina-cli",
                    "wine",
                    "wine64",
                    "wineserver",
                    "wine64-preloader",
                    "dolphin",
                    "pcsx2",
                    "pcsx2-qt",
                    "ppssppsdl",
                    "ryujinx",
                    "ryubing",
                    "retroarch",
                ]
                .contains(&p.rsplit('/').next().unwrap_or(""))
        })
}
struct Awake {
    child: Child,
    off: String,
    hidden_count: usize,
    quit_requested_count: usize,
    auto_restore: bool,
    entered_fullscreen: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleModeStatus {
    pub enabled: bool,
    pub hidden_count: usize,
    pub quit_requested_count: usize,
    pub restored_hidden_count: usize,
    pub quit_apps_to_restore: Vec<RunningApp>,
    pub warning: Option<String>,
}
static CONSOLE: Mutex<Option<Awake>> = Mutex::new(None);
fn shortcut(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(());
    }
    if name.starts_with('-') || name.contains(['\0', '\n', '\r']) {
        return Err("Invalid Shortcut name.".into());
    }
    let mut child = Command::new("/usr/bin/shortcuts")
        .args(["run", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
fn change(
    enabled: bool,
    on: String,
    off: String,
    rules: Vec<WorkAppRule>,
    auto_restore: bool,
    extra_protected: Vec<String>,
    entered_fullscreen: bool,
) -> Result<(ConsoleModeStatus, bool), String> {
    let mut active = CONSOLE.lock().unwrap();
    if enabled {
        if let Some(session) = active.as_mut() {
            session.off = off;
            session.auto_restore = auto_restore;
            return Ok((
                ConsoleModeStatus {
                    enabled: true,
                    hidden_count: session.hidden_count,
                    quit_requested_count: session.quit_requested_count,
                    ..Default::default()
                },
                false,
            ));
        }
        let child = Command::new("/usr/bin/caffeinate")
            .args(["-d", "-i", "-w", &std::process::id().to_string()])
            .spawn()
            .map_err(|e| e.to_string())?;
        let summary = workspace::apply_console_on(&rules, &extra_protected);
        *active = Some(Awake {
            child,
            off,
            hidden_count: summary.hidden_count,
            quit_requested_count: summary.quit_requested_count,
            auto_restore,
            entered_fullscreen,
        });
        let shortcut_err = shortcut(&on).err();
        return Ok((
            ConsoleModeStatus {
                enabled: true,
                hidden_count: summary.hidden_count,
                quit_requested_count: summary.quit_requested_count,
                warning: summary.warning.or(shortcut_err),
                ..Default::default()
            },
            false,
        ));
    } else if let Some(mut session) = active.take() {
        let _ = session.child.kill();
        let _ = session.child.wait();
        let effective_auto = auto_restore || session.auto_restore;
        let restored = workspace::apply_console_off(effective_auto);
        let shortcut_err = shortcut(&session.off).err();
        return Ok((
            ConsoleModeStatus {
                enabled: false,
                restored_hidden_count: restored.restored_hidden_count,
                quit_apps_to_restore: restored.quit_apps_to_restore,
                warning: restored.warning.or(shortcut_err),
                ..Default::default()
            },
            session.entered_fullscreen,
        ));
    }
    Ok((
        ConsoleModeStatus {
            enabled: false,
            ..Default::default()
        },
        false,
    ))
}
pub fn exit() {
    let _ = change(
        false,
        String::new(),
        String::new(),
        vec![],
        false,
        vec![],
        false,
    );
}
#[tauri::command]
pub async fn console_mode(
    window: tauri::WebviewWindow,
    enabled: Option<bool>,
    on: Option<String>,
    off: Option<String>,
    rules: Option<Vec<WorkAppRule>>,
    auto_restore: Option<bool>,
    extra_protected: Option<Vec<String>>,
) -> Result<ConsoleModeStatus, String> {
    let entered_fullscreen = if enabled == Some(true) {
        let already = window.is_fullscreen().unwrap_or(false);
        if !already {
            let _ = window.set_fullscreen(true);
            true
        } else {
            false
        }
    } else {
        false
    };
    let (status, should_exit_fullscreen) = tauri::async_runtime::spawn_blocking(move || {
        if let Some(enabled) = enabled {
            return change(
                enabled,
                on.unwrap_or_default(),
                off.unwrap_or_default(),
                rules.unwrap_or_default(),
                auto_restore.unwrap_or(false),
                extra_protected.unwrap_or_default(),
                entered_fullscreen,
            );
        }
        let mut guard = CONSOLE.lock().unwrap();
        if let Some(s) = guard.as_mut() {
            if s.child.try_wait().ok().flatten().is_some() {
                *guard = None
            }
        }
        Ok((
            match guard.as_ref() {
                Some(s) => ConsoleModeStatus {
                    enabled: true,
                    hidden_count: s.hidden_count,
                    quit_requested_count: s.quit_requested_count,
                    ..Default::default()
                },
                None => ConsoleModeStatus::default(),
            },
            false,
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    if should_exit_fullscreen && window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
    }
    Ok(status)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_threshold() {
        assert!(low_available("System-wide memory free percentage: 19%"));
        assert!(!low_available("System-wide memory free percentage: 20%"));
        assert!(!low_available("Pages free: 3%"));
    }
    #[test]
    fn battery() {
        let mut buf = Vec::new();
        plist::to_writer_xml(&mut buf,&json!([{"Product":"Magic Mouse","BatteryPercent":52},{"Product":"DualSense Wireless Controller","BatteryPercent":76},{"Product":"Xbox Controller","BatteryPercent":180}])).unwrap();
        let rows = parse_hid(&buf);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["battery"], 76);
        assert!(rows[1]["battery"].is_null());
        assert!(parse_hid(b"bad").is_empty())
    }
    #[test]
    #[ignore = "macOS device integration"]
    fn mac_services() {
        let rows = devices(None).unwrap();
        assert!(rows.iter().any(|d| d["active"] == true));
        println!("{} audio outputs", rows.len());
        change(
            true,
            String::new(),
            String::new(),
            vec![],
            false,
            vec![],
            false,
        )
        .unwrap();
        let pid = CONSOLE
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .child
            .id()
            .to_string();
        std::thread::sleep(std::time::Duration::from_millis(180));
        let exists = || {
            Command::new("/bin/ps")
                .args(["-p", &pid])
                .output()
                .unwrap()
                .status
                .success()
        };
        let started = exists();
        exit();
        assert!(started && !exists())
    }
}
