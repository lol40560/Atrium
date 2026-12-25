use crate::{
    compat::hardware::{self, HardwareProfile},
    credentials,
    crossover::locator,
    emulators,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, sync::LazyLock};
use tauri::State;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentStatus {
    pub hardware: HardwareProfile,
    pub crossover_installed: bool,
    pub crossover_version: Option<String>,
    pub bottle_count: usize,
    pub iina_installed: bool,
    pub spotify_installed: bool,
    pub detected_emulators: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCounts {
    pub crossover_games: Option<usize>,
    pub native_games: Option<usize>,
    pub roms: Option<usize>,
    pub movies: Option<usize>,
    pub console_mode: Option<bool>,
    pub offline_mode: Option<bool>,
    pub mock_mode: Option<bool>,
}

fn check_iina(custom_iina: &str) -> bool {
    let paths = if custom_iina.trim().is_empty() {
        vec![
            PathBuf::from("/Applications/IINA.app/Contents/MacOS/iina-cli"),
            locator::home().join("Applications/IINA.app/Contents/MacOS/iina-cli"),
        ]
    } else {
        vec![locator::expand(custom_iina.trim())]
    };
    paths.into_iter().any(|p| {
        p.is_absolute()
            && p.file_name().is_some_and(|v| v == "iina-cli")
            && p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

fn check_spotify() -> bool {
    PathBuf::from("/Applications/Spotify.app").is_dir()
        || locator::home().join("Applications/Spotify.app").is_dir()
}

fn count_bottles() -> usize {
    fs::read_dir(locator::root())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            locator::bottle(&name).is_ok()
        })
        .count()
}

fn collect_env(custom_crossover: &str, custom_iina: &str) -> EnvironmentStatus {
    let hardware = hardware::detect(custom_crossover);
    let crossover_installed = locator::locate(custom_crossover).is_ok();
    let crossover_version = hardware.crossover_version.clone();
    let bottle_count = if crossover_installed {
        count_bottles()
    } else {
        0
    };
    let iina_installed = check_iina(custom_iina);
    let spotify_installed = check_spotify();
    let detected_emulators = emulators::presets::builtin_presets()
        .into_iter()
        .filter(|p| p.detected_path.is_some())
        .map(|p| p.name)
        .collect();

    EnvironmentStatus {
        hardware,
        crossover_installed,
        crossover_version,
        bottle_count,
        iina_installed,
        spotify_installed,
        detected_emulators,
    }
}

#[tauri::command]
pub async fn environment_check(
    custom_crossover: Option<String>,
    custom_iina: Option<String>,
) -> EnvironmentStatus {
    let cx = custom_crossover.unwrap_or_default();
    let iina = custom_iina.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || collect_env(&cx, &iina))
        .await
        .unwrap_or_else(|_| collect_env("", ""))
}

static USERS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/Users/[^/\s]+").unwrap());
static BEARER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)bearer\s+[A-Za-z0-9._\-]+").unwrap());
static KEY_PARAM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(api[_-]?key|token)\s*[:=]\s*[^\s,;]+").unwrap());

pub fn redact_sensitive(input: &str, home_dir: &str) -> String {
    let mut out = if !home_dir.is_empty() {
        input.replace(home_dir, "~")
    } else {
        input.to_owned()
    };
    out = USERS_RE.replace_all(&out, "/Users/<redacted>").into_owned();
    out = BEARER_RE.replace_all(&out, "Bearer <redacted>").into_owned();
    out = KEY_PARAM_RE.replace_all(&out, "$1=<redacted>").into_owned();
    out
}

pub fn format_diagnostic_markdown(
    env: &EnvironmentStatus,
    crossover_games: usize,
    native_games: usize,
    roms: usize,
    movies: usize,
    sgdb_key_set: bool,
    tmdb_key_set: bool,
    subs_key_set: bool,
    console_mode: bool,
    offline_mode: bool,
    mock_mode: bool,
) -> String {
    let yn = |b: bool| if b { "Yes" } else { "No" };
    let emus = if env.detected_emulators.is_empty() {
        "None".to_owned()
    } else {
        env.detected_emulators.join(", ")
    };
    let cx_label = if env.crossover_installed {
        match &env.crossover_version {
            Some(v) => format!("Yes (v{v}, {} bottles)", env.bottle_count),
            None => format!("Yes ({} bottles)", env.bottle_count),
        }
    } else {
        "No".to_owned()
    };

    format!(
        "### Atrium Diagnostic Report\n\
        - **Atrium:** v{}\n\
        - **macOS:** {}\n\
        - **Hardware:** {} ({}, {} cores)\n\
        - **Tools:** CrossOver: {cx_label} | IINA: {} | Spotify: {} | Emulators: {emus}\n\
        - **Library:** {} CrossOver · {} macOS Native · {} ROMs · {} Movies\n\
        - **API Keys Configured:** SteamGridDB: {} | TMDB: {} | OpenSubtitles: {}\n\
        - **Flags:** Console Mode: {} | Offline: {} | Mock Library: {}\n",
        env!("CARGO_PKG_VERSION"),
        env.hardware.macos_version,
        env.hardware.summary,
        env.hardware.model_name,
        env.hardware
            .gpu_cores
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".into()),
        yn(env.iina_installed),
        yn(env.spotify_installed),
        crossover_games,
        native_games,
        roms,
        movies,
        yn(sgdb_key_set),
        yn(tmdb_key_set),
        yn(subs_key_set),
        yn(console_mode),
        yn(offline_mode),
        yn(mock_mode),
    )
}

