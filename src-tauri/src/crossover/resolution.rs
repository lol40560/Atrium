use super::locator::bin;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use walkdir::WalkDir;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionConfig {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub window_mode: Option<String>, // "default" | "fullscreen" | "borderless" | "windowed"
    pub extra_args: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEngine {
    Unreal,
    Unity,
    Generic,
}

pub fn detect_game_engine(install_dir: &Path) -> GameEngine {
    if !install_dir.is_dir() {
        return GameEngine::Generic;
    }
    if install_dir.join("Engine/Binaries").is_dir()
        || install_dir.join("Engine/Content").is_dir()
    {
        return GameEngine::Unreal;
    }
    let mut is_unity = false;
    for entry in WalkDir::new(install_dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if entry.file_type().is_file()
            && (name.ends_with("-win64-shipping.exe") || name.ends_with(".pak"))
        {
            return GameEngine::Unreal;
        }
        if name == "unityplayer.dll" || (entry.file_type().is_dir() && name.ends_with("_data")) {
            is_unity = true;
        }
    }
    if is_unity {
        GameEngine::Unity
    } else {
        GameEngine::Generic
    }
}

fn tokenize_args(raw: &str) -> Result<Vec<String>, String> {
    if raw.contains('\0') {
        return Err("Launch arguments cannot contain NUL characters.".into());
    }
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => {
                    if let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '\\') {
                            cur.push(chars.next().unwrap());
                        } else {
                            cur.push('\\');
                        }
                    } else {
                        cur.push('\\');
                    }
                }
                _ => cur.push(ch),
            },
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            Some(_) => unreachable!(),
            None => match ch {
                c if c.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                '"' | '\'' => {
                    in_token = true;
                    quote = Some(ch);
                }
                _ => {
                    in_token = true;
                    cur.push(ch);
                }
            },
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote in extra launch arguments.".into());
    }
    if in_token {
        tokens.push(cur);
    }
    Ok(tokens)
}

fn validated_dims(cfg: &ResolutionConfig) -> Result<Option<(u32, u32)>, String> {
    match (cfg.width, cfg.height) {
        (None, None) => Ok(None),
        (Some(w), Some(h)) => {
            if !(640..=7680).contains(&w) || !(480..=4320).contains(&h) {
                return Err("Resolution must be between 640×480 and 7680×4320.".into());
            }
            Ok(Some((w, h)))
        }
        _ => Err("Specify both width and height for custom resolution.".into()),
    }
}

pub fn resolution_launch_args(
    engine: GameEngine,
    cfg: &ResolutionConfig,
) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let dims = validated_dims(cfg)?;
    let mode = cfg
        .window_mode
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default");

    match engine {
        GameEngine::Unreal => {
            if let Some((w, h)) = dims {
                args.push(format!("-ResX={w}"));
                args.push(format!("-ResY={h}"));
            }
            match mode {
                Some("fullscreen") => args.push("-fullscreen".into()),
                Some("borderless") => {
                    args.push("-windowed".into());
                    args.push("-noborder".into());
                }
                Some("windowed") => args.push("-windowed".into()),
                _ => {}
            }
        }
        GameEngine::Unity => {
            if let Some((w, h)) = dims {
                args.push("-screen-width".into());
                args.push(w.to_string());
                args.push("-screen-height".into());
                args.push(h.to_string());
            }
            match mode {
                Some("fullscreen") => {
                    args.push("-screen-fullscreen".into());
                    args.push("1".into());
                }
                Some("borderless") => {
                    args.push("-popupwindow".into());
                    args.push("-screen-fullscreen".into());
                    args.push("0".into());
                }
                Some("windowed") => {
                    args.push("-screen-fullscreen".into());
                    args.push("0".into());
                }
                _ => {}
            }
        }
        GameEngine::Generic => {
            if let Some((w, h)) = dims {
                args.push("-w".into());
                args.push(w.to_string());
                args.push("-h".into());
                args.push(h.to_string());
            }
            match mode {
                Some("fullscreen") => args.push("-fullscreen".into()),
                Some("borderless") => {
                    args.push("-windowed".into());
                    args.push("-noborder".into());
                }
                Some("windowed") => args.push("-windowed".into()),
                _ => {}
            }
        }
    }

    if let Some(extra) = cfg.extra_args.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.extend(tokenize_args(extra)?);
    }
    Ok(args)
}

