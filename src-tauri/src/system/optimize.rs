use crate::crossover::locator::{bottle, home, root};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<u32>,
    pub is_retina: bool,
    pub label: String,
    pub recommended_width: u32,
    pub recommended_height: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSummary {
    pub artwork_bytes: u64,
    pub metadata_bytes: u64,
    pub steam_cache_bytes: u64,
    pub total_bytes: u64,
}

static DISPLAY_CACHE: Mutex<Option<(Instant, Option<DisplayInfo>)>> = Mutex::new(None);
static RES_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{3,5})\s*x\s*(\d{3,5})").unwrap());
static HZ_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@\s*(\d+(?:\.\d+)?)\s*Hz").unwrap());

pub fn parse_low_power_mode(pmset_out: &str) -> bool {
    pmset_out.lines().any(|line| {
        let lower = line.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("lowpowermode") {
            rest.split_whitespace().next() == Some("1")
        } else {
            false
        }
    })
}

#[tauri::command]
pub async fn low_power_mode() -> bool {
    let cmd = tokio::process::Command::new("/usr/bin/pmset")
        .arg("-g")
        .output();
    match tokio::time::timeout(Duration::from_secs(2), cmd).await {
        Ok(Ok(out)) if out.status.success() => {
            parse_low_power_mode(&String::from_utf8_lossy(&out.stdout))
        }
        _ => false,
    }
}

fn nearest_recommended(width: u32, height: u32, is_retina: bool) -> (u32, u32) {
    if !is_retina && width >= 640 && height >= 480 {
        return (width.min(3840), height.min(2160));
    }
    let ratio = (width as f64) / (height.max(1) as f64);
    let tall = ratio < 1.65; // MacBook 16:10 / 3:2 displays
    if width >= 3600 {
        if tall { (2560, 1600) } else { (2560, 1440) }
    } else if width >= 2500 {
        if tall { (1920, 1200) } else { (1920, 1080) }
    } else if width >= 1800 {
        if tall { (1920, 1200) } else { (1920, 1080) }
    } else {
        (1280, 720)
    }
}

pub fn parse_display_info(profiler_out: &str) -> Option<DisplayInfo> {
    let mut main_block = String::new();
    let mut capturing = false;
    let mut first_res: Option<(u32, u32)> = None;
    let mut first_ui: Option<(u32, u32)> = None;
    let mut first_hz: Option<u32> = None;
    let mut first_retina = false;

    let parse_block = |block: &str| -> Option<DisplayInfo> {
        let mut res: Option<(u32, u32)> = None;
        let mut ui: Option<(u32, u32)> = None;
        let mut hz: Option<u32> = None;
        let mut retina = false;
        for line in block.lines() {
            let t = line.trim();
            if t.starts_with("Resolution:") {
                if let Some(c) = RES_RE.captures(t) {
                    if let (Ok(w), Ok(h)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                        res = Some((w, h));
                    }
                }
                if t.to_ascii_lowercase().contains("retina") {
                    retina = true;
                }
                if let Some(hc) = HZ_RE.captures(t) {
                    if let Ok(v) = hc[1].parse::<f64>() {
                        hz = Some(v.round() as u32);
                    }
                }
            } else if t.starts_with("UI Looks like:") {
                if let Some(c) = RES_RE.captures(t) {
                    if let (Ok(w), Ok(h)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                        ui = Some((w, h));
                    }
                }
                if let Some(hc) = HZ_RE.captures(t) {
                    if let Ok(v) = hc[1].parse::<f64>() {
                        hz = Some(v.round() as u32);
                    }
                }
            }
        }
        let (w, h) = res.or(ui)?;
        let (rec_w, rec_h) = nearest_recommended(w, h, retina);
        let mut label = format!("{w}×{h}");
        if retina {
            label.push_str(" Retina");
        }
        if let Some(r) = hz {
            label.push_str(&format!(" · {r}Hz"));
        }
        Some(DisplayInfo {
            width: w,
            height: h,
            refresh_hz: hz,
            is_retina: retina,
            label,
            recommended_width: rec_w,
            recommended_height: rec_h,
        })
    };

    for line in profiler_out.lines() {
        let t = line.trim();
        if t.starts_with("Resolution:") && first_res.is_none() {
            if let Some(c) = RES_RE.captures(t) {
                if let (Ok(w), Ok(h)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                    first_res = Some((w, h));
                }
            }
            if t.to_ascii_lowercase().contains("retina") {
                first_retina = true;
            }
            if let Some(hc) = HZ_RE.captures(t) {
                if let Ok(v) = hc[1].parse::<f64>() {
                    first_hz = Some(v.round() as u32);
                }
            }
        } else if t.starts_with("UI Looks like:") && first_ui.is_none() {
            if let Some(c) = RES_RE.captures(t) {
                if let (Ok(w), Ok(h)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                    first_ui = Some((w, h));
                }
            }
            if first_hz.is_none() {
                if let Some(hc) = HZ_RE.captures(t) {
                    if let Ok(v) = hc[1].parse::<f64>() {
                        first_hz = Some(v.round() as u32);
                    }
                }
            }
        }

        if t.ends_with(':') && !t.starts_with("Resolution:") && !t.starts_with("UI Looks like:") {
            if capturing && main_block.contains("Main Display: Yes") {
                if let Some(info) = parse_block(&main_block) {
                    return Some(info);
                }
            }
            if t.contains("Display") || line.starts_with("        ") {
                main_block.clear();
                capturing = true;
            }
        }
        if capturing {
            main_block.push_str(line);
            main_block.push('\n');
        }
    }
    if capturing && main_block.contains("Main Display: Yes") {
        if let Some(info) = parse_block(&main_block) {
            return Some(info);
        }
    }
    let (w, h) = first_res.or(first_ui)?;
    let (rec_w, rec_h) = nearest_recommended(w, h, first_retina);
    let mut label = format!("{w}×{h}");
    if first_retina {
        label.push_str(" Retina");
    }
    if let Some(r) = first_hz {
        label.push_str(&format!(" · {r}Hz"));
    }
    Some(DisplayInfo {
        width: w,
        height: h,
        refresh_hz: first_hz,
        is_retina: first_retina,
        label,
        recommended_width: rec_w,
        recommended_height: rec_h,
    })
}

