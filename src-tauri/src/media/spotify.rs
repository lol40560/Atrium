use serde_json::{json, Value};
use tokio::process::Command;

fn spotify_uri(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let path = if let Some(rest) = raw.strip_prefix("spotify:") {
        rest.replace(':', "/")
    } else {
        let u = tauri::Url::parse(raw).ok()?;
        if u.scheme() != "https"
            || u.host_str() != Some("open.spotify.com")
            || !u.username().is_empty()
            || u.password().is_some()
        {
            return None;
        }
        u.path().trim_start_matches('/').into()
    };
    let mut parts = path.trim_end_matches('/').split('/');
    let mut kind = parts.next()?;
    if kind.starts_with("intl-") {
        kind = parts.next()?
    }
    let id = parts.next()?;
    (matches!(
        kind,
        "playlist" | "album" | "track" | "artist" | "show" | "episode" | "audiobook"
    ) && parts.next().is_none()
        && (1..=64).contains(&id.len())
        && id.bytes().all(|c| c.is_ascii_alphanumeric()))
    .then(|| format!("spotify:{kind}:{id}"))
}
async fn running() -> bool {
    Command::new("/usr/bin/pgrep")
        .args(["-x", "Spotify"])
        .output()
        .await
        .is_ok_and(|x| x.status.success())
}
fn check_status(status: i32) -> Result<(), String> {
    match status {
        0 => Ok(()),
        -1744 => Err("SPOTIFY_CONSENT".into()),
        -1743 => Err("SPOTIFY_DENIED".into()),
        -600 => Err("Open Spotify and try again.".into()),
        _ => Err(format!("Could not check Spotify access (macOS {status}).")),
    }
}

