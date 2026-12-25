use crate::crossover::{launcher, locator};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use tauri::State;
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub freed_bytes: u64,
    pub message: String,
}

fn escape_applescript(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

fn path_size(path: &Path) -> u64 {
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    WalkDir::new(path)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

pub fn validate_trash_target(path: &Path, expected_kind: &str) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Refusing to trash a relative path.".into());
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();

    let home_dir = std::env::var("HOME").unwrap_or_default();
    let home_trimmed = home_dir.trim_end_matches('/');
    if matches!(
        trimmed,
        "" | "/" | "/Applications" | "/System" | "/Users" | "/Volumes" | "/Library"
    ) || (!home_trimmed.is_empty() && trimmed == home_trimmed)
    {
        return Err("Refusing to trash a protected system directory.".into());
    }

    let comp_count = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if comp_count < 2 {
        return Err("Refusing to trash a top-level directory.".into());
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        file_name.as_str(),
        "atrium.app" | "crossover.app" | "steam.app" | "finder.app"
    ) {
        return Err("Refusing to trash a protected application.".into());
    }

    match expected_kind {
        "steam_dir" => {
            if comp_count < 3 {
                return Err("Refusing to trash a shallow Steam directory.".into());
            }
            if !lower.contains("/steamapps/common/") || lower.ends_with("/steamapps/common") {
                return Err("Steam game folder must be inside steamapps/common/.".into());
            }
            Ok(())
        }
        "steam_manifest" => {
            if !lower.contains("/steamapps/")
                || !file_name.starts_with("appmanifest_")
                || !file_name.ends_with(".acf")
            {
                return Err("Invalid Steam manifest path.".into());
            }
            let digits = file_name
                .trim_start_matches("appmanifest_")
                .trim_end_matches(".acf");
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err("Invalid Steam manifest AppID.".into());
            }
            Ok(())
        }
        "macos_app" => {
            if !file_name.ends_with(".app") {
                return Err("Expected a macOS .app bundle.".into());
            }
            if lower.starts_with("/system/") {
                return Err("Refusing to trash a macOS system app.".into());
            }
            Ok(())
        }
        "rom_file" => {
            if path.is_dir() {
                return Err("Expected a single ROM file, not a directory.".into());
            }
            if comp_count < 3 {
                return Err("Refusing to trash a shallow file path.".into());
            }
            Ok(())
        }
        _ => Err("Unsupported uninstall target type.".into()),
    }
}

fn find_steam_manifest(install_dir: &Path, app_id: &str) -> Option<PathBuf> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let common_dir = install_dir.parent()?;
    let steamapps = common_dir.parent()?;
    let manifest = steamapps.join(format!("appmanifest_{app_id}.acf"));
    manifest.is_file().then_some(manifest)
}

fn move_to_trash(path: &Path) -> Result<(), String> {
    let escaped = escape_applescript(&path.to_string_lossy());
    let script = format!("tell application \"Finder\" to delete POSIX file \"{escaped}\"");
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if err.is_empty() {
            "Could not move item to macOS Trash.".into()
        } else {
            err
        })
    }
}