#[tauri::command]
pub async fn diagnostic_report(
    state: State<'_, crate::Runtime>,
    custom_crossover: Option<String>,
    custom_iina: Option<String>,
    counts: Option<DiagnosticCounts>,
) -> Result<String, String> {
    let lib_snapshot = state.library.lock().unwrap().clone();
    let cx_custom = custom_crossover.unwrap_or_default();
    let iina_custom = custom_iina.unwrap_or_default();
    let c = counts.unwrap_or_default();

    let (cx_lib, mac_lib, rom_lib) = lib_snapshot.iter().fold((0, 0, 0), |(cx, mac, rom), item| {
        match item["kind"].as_str() {
            Some("crossover_steam") => (cx + 1, mac, rom),
            Some("macos_native") => (cx, mac + 1, rom),
            Some("emulator_rom") => (cx, mac, rom + 1),
            _ => (cx, mac, rom),
        }
    });

    tauri::async_runtime::spawn_blocking(move || {
        let env = collect_env(&cx_custom, &iina_custom);
        let sgdb_set = credentials::key("SteamGridDB").is_ok_and(|k| !k.is_empty());
        let tmdb_set = credentials::key("TMDB").is_ok_and(|k| !k.is_empty());
        let subs_set = credentials::key("OpenSubtitles").is_ok_and(|k| !k.is_empty());
        let raw = format_diagnostic_markdown(
            &env,
            c.crossover_games.unwrap_or(cx_lib),
            c.native_games.unwrap_or(mac_lib),
            c.roms.unwrap_or(rom_lib),
            c.movies.unwrap_or(0),
            sgdb_set,
            tmdb_set,
            subs_set,
            c.console_mode.unwrap_or(false),
            c.offline_mode.unwrap_or(false),
            c.mock_mode.unwrap_or(false),
        );
        let home_str = locator::home().to_string_lossy().into_owned();
        redact_sensitive(&raw, &home_str)
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_home_paths_and_tokens() {
        let raw = "Path: /Users/alice/Movies/Film.mkv and /Users/bob/Apps Bearer secret123 api_key=abc999";
        let clean = redact_sensitive(raw, "/Users/alice");
        assert!(!clean.contains("alice"));
        assert!(!clean.contains("bob"));
        assert!(!clean.contains("secret123"));
        assert!(!clean.contains("abc999"));
        assert!(clean.contains("~/Movies/Film.mkv"));
        assert!(clean.contains("/Users/<redacted>/Apps"));
        assert!(clean.contains("Bearer <redacted>"));
        assert!(clean.contains("api_key=<redacted>"));
    }

    #[test]
    fn diagnostic_markdown_contains_no_key_values() {
        let env = EnvironmentStatus {
            hardware: HardwareProfile {
                chip_name: "Apple M3".into(),
                gpu_cores: Some(10),
                gpu_tier: "base".into(),
                memory_gb: 16,
                memory_tier: "16gb".into(),
                model_name: "MacBook Air".into(),
                fanless: true,
                macos_version: "15.2".into(),
                crossover_version: Some("25.0".into()),
                summary: "Apple M3 · 16GB · Fanless".into(),
            },
            crossover_installed: true,
            crossover_version: Some("25.0".into()),
            bottle_count: 1,
            iina_installed: true,
            spotify_installed: false,
            detected_emulators: vec!["Dolphin".into()],
        };
        let md = format_diagnostic_markdown(&env, 3, 2, 5, 4, true, false, false, false, false, false);
        assert!(md.contains("Atrium Diagnostic Report"));
        assert!(md.contains("Apple M3 · 16GB · Fanless"));
        assert!(md.contains("SteamGridDB: Yes"));
        assert!(md.contains("TMDB: No"));
    }
}