async fn access(ask: bool) -> Result<(), String> {
    // The consent dialog can wait indefinitely. Never block the AppKit thread.
    tauri::async_runtime::spawn_blocking(move || {
        use objc2_core_services::{
            typeApplicationBundleID, typeWildCard, AECreateDesc, AEDesc,
            AEDeterminePermissionToAutomateTarget, AEDisposeDesc,
        };
        let id = b"com.spotify.client";
        let mut target = std::mem::MaybeUninit::<AEDesc>::uninit();
        // SAFETY: AECreateDesc copies exactly id.len() bytes. Only use the initialized
        // descriptor after success and dispose it once before returning any status.
        unsafe {
            let result = AECreateDesc(
                typeApplicationBundleID,
                id.as_ptr().cast(),
                id.len() as _,
                target.as_mut_ptr(),
            );
            check_status(result.into())?;
            let status = AEDeterminePermissionToAutomateTarget(
                target.as_ptr(),
                typeWildCard,
                typeWildCard,
                ask,
            );
            AEDisposeDesc(target.as_mut_ptr());
            check_status(status)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn request_spotify_access() -> Result<(), String> {
    if !running().await {
        let opened = Command::new("/usr/bin/open")
            .args(["-g", "-b", "com.spotify.client"])
            .status()
            .await;
        if !opened.is_ok_and(|s| s.success()) {
            return Err("Install Spotify.app to continue.".into());
        }
        for _ in 0..30 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            if running().await {
                break;
            }
        }
    }
    access(true).await
}

async fn script(code: &str) -> Result<String, String> {
    let command=format!("with timeout of 4 seconds\ntell application id \"com.spotify.client\"\n{code}\nend tell\nend timeout");
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &command])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        for code in [-1743, -1744, -600] {
            if error.contains(&format!("({code})")) {
                return check_status(code).map(|_| String::new());
            }
        }
        return Err(format!(
            "Spotify did not respond correctly. {}",
            error.trim().chars().take(240).collect::<String>()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim_end_matches('\n')
        .into())
}
#[tauri::command]
pub async fn get_spotify_state() -> Result<Value, String> {
    if !running().await {
        return Ok(parse_track(None));
    }
    access(false).await?;
    let data = script(include_str!("track.applescript")).await?;
    Ok(parse_track(Some(&data)))
}
fn parse_track(data: Option<&str>) -> Value {
    let mut state = json!({
        "isRunning":data.is_some(),"isPlaying":false,"trackName":"","artist":"","album":"",
        "artworkUrl":"","positionSecs":0,"durationSecs":0,"volume":0
    });
    let Some(data) = data else { return state };
    let parts: Vec<_> = data.splitn(8, '\x1f').collect();
    state["volume"] = json!(parts[0].parse::<u32>().unwrap_or_default());
    if let [_, playing, pos, dur, art, artist, album, name] = parts.as_slice() {
        state["isPlaying"] = json!(*playing == "true");
        state["positionSecs"] = json!(pos.parse::<u32>().unwrap_or_default());
        state["durationSecs"] = json!(dur.parse::<u64>().unwrap_or_default() / 1000);
        state["artworkUrl"] = json!(art);
        state["trackName"] = json!(name);
        state["artist"] = json!(artist);
        state["album"] = json!(album);
    }
    state
}
#[tauri::command]
pub async fn spotify_control(
    action: String,
    value: Option<f64>,
    uri: Option<String>,
) -> Result<(), String> {
    let number = |max: f64| {
        value
            .filter(|v| (0.0..=max).contains(v))
            .map(|v| v.round() as u32)
            .ok_or("Invalid range")
    };
    let code =
        match action.as_str() {
            "automation_settings" => return Command::new("/usr/bin/open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Automation")
                .status()
                .await
                .ok()
                .filter(|s| s.success())
                .map(|_| ())
                .ok_or("Open Privacy & Security → Automation in System Settings.".into()),
            "open_app" | "open_uri" => {
                let mut cmd = Command::new("/usr/bin/open");
                cmd.args(["-b", "com.spotify.client"]);
                if action == "open_uri" {
                    cmd.arg(spotify_uri(&uri.unwrap_or_default()).ok_or("Invalid Spotify link")?);
                }
                return if cmd.status().await.is_ok_and(|x| x.success()) {
                    Ok(())
                } else {
                    Err("Install Spotify.app to continue.".into())
                };
            }
            "next" => "next track".into(),
            "previous" => "previous track".into(),
            "play_pause" => "playpause".into(),
            "seek" => format!("set player position to {}", number(86400.)?),
            "set_volume" => format!("set sound volume to {}", number(100.)?),
            _ => return Err("Unknown Spotify control".into()),
        };
    if !running().await {
        return Err("Spotify is closed.".into());
    }
    script(&code).await.map(|_| ())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automation_status() {
        assert!(check_status(0).is_ok());
        assert_eq!(check_status(-1744).unwrap_err(), "SPOTIFY_CONSENT");
        assert_eq!(check_status(-1743).unwrap_err(), "SPOTIFY_DENIED");
        assert!(check_status(-600).unwrap_err().contains("Open Spotify"));
        assert!(check_status(-1712).unwrap_err().contains("-1712"));
    }
    #[test]
    fn track_states() {
        assert_eq!(parse_track(None)["isRunning"], false);
        let idle = parse_track(Some("56"));
        assert_eq!(idle["isRunning"], true);
        assert_eq!(idle["volume"], 56);
        let track = parse_track(Some(
            "48\x1ftrue\x1f52\x1f192012\x1furl\x1fartist\x1falbum\x1f星空",
        ));
        assert_eq!(track["trackName"], "星空");
        assert_eq!(track["durationSecs"], 192);
        assert_eq!(track["positionSecs"], 52);
        assert_eq!(track["isPlaying"], true);
    }
    #[test]
    fn converts_links() {
        for link in [
            "spotify:playlist:abc123",
            "https://open.spotify.com/playlist/abc123?si=1",
            "https://open.spotify.com/intl-zh/playlist/abc123/",
        ] {
            assert_eq!(
                spotify_uri(link).as_deref(),
                Some("spotify:playlist:abc123")
            )
        }
        for bad in [
            "https://open.spotify.com.evil/track/a",
            "spotify:playlist:abc;quit",
            "spotify:playlist:",
            "spotify:other:1",
            "http://open.spotify.com/track/a",
        ] {
            assert!(spotify_uri(bad).is_none())
        }
    }
}
