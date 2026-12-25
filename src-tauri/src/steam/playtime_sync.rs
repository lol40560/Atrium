use super::vdf_parser;
use crate::crossover::locator::{bottle, home, root};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamPlaytimeEntry {
    pub playtime_seconds: u64,
    pub last_played: Option<u64>,
}

pub fn steamid64_to_account_id(steamid64: u64) -> Option<u32> {
    if steamid64 <= STEAM_ID64_BASE {
        return None;
    }
    u32::try_from(steamid64.saturating_sub(STEAM_ID64_BASE)).ok()
}

pub fn active_account_id(loginusers_vdf: &str) -> Option<u32> {
    let parsed = vdf_parser::parse(loginusers_vdf).ok()?;
    let users = parsed.get("users")?;
    let mut best_recent: Option<(u64, u32)> = None;
    let mut best_any: Option<(u64, u32)> = None;

    for (steam_id_str, val) in users.entries() {
        let Ok(steamid64) = steam_id_str.parse::<u64>() else {
            continue;
        };
        let Some(account_id) = steamid64_to_account_id(steamid64) else {
            continue;
        };
        let ts = val
            .field("Timestamp")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if val.field("MostRecent") == Some("1") {
            if best_recent.is_none_or(|(best_ts, _)| ts >= best_ts) {
                best_recent = Some((ts, account_id));
            }
        }
        if best_any.is_none_or(|(best_ts, _)| ts >= best_ts) {
            best_any = Some((ts, account_id));
        }
    }

    best_recent.or(best_any).map(|(_, id)| id)
}

pub fn parse_localconfig(localconfig_vdf: &str) -> HashMap<String, SteamPlaytimeEntry> {
    let mut out = HashMap::new();
    let Ok(parsed) = vdf_parser::parse(localconfig_vdf) else {
        return out;
    };
    let Some(apps) = parsed
        .get("UserLocalConfigStore")
        .and_then(|v| v.get("Software"))
        .and_then(|v| v.get("Valve"))
        .and_then(|v| v.get("Steam"))
        .and_then(|v| v.get("apps"))
    else {
        return out;
    };
    for (app_id, val) in apps.entries() {
        if app_id.parse::<u32>().is_err() {
            continue;
        }
        let mins = val
            .field("Playtime")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let last_played = val
            .field("LastPlayed")
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&t| t > 0);
        if mins > 0 || last_played.is_some() {
            out.insert(
                app_id.clone(),
                SteamPlaytimeEntry {
                    playtime_seconds: mins.saturating_mul(60),
                    last_played,
                },
            );
        }
    }
    out
}

