use std::time::Duration;
use tauri::Manager;

fn escape_applescript(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

fn is_protected_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "atrium" | "finder" | "steam" | "steam_osx" | "dock" | "system events"
    )
}

pub fn build_fullscreen_space_script(pid: Option<u32>, app_name: Option<&str>) -> String {
    let safe_name = app_name
        .filter(|n| !is_protected_name(n))
        .map(escape_applescript);
    let lookup = match (pid, safe_name.as_deref()) {
        (Some(p), Some(n)) => format!(
            "set targetProc to missing value\n\
             try\n\
               set targetProc to first application process whose unix id is {p}\n\
             end try\n\
             if targetProc is missing value then\n\
               try\n\
                 set targetProc to first application process whose name is \"{n}\"\n\
               end try\n\
             end if"
        ),
        (Some(p), None) => format!(
            "set targetProc to missing value\n\
             try\n\
               set targetProc to first application process whose unix id is {p}\n\
             end try"
        ),
        (None, Some(n)) => format!(
            "set targetProc to missing value\n\
             try\n\
               set targetProc to first application process whose name is \"{n}\"\n\
             end try"
        ),
        (None, None) => return "return \"NO_TARGET\"".into(),
    };

    format!(
        "tell application \"System Events\"\n\
           {lookup}\n\
           if targetProc is missing value then return \"NOT_FOUND\"\n\
           if (name of targetProc) is in {{\"Atrium\", \"Finder\", \"Steam\", \"steam_osx\"}} then return \"SKIPPED\"\n\
           set frontmost of targetProc to true\n\
           if (count of windows of targetProc) is 0 then return \"NO_WINDOW\"\n\
           set w to window 1 of targetProc\n\
           try\n\
             set sz to size of w\n\
             if (item 1 of sz) < 400 or (item 2 of sz) < 300 then return \"SPLASH_WINDOW\"\n\
           end try\n\
           try\n\
             if (value of attribute \"AXFullScreen\" of w) is true then return \"ALREADY_FULLSCREEN\"\n\
           end try\n\
           try\n\
             set value of attribute \"AXFullScreen\" of w to true\n\
             return \"PROMOTED\"\n\
           on error\n\
             return \"FULLSCREEN_UNSUPPORTED\"\n\
           end try\n\
         end tell"
    )
}

pub fn promote_to_dedicated_space(pid: Option<u32>, app_name: Option<String>) {
    let script = build_fullscreen_space_script(pid, app_name.as_deref());
    if script.contains("NO_TARGET") {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1800)).await;
        for attempt in 0..3 {
            let out = tokio::process::Command::new("/usr/bin/osascript")
                .args(["-e", &script])
                .output()
                .await;
            if let Ok(o) = out {
                let text = String::from_utf8_lossy(&o.stdout);
                let trimmed = text.trim();
                if matches!(trimmed, "PROMOTED" | "ALREADY_FULLSCREEN" | "SKIPPED") {
                    break;
                }
            }
            if attempt < 2 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    });
}

pub fn return_to_atrium(app: &tauri::AppHandle, restore_fullscreen: bool) {
    if let Some(window) = app.get_webview_window("main") {
        if restore_fullscreen && !window.is_fullscreen().unwrap_or(false) {
            let _ = window.set_fullscreen(true);
        }
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_fullscreen_script_with_pid_and_splash_guard() {
        let s = build_fullscreen_space_script(Some(4242), Some("Hogwarts \"Legacy\""));
        assert!(s.contains("unix id is 4242"));
        assert!(s.contains(r#"name is "Hogwarts \"Legacy\"""#));
        assert!(s.contains("AXFullScreen"));
        assert!(s.contains("(item 1 of sz) < 400"));
        assert!(s.contains("ALREADY_FULLSCREEN"));
        assert!(s.contains("PROMOTED"));
    }

    #[test]
    fn skips_protected_process_names() {
        assert_eq!(build_fullscreen_space_script(None, Some("Atrium")), "return \"NO_TARGET\"");
        assert_eq!(build_fullscreen_space_script(None, Some("Finder")), "return \"NO_TARGET\"");
        assert_eq!(build_fullscreen_space_script(None, Some("Steam")), "return \"NO_TARGET\"");
    }
}