#[tauri::command]
pub async fn display_info() -> Option<DisplayInfo> {
    if let Some((at, ref cached)) = *DISPLAY_CACHE.lock().unwrap() {
        if at.elapsed() < Duration::from_secs(30) {
            return cached.clone();
        }
    }
    let cmd = tokio::process::Command::new("/usr/sbin/system_profiler")
        .arg("SPDisplaysDataType")
        .output();
    let info = match tokio::time::timeout(Duration::from_secs(4), cmd).await {
        Ok(Ok(out)) if out.status.success() => {
            parse_display_info(&String::from_utf8_lossy(&out.stdout))
        }
        _ => None,
    };
    *DISPLAY_CACHE.lock().unwrap() = Some((Instant::now(), info.clone()));
    info
}

fn dir_size(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    if !path.is_dir() {
        return 0;
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

fn clear_dir_contents(path: &Path) -> u64 {
    if path.is_file() {
        let len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if fs::remove_file(path).is_ok() {
            return len;
        }
        return 0;
    }
    if !path.is_dir() {
        return 0;
    }
    let before = dir_size(path);
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
    let after = dir_size(path);
    before.saturating_sub(after)
}

fn cache_paths() -> (PathBuf, Vec<PathBuf>, Vec<PathBuf>) {
    let atrium_cache = home().join("Library/Caches/com.atrium.mac");
    let artwork = atrium_cache.join("artwork");
    let metadata = vec![
        atrium_cache.join("compat"),
        atrium_cache.join("movies"),
        atrium_cache.join("update_check.json"),
    ];
    let mut steam_caches = Vec::new();
    for entry in fs::read_dir(root()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Ok(b) = bottle(&name) {
            for base in ["Program Files (x86)/Steam", "Program Files/Steam", "Steam"] {
                let httpcache = b.join("drive_c").join(base).join("appcache/httpcache");
                if httpcache.is_dir() {
                    steam_caches.push(httpcache);
                }
            }
        }
    }
    (artwork, metadata, steam_caches)
}

#[tauri::command]
pub async fn storage_summary() -> StorageSummary {
    tauri::async_runtime::spawn_blocking(|| {
        let (artwork, metadata, steam_caches) = cache_paths();
        let artwork_bytes = dir_size(&artwork);
        let metadata_bytes = metadata.iter().map(|p| dir_size(p)).sum();
        let steam_cache_bytes = steam_caches.iter().map(|p| dir_size(p)).sum();
        StorageSummary {
            artwork_bytes,
            metadata_bytes,
            steam_cache_bytes,
            total_bytes: artwork_bytes + metadata_bytes + steam_cache_bytes,
        }
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn clear_caches(targets: Vec<String>) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (artwork, metadata, steam_caches) = cache_paths();
        let mut freed = 0u64;
        for target in targets {
            match target.as_str() {
                "artwork" => freed += clear_dir_contents(&artwork),
                "metadata" => {
                    for p in &metadata {
                        freed += clear_dir_contents(p);
                    }
                }
                "steam_cache" => {
                    for p in &steam_caches {
                        freed += clear_dir_contents(p);
                    }
                }
                _ => {}
            }
        }
        freed
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_low_power_mode() {
        assert!(parse_low_power_mode(
            "System-wide power settings:\nCurrently in use:\n lowpowermode         1\n"
        ));
        assert!(!parse_low_power_mode(
            "System-wide power settings:\nCurrently in use:\n lowpowermode         0\n"
        ));
        assert!(!parse_low_power_mode("Currently in use:\n sleep 1\n"));
    }

    #[test]
    fn parses_display_info_from_system_profiler() {
        let sample = r#"Graphics/Displays:
    Apple M3:
      Displays:
        Color LCD:
          Display Type: Built-in Liquid Retina Display
          Resolution: 2560 x 1664 Retina
          Main Display: Yes
          UI Looks like: 1470 x 956 @ 60.00Hz
"#;
        let info = parse_display_info(sample).unwrap();
        assert_eq!(info.width, 2560);
        assert_eq!(info.height, 1664);
        assert!(info.is_retina);
        assert_eq!(info.refresh_hz, Some(60));
        assert_eq!(info.recommended_width, 1920);
        assert_eq!(info.recommended_height, 1200);
        assert!(info.label.contains("Retina"));
    }

    #[test]
    fn measures_and_clears_cache_dir_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("cache");
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("a.bin"), vec![1u8; 100]).unwrap();
        fs::write(dir.join("nested/b.bin"), vec![2u8; 250]).unwrap();
        assert_eq!(dir_size(&dir), 350);
        let freed = clear_dir_contents(&dir);
        assert_eq!(freed, 350);
        assert!(dir.is_dir());
        assert_eq!(dir_size(&dir), 0);
    }
}
