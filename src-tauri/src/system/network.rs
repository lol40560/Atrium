use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const CACHE_TTL: Duration = Duration::from_secs(12);
static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

pub fn parse_scutil_reachable(stdout: &str) -> bool {
    let lower = stdout.to_ascii_lowercase();
    !lower.contains("not reachable") && lower.contains("reachable")
}

#[tauri::command]
pub async fn network_online(force: Option<bool>) -> bool {
    if !force.unwrap_or(false) {
        if let Some((at, online)) = *CACHE.lock().unwrap() {
            if at.elapsed() < CACHE_TTL {
                return online;
            }
        }
    }
    let cmd = tokio::process::Command::new("/usr/sbin/scutil")
        .args(["-r", "1.1.1.1"])
        .output();
    let online = match tokio::time::timeout(Duration::from_secs(2), cmd).await {
        Ok(Ok(out)) if out.status.success() => {
            parse_scutil_reachable(&String::from_utf8_lossy(&out.stdout))
        }
        _ => true,
    };
    *CACHE.lock().unwrap() = Some((Instant::now(), online));
    online
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scutil_output() {
        assert!(parse_scutil_reachable("Reachable\n"));
        assert!(parse_scutil_reachable("Reachable,Transient Connection\n"));
        assert!(!parse_scutil_reachable("Not Reachable\n"));
        assert!(!parse_scutil_reachable(""));
    }
}