pub fn find_localconfig(steam_root: &Path) -> Option<PathBuf> {
    let login_path = steam_root.join("config/loginusers.vdf");
    if let Ok(text) = fs::read_to_string(&login_path) {
        if let Some(account_id) = active_account_id(&text) {
            let candidate = steam_root
                .join("userdata")
                .join(account_id.to_string())
                .join("config/localconfig.vdf");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    // Fallback: most recently modified userdata/*/config/localconfig.vdf
    let userdata = steam_root.join("userdata");
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in fs::read_dir(userdata).into_iter().flatten().flatten() {
        let candidate = entry.path().join("config/localconfig.vdf");
        if !candidate.is_file() {
            continue;
        }
        let mtime = fs::metadata(&candidate)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(best_t, _)| mtime > *best_t) {
            best = Some((mtime, candidate));
        }
    }
    best.map(|(_, p)| p)
}

fn sync_from_steam_root(
    steam_root: &Path,
    prefix: &str,
    out: &mut HashMap<String, SteamPlaytimeEntry>,
) {
    let Some(cfg_path) = find_localconfig(steam_root) else {
        return;
    };
    let Ok(text) = fs::read_to_string(cfg_path) else {
        return;
    };
    for (app_id, entry) in parse_localconfig(&text) {
        let key = format!("{prefix}{app_id}");
        out.entry(key)
            .and_modify(|existing| {
                existing.playtime_seconds = existing.playtime_seconds.max(entry.playtime_seconds);
                existing.last_played = match (existing.last_played, entry.last_played) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
            })
            .or_insert(entry);
    }
}

pub fn sync_all_steam_playtime() -> HashMap<String, SteamPlaytimeEntry> {
    let mut entries = HashMap::new();

    // Native macOS Steam
    let native_root = home().join("Library/Application Support/Steam");
    sync_from_steam_root(&native_root, "mac:steam:", &mut entries);

    // CrossOver bottles
    for entry in fs::read_dir(root()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Ok(b) = bottle(&name) {
            let prefix = format!("cx:{name}:");
            for base in ["Program Files (x86)/Steam", "Program Files/Steam", "Steam"] {
                sync_from_steam_root(&b.join("drive_c").join(base), &prefix, &mut entries);
            }
        }
    }

    if !entries.is_empty() {
        crate::storage::playtime::merge_steam_sync(&entries);
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_steamid64_to_account_id32() {
        assert_eq!(steamid64_to_account_id(76_561_198_060_265_728), Some(100_000_000));
        assert_eq!(steamid64_to_account_id(STEAM_ID64_BASE), None);
        assert_eq!(steamid64_to_account_id(12345), None);
    }

    #[test]
    fn selects_most_recent_or_latest_timestamp_user() {
        let vdf = r#"
        "users"
        {
            "76561197960265828"
            {
                "AccountName" "older"
                "MostRecent" "0"
                "Timestamp" "1700000500"
            }
            "76561197960265928"
            {
                "AccountName" "active"
                "MostRecent" "1"
                "Timestamp" "1700000100"
            }
        }"#;
        assert_eq!(active_account_id(vdf), Some(200));

        let fallback_vdf = r#"
        "USERS"
        {
            "76561197960265828"
            {
                "mostrecent" "0"
                "timestamp" "1700000900"
            }
            "76561197960265928"
            {
                "mostrecent" "0"
                "timestamp" "1700000200"
            }
        }"#;
        assert_eq!(active_account_id(fallback_vdf), Some(100));
    }

    #[test]
    fn parses_localconfig_case_insensitively() {
        let vdf = r#"
        "userlocalconfigstore"
        {
            "software"
            {
                "VALVE"
                {
                    "steam"
                    {
                        "Apps"
                        {
                            "1245620"
                            {
                                "lastplayed" "1712345678"
                                "playtime" "125"
                            }
                            "1091500"
                            {
                                "Playtime" "0"
                                "LastPlayed" "1712000000"
                            }
                            "notanid"
                            {
                                "Playtime" "999"
                            }
                        }
                    }
                }
            }
        }"#;
        let map = parse_localconfig(vdf);
        assert_eq!(map.len(), 2);
        assert_eq!(
            map["1245620"],
            SteamPlaytimeEntry {
                playtime_seconds: 125 * 60,
                last_played: Some(1_712_345_678),
            }
        );
        assert_eq!(
            map["1091500"],
            SteamPlaytimeEntry {
                playtime_seconds: 0,
                last_played: Some(1_712_000_000),
            }
        );
    }

    #[test]
    fn find_localconfig_uses_loginusers_and_falls_back() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = tmp.path();
        let cfg_dir = steam.join("config");
        let u1 = steam.join("userdata/100/config");
        let u2 = steam.join("userdata/200/config");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::create_dir_all(&u1).unwrap();
        fs::create_dir_all(&u2).unwrap();
        let lc1 = u1.join("localconfig.vdf");
        let lc2 = u2.join("localconfig.vdf");
        fs::write(&lc1, "").unwrap();
        fs::write(&lc2, "").unwrap();

        fs::write(
            cfg_dir.join("loginusers.vdf"),
            r#"users { "76561197960265828" { MostRecent "1" Timestamp "10" } }"#,
        )
        .unwrap();
        assert_eq!(find_localconfig(steam), Some(lc1.clone()));

        // Remove loginusers to exercise fallback
        fs::remove_file(cfg_dir.join("loginusers.vdf")).unwrap();
        assert!(find_localconfig(steam).is_some());
    }
}