fn normalize_name(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

pub fn find_unreal_user_settings(
    bottle_path: &Path,
    title: &str,
    install_dir: &Path,
) -> Option<PathBuf> {
    let users_dir = bottle_path.join("drive_c/users");
    let target_title = normalize_name(title);
    let target_folder = install_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(normalize_name)
        .unwrap_or_default();

    for user_entry in fs::read_dir(users_dir).into_iter().flatten().flatten() {
        let local_app_data = user_entry.path().join("AppData/Local");
        if !local_app_data.is_dir() {
            continue;
        }
        for app_entry in fs::read_dir(local_app_data).into_iter().flatten().flatten() {
            let folder_name = app_entry.file_name().to_string_lossy().into_owned();
            let norm = normalize_name(&folder_name);
            if norm.is_empty() {
                continue;
            }
            let matches = (!target_title.is_empty()
                && (norm == target_title
                    || norm.contains(&target_title)
                    || target_title.contains(&norm)))
                || (!target_folder.is_empty()
                    && (norm == target_folder
                        || norm.contains(&target_folder)
                        || target_folder.contains(&norm)));
            if !matches {
                continue;
            }
            for sub in [
                "Saved/Config/WindowsNoEditor/GameUserSettings.ini",
                "Saved/Config/Windows/GameUserSettings.ini",
            ] {
                let candidate = app_entry.path().join(sub);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn unreal_mode_code(mode: Option<&str>) -> Option<&'static str> {
    match mode {
        Some("fullscreen") => Some("0"),
        Some("borderless") => Some("1"),
        Some("windowed") => Some("2"),
        _ => None,
    }
}

/// Line-preserving patcher for Unreal Engine `GameUserSettings.ini`
/// (supports both `[/Script/Phoenix.PhoenixGameUserSettings]` for Hogwarts Legacy
/// and standard `[/Script/Engine.GameUserSettings]`).
pub fn patch_unreal_ini(
    content: &str,
    dims: Option<(u32, u32)>,
    window_mode: Option<&str>,
) -> String {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut updates: Vec<(&'static str, String)> = Vec::new();
    if let Some((w, h)) = dims {
        let ws = w.to_string();
        let hs = h.to_string();
        updates.extend([
            ("ResolutionSizeX", ws.clone()),
            ("ResolutionSizeY", hs.clone()),
            ("LastUserConfirmedResolutionSizeX", ws.clone()),
            ("LastUserConfirmedResolutionSizeY", hs.clone()),
            ("DesiredScreenWidth", ws.clone()),
            ("DesiredScreenHeight", hs.clone()),
            ("LastUserConfirmedDesiredScreenWidth", ws),
            ("LastUserConfirmedDesiredScreenHeight", hs),
        ]);
    }
    if let Some(code) = unreal_mode_code(window_mode) {
        let cs = code.to_owned();
        updates.extend([
            ("FullscreenMode", cs.clone()),
            ("LastConfirmedFullscreenMode", cs.clone()),
            ("PreferredFullscreenMode", cs),
        ]);
    }
    if updates.is_empty() {
        return content.to_owned();
    }

    let mut out = Vec::new();
    let mut in_settings = false;
    let mut seen_in_section: Vec<&'static str> = Vec::new();

    let flush_missing = |out: &mut Vec<String>, seen: &mut Vec<&'static str>| {
        for (k, v) in &updates {
            if !seen.contains(k) {
                out.push(format!("{k}={v}{newline}"));
            }
        }
        seen.clear();
    };

    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_settings {
                flush_missing(&mut out, &mut seen_in_section);
            }
            let section_lower = trimmed.to_ascii_lowercase();
            in_settings = section_lower.contains("gameusersettings");
            seen_in_section.clear();
            out.push(line.to_owned());
            continue;
        }
        if in_settings {
            if let Some((key, _)) = trimmed.split_once('=') {
                let k = key.trim();
                if let Some((matched_key, new_val)) = updates.iter().find(|(uk, _)| uk.eq_ignore_ascii_case(k)) {
                    let eol = if line.ends_with("\r\n") {
                        "\r\n"
                    } else if line.ends_with('\n') {
                        "\n"
                    } else {
                        ""
                    };
                    out.push(format!("{matched_key}={new_val}{eol}"));
                    seen_in_section.push(matched_key);
                    continue;
                }
            }
        }
        out.push(line.to_owned());
    }
    if in_settings {
        flush_missing(&mut out, &mut seen_in_section);
    }
    out.concat()
}

pub fn apply_unreal_ini_override(
    bottle_path: &Path,
    title: &str,
    install_dir: &Path,
    cfg: &ResolutionConfig,
) -> Result<bool, String> {
    let dims = validated_dims(cfg)?;
    let mode = cfg
        .window_mode
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default");
    if dims.is_none() && mode.is_none() {
        return Ok(false);
    }
    let Some(ini_path) = find_unreal_user_settings(bottle_path, title, install_dir) else {
        return Ok(false);
    };
    let old = fs::read_to_string(&ini_path).map_err(|e| e.to_string())?;
    let next = patch_unreal_ini(&old, dims, mode);
    if next == old {
        return Ok(true);
    }
    let bak = ini_path.with_file_name("GameUserSettings.ini.atrium.bak");
    if !bak.exists() {
        let _ = fs::copy(&ini_path, &bak);
    }
    let dir = ini_path.parent().unwrap();
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    tmp.write_all(next.as_bytes()).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(&ini_path).map_err(|e| e.error.to_string())?;
    Ok(true)
}

pub fn parse_retina_mode(user_reg: &str) -> bool {
    let mut in_mac_driver = false;
    for line in user_reg.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.contains(']') {
            let lower = t.to_ascii_lowercase();
            in_mac_driver = lower.starts_with("[software\\\\wine\\\\mac driver]")
                || lower.starts_with("[software\\wine\\mac driver]");
            continue;
        }
        if in_mac_driver {
            if let Some(rest) = t.strip_prefix("\"RetinaMode\"") {
                if let Some(val) = rest.trim_start().strip_prefix('=') {
                    let v = val.trim().trim_matches('"');
                    return v.eq_ignore_ascii_case("y") || v == "1";
                }
            }
        }
    }
    false
}

pub fn read_retina_mode(bottle_path: &Path) -> bool {
    fs::read_to_string(bottle_path.join("user.reg"))
        .map(|text| parse_retina_mode(&text))
        .unwrap_or(false)
}

pub fn set_retina_mode(app: &Path, bottle_name: &str, enabled: bool) -> Result<(), String> {
    let val = if enabled { "y" } else { "n" };
    let status = Command::new(bin(app).join("wine"))
        .args([
            "--bottle",
            bottle_name,
            "reg",
            "add",
            r"HKCU\Software\Wine\Mac Driver",
            "/v",
            "RetinaMode",
            "/t",
            "REG_SZ",
            "/d",
            val,
            "/f",
        ])
        .stdin(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("CrossOver could not update High Resolution (Retina) mode.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_unreal_unity_and_generic_engines() {
        let tmp = tempfile::tempdir().unwrap();
        let ue = tmp.path().join("Hogwarts Legacy");
        fs::create_dir_all(ue.join("Phoenix/Binaries/Win64")).unwrap();
        fs::write(
            ue.join("Phoenix/Binaries/Win64/HogwartsLegacy-Win64-Shipping.exe"),
            b"",
        )
        .unwrap();
        assert_eq!(detect_game_engine(&ue), GameEngine::Unreal);

        let unity = tmp.path().join("UnityGame");
        fs::create_dir_all(unity.join("Game_Data")).unwrap();
        fs::write(unity.join("UnityPlayer.dll"), b"").unwrap();
        assert_eq!(detect_game_engine(&unity), GameEngine::Unity);

        let gen = tmp.path().join("Other");
        fs::create_dir_all(&gen).unwrap();
        assert_eq!(detect_game_engine(&gen), GameEngine::Generic);
    }

    #[test]
    fn builds_engine_specific_resolution_args_and_validates() {
        let cfg = ResolutionConfig {
            width: Some(1920),
            height: Some(1080),
            window_mode: Some("borderless".into()),
            extra_args: Some("-dx11".into()),
        };
        assert_eq!(
            resolution_launch_args(GameEngine::Unreal, &cfg).unwrap(),
            vec!["-ResX=1920", "-ResY=1080", "-windowed", "-noborder", "-dx11"]
        );
        assert_eq!(
            resolution_launch_args(GameEngine::Unity, &cfg).unwrap(),
            vec![
                "-screen-width",
                "1920",
                "-screen-height",
                "1080",
                "-popupwindow",
                "-screen-fullscreen",
                "0",
                "-dx11"
            ]
        );
        assert_eq!(
            resolution_launch_args(GameEngine::Generic, &cfg).unwrap(),
            vec!["-w", "1920", "-h", "1080", "-windowed", "-noborder", "-dx11"]
        );

        let bad = ResolutionConfig {
            width: Some(200),
            height: Some(100),
            ..Default::default()
        };
        assert!(resolution_launch_args(GameEngine::Unreal, &bad).is_err());

        let half = ResolutionConfig {
            width: Some(1920),
            height: None,
            ..Default::default()
        };
        assert!(resolution_launch_args(GameEngine::Unreal, &half).is_err());
    }

    #[test]
    fn patches_hogwarts_legacy_unreal_ini_preserving_comments() {
        let ini = "; Hogwarts comment\r\n\
[/Script/Phoenix.PhoenixGameUserSettings]\r\n\
ResolutionSizeX=1470\r\n\
ResolutionSizeY=956\r\n\
LastUserConfirmedResolutionSizeX=1470\r\n\
LastUserConfirmedResolutionSizeY=956\r\n\
FullscreenMode=1\r\n\
bUseVSync=True\r\n\
[OtherSection]\r\n\
Foo=Bar\r\n";
        let out = patch_unreal_ini(ini, Some((1920, 1080)), Some("fullscreen"));
        assert!(out.contains("; Hogwarts comment\r\n"));
        assert!(out.contains("ResolutionSizeX=1920\r\n"));
        assert!(out.contains("ResolutionSizeY=1080\r\n"));
        assert!(out.contains("LastUserConfirmedResolutionSizeX=1920\r\n"));
        assert!(out.contains("LastUserConfirmedResolutionSizeY=1080\r\n"));
        assert!(out.contains("DesiredScreenWidth=1920\r\n"));
        assert!(out.contains("FullscreenMode=0\r\n"));
        assert!(out.contains("bUseVSync=True\r\n"));
        assert!(out.contains("[OtherSection]\r\nFoo=Bar\r\n"));
    }

    #[test]
    fn locates_unreal_settings_and_parses_retina_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let ini = tmp.path().join(
            "drive_c/users/crossover/AppData/Local/Hogwarts Legacy/Saved/Config/WindowsNoEditor/GameUserSettings.ini",
        );
        fs::create_dir_all(ini.parent().unwrap()).unwrap();
        fs::write(&ini, "[/Script/Phoenix.PhoenixGameUserSettings]\nResolutionSizeX=1280\n").unwrap();

        let found = find_unreal_user_settings(
            tmp.path(),
            "Hogwarts Legacy",
            Path::new("/tmp/Hogwarts Legacy"),
        );
        assert_eq!(found, Some(ini));

        let reg_on = "[Software\\\\Wine\\\\Mac Driver] 1700000000\n\"RetinaMode\"=\"y\"\n";
        let reg_off = "[Software\\\\Wine\\\\Mac Driver] 1700000000\n\"RetinaMode\"=\"n\"\n";
        assert!(parse_retina_mode(reg_on));
        assert!(!parse_retina_mode(reg_off));
        assert!(!parse_retina_mode("[Other]\n\"RetinaMode\"=\"y\"\n"));
    }
}
