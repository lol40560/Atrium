use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    process::Command,
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserVerdict {
    pub rating: String, // "great" | "playable" | "issues"
    pub note: Option<String>,
    pub verified_setup_summary: Option<String>,
    pub updated_at_unix: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerdictStore {
    #[serde(default)]
    verdicts: HashMap<String, UserVerdict>,
    #[serde(default)]
    thermal_throttled: HashMap<String, u64>,
}

fn file_path() -> PathBuf {
    crate::storage::root().join("compat_verdicts.json")
}

fn load() -> VerdictStore {
    fs::read(file_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

static STORE: LazyLock<Mutex<VerdictStore>> = LazyLock::new(|| Mutex::new(load()));

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn get_verdict(item_id: &str) -> Option<UserVerdict> {
    STORE.lock().unwrap().verdicts.get(item_id).cloned()
}

pub fn last_throttled_unix(item_id: &str) -> Option<u64> {
    STORE
        .lock()
        .unwrap()
        .thermal_throttled
        .get(item_id)
        .copied()
}

pub fn set_verdict(
    item_id: String,
    rating: String,
    note: Option<String>,
    verified_setup_summary: Option<String>,
) -> Result<UserVerdict, String> {
    if !matches!(rating.as_str(), "great" | "playable" | "issues") {
        return Err("Invalid rating".into());
    }
    let verdict = UserVerdict {
        rating,
        note: note.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
        verified_setup_summary: verified_setup_summary
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        updated_at_unix: now_unix(),
    };
    let mut store = STORE.lock().unwrap();
    store.verdicts.insert(item_id, verdict.clone());
    crate::storage::write(&file_path(), &*store).map_err(|e| e.to_string())?;
    Ok(verdict)
}

pub fn parse_pmset_therm(output: &str) -> bool {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("CPU_Speed_Limit") {
            let digits: String = rest
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect();
            if let Ok(limit) = digits.parse::<u32>() {
                if limit > 0 && limit < 95 {
                    return true;
                }
            }
        }
    }
    false
}

pub fn record_session_thermal_if_needed(item_id: String) {
    let Ok(out) = Command::new("/usr/bin/pmset")
        .args(["-g", "therm"])
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if parse_pmset_therm(&text) {
        let mut store = STORE.lock().unwrap();
        store.thermal_throttled.insert(item_id, now_unix());
        let _ = crate::storage::write(&file_path(), &*store);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pmset_therm_output() {
        assert!(!parse_pmset_therm("CPU_Scheduler_Limit\t= 100\nCPU_Available_CPUs\t= 10\nCPU_Speed_Limit\t= 100\n"));
        assert!(parse_pmset_therm("CPU_Speed_Limit\t= 82\n"));
        assert!(!parse_pmset_therm("No thermal warning level has been recorded\n"));
    }
}