#[tauri::command]
pub async fn uninstall_game(
    state: State<'_, crate::Runtime>,
    id: String,
    mode: String,
    custom: String,
) -> Result<UninstallResult, String> {
    if crate::storage::playtime::is_game_active(&id) {
        return Err("Stop the game before uninstalling it.".into());
    }
    let item = state.game(&id)?;
    let title = item["title"].as_str().unwrap_or("Game").to_owned();
    let kind = item["kind"].as_str().unwrap_or("").to_owned();

    if mode == "steam" {
        if let (Some(bottle_name), Some(app_id)) = (
            item["crossoverMeta"]["bottleName"].as_str(),
            item["crossoverMeta"]["appId"].as_str(),
        ) {
            if app_id.parse::<u32>().is_err() {
                return Err("Invalid Steam AppID.".into());
            }
            let cx = locator::locate(&custom)?;
            let _ = locator::bottle(bottle_name)?;
            let uri = format!("steam://uninstall/{app_id}");
            let mut cmd = tokio::process::Command::new(locator::bin(&cx).join("wine"));
            cmd.args(["--bottle", bottle_name, "--cx-app", "steam.exe", "--", &uri])
                .env(
                    "WINEDLLOVERRIDES",
                    launcher::merge_winemenubuilder_disable(None),
                )
                .env("CX_SKIP_MENUS", "1")
                .stdin(std::process::Stdio::null());
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            return Ok(UninstallResult {
                freed_bytes: 0,
                message: format!("Opened Steam uninstall dialog for {title}."),
            });
        }
        if let Some(app_id) = item["nativeMeta"]["steamAppId"].as_str() {
            if app_id.parse::<u32>().is_err() {
                return Err("Invalid Steam AppID.".into());
            }
            let uri = format!("steam://uninstall/{app_id}");
            let status = tokio::process::Command::new("/usr/bin/open")
                .arg(&uri)
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("Could not open Steam uninstall prompt.".into());
            }
            return Ok(UninstallResult {
                freed_bytes: 0,
                message: format!("Opened Steam uninstall dialog for {title}."),
            });
        }
        return Err("Steam uninstall is only available for Steam games.".into());
    }

    if mode != "trash" {
        return Err("Unsupported uninstall mode.".into());
    }

    // CrossOver running bottle guard before moving Steam files.
    if kind == "crossover_steam" {
        let bottle_name = item["crossoverMeta"]["bottleName"]
            .as_str()
            .ok_or("Missing CrossOver bottle name.")?
            .to_owned();
        let b = locator::bottle(&bottle_name)?;
        let cx = locator::locate(&custom)?;
        let running = tauri::async_runtime::spawn_blocking(move || launcher::running(&cx, &b))
            .await
            .map_err(|e| e.to_string())?
            .unwrap_or(false);
        if running {
            return Err("Stop the CrossOver bottle before moving game files to Trash.".into());
        }
    }

    let result = tauri::async_runtime::spawn_blocking(move || -> Result<UninstallResult, String> {
        let mut freed_bytes = 0u64;
        match kind.as_str() {
            "crossover_steam" => {
                let install_dir = PathBuf::from(
                    item["crossoverMeta"]["installDir"]
                        .as_str()
                        .ok_or("Missing install directory.")?,
                );
                let app_id = item["crossoverMeta"]["appId"].as_str().unwrap_or("");
                if install_dir.exists() {
                    let canon = install_dir.canonicalize().map_err(|e| e.to_string())?;
                    validate_trash_target(&canon, "steam_dir")?;
                    freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                    move_to_trash(&canon)?;
                }
                if let Some(manifest) = find_steam_manifest(&install_dir, app_id) {
                    let canon = manifest.canonicalize().map_err(|e| e.to_string())?;
                    validate_trash_target(&canon, "steam_manifest")?;
                    freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                    move_to_trash(&canon)?;
                }
                Ok(UninstallResult {
                    freed_bytes,
                    message: format!("Moved {title} to Trash."),
                })
            }
            "macos_native" => {
                if let Some(install_str) = item["nativeMeta"]["installDir"].as_str() {
                    let install_dir = PathBuf::from(install_str);
                    if install_dir.exists() {
                        let canon = install_dir.canonicalize().map_err(|e| e.to_string())?;
                        validate_trash_target(&canon, "steam_dir")?;
                        freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                        move_to_trash(&canon)?;
                    }
                    let app_id = item["nativeMeta"]["steamAppId"].as_str().unwrap_or("");
                    if let Some(manifest) = find_steam_manifest(&install_dir, app_id) {
                        let canon = manifest.canonicalize().map_err(|e| e.to_string())?;
                        validate_trash_target(&canon, "steam_manifest")?;
                        freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                        move_to_trash(&canon)?;
                    }
                } else {
                    let app_path = PathBuf::from(
                        item["nativeMeta"]["appPath"]
                            .as_str()
                            .ok_or("Missing app path.")?,
                    );
                    if app_path.exists() {
                        let canon = app_path.canonicalize().map_err(|e| e.to_string())?;
                        validate_trash_target(&canon, "macos_app")?;
                        freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                        move_to_trash(&canon)?;
                    }
                }
                Ok(UninstallResult {
                    freed_bytes,
                    message: format!("Moved {title} to Trash."),
                })
            }
            "emulator_rom" => {
                let rom_path = PathBuf::from(
                    item["emulatorMeta"]["romPath"]
                        .as_str()
                        .ok_or("Missing ROM path.")?,
                );
                if rom_path.exists() {
                    let canon = rom_path.canonicalize().map_err(|e| e.to_string())?;
                    validate_trash_target(&canon, "rom_file")?;
                    freed_bytes = freed_bytes.saturating_add(path_size(&canon));
                    move_to_trash(&canon)?;
                }
                Ok(UninstallResult {
                    freed_bytes,
                    message: format!("Moved {title} to Trash."),
                })
            }
            _ => Err("This item cannot be uninstalled from Atrium.".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())??;

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_safe_trash_targets_and_rejects_dangerous_paths() {
        assert!(validate_trash_target(
            Path::new("/Users/me/Library/Application Support/CrossOver/Bottles/Steam/drive_c/Program Files (x86)/Steam/steamapps/common/Hollow Knight"),
            "steam_dir"
        )
        .is_ok());
        assert!(validate_trash_target(
            Path::new("/Users/me/Library/Application Support/CrossOver/Bottles/Steam/drive_c/Program Files (x86)/Steam/steamapps/appmanifest_367520.acf"),
            "steam_manifest"
        )
        .is_ok());
        assert!(validate_trash_target(Path::new("/Applications/Roblox.app"), "macos_app").is_ok());
        assert!(validate_trash_target(Path::new("/Users/me/ROMs/gba/Zelda.gba"), "rom_file").is_ok());

        // Dangerous targets must always fail.
        assert!(validate_trash_target(Path::new("/"), "steam_dir").is_err());
        assert!(validate_trash_target(Path::new("/Applications"), "macos_app").is_err());
        assert!(validate_trash_target(Path::new("/Applications/Atrium.app"), "macos_app").is_err());
        assert!(validate_trash_target(Path::new("/Applications/CrossOver.app"), "macos_app").is_err());
        assert!(validate_trash_target(Path::new("/Applications/Steam.app"), "macos_app").is_err());
        assert!(validate_trash_target(Path::new("/System/Applications/Notes.app"), "macos_app").is_err());
        assert!(validate_trash_target(
            Path::new("/Users/me/Documents/Important"),
            "steam_dir"
        )
        .is_err());
        assert!(validate_trash_target(
            Path::new("/Users/me/Steam/steamapps/common"),
            "steam_dir"
        )
        .is_err());
        assert!(validate_trash_target(
            Path::new("/Users/me/Steam/steamapps/appmanifest_abc.acf"),
            "steam_manifest"
        )
        .is_err());
        assert!(validate_trash_target(Path::new("relative/game.gba"), "rom_file").is_err());
    }
}
