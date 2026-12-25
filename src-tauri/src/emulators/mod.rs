pub mod presets;
pub mod scanner;

use presets::{
    builtin_detected, builtin_presets, builtin_template, expand_command, resolve_executable,
    scan_retroarch_cores, CustomEmulatorPreset, EmulatorOverride,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomLaunchOverride {
    pub emulator_id: Option<String>,
    pub core_path: Option<String>,
}

#[tauri::command]
pub async fn emulator_presets() -> Value {
    tauri::async_runtime::spawn_blocking(|| {
        json!({
            "presets": builtin_presets(),
            "cores": scan_retroarch_cores(),
        })
    })
    .await
    .unwrap_or_else(|_| json!({ "presets": [], "cores": [] }))
}

#[tauri::command]
pub async fn pick_rom_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Choose ROM folder")
        .pick_folder()
        .await
        .map(|f| f.path().to_owned())
}

#[tauri::command]
pub async fn pick_emulator_binary() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_directory("/Applications")
        .set_title("Choose Emulator App or Binary")
        .pick_file()
        .await
        .map(|f| f.path().to_owned())
}

pub struct LaunchedRom {
    pub child: tokio::process::Child,
    pub emulator_id: String,
    pub emulator_name: String,
}

fn find_emulator_target(
    emulator_id: &str,
    emulator_overrides: &HashMap<String, EmulatorOverride>,
    custom_presets: &[CustomEmulatorPreset],
) -> Result<(PathBuf, String), String> {
    let custom = custom_presets
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(emulator_id));
    let emu_override = emulator_overrides.get(emulator_id);
    let display_name = custom
        .map(|c| c.name.clone())
        .or_else(|| {
            builtin_presets()
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(emulator_id))
                .map(|p| p.name)
        })
        .unwrap_or_else(|| emulator_id.to_owned());

    let binary_candidate: Option<PathBuf> = emu_override
        .and_then(|o| o.binary_path.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map(|s| PathBuf::from(s.trim()))
        .or_else(|| custom.map(|c| PathBuf::from(c.binary_path.trim())))
        .or_else(|| builtin_detected(emulator_id));

    let Some(candidate) = binary_candidate else {
        return Err(format!(
            "Emulator '{emulator_id}' not found. Install it or set its path in Settings."
        ));
    };

    let binary = resolve_executable(&candidate).ok_or_else(|| {
        format!(
            "Emulator executable not found or not executable: {}",
            candidate.display()
        )
    })?;
    Ok((binary, display_name))
}

#[tauri::command]
pub async fn open_emulator_app(
    emulator_id: String,
    emulator_overrides: Option<HashMap<String, EmulatorOverride>>,
    custom_emulators: Option<Vec<CustomEmulatorPreset>>,
) -> Result<(), String> {
    let (binary, _) = find_emulator_target(
        &emulator_id,
        &emulator_overrides.unwrap_or_default(),
        &custom_emulators.unwrap_or_default(),
    )?;
    if let Some(bundle) = binary
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app") && p.is_dir())
    {
        return crate::native::scanner::open("-a", bundle).await;
    }
    tokio::process::Command::new(binary)
        .stdin(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open {emulator_id}: {e}"))
}

pub fn launch_rom(
    item: &Value,
    rom_override: Option<&RomLaunchOverride>,
    emulator_overrides: &HashMap<String, EmulatorOverride>,
    custom_presets: &[CustomEmulatorPreset],
) -> Result<LaunchedRom, String> {
    let meta = &item["emulatorMeta"];
    let rom_path_str = meta["romPath"].as_str().ok_or("Missing ROM path.")?;
    let rom_path = Path::new(rom_path_str);
    if !rom_path.is_file() {
        return Err("Reconnect the ROM drive before launching.".into());
    }

    let emulator_id = rom_override
        .and_then(|o| o.emulator_id.as_deref())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| meta["emulatorId"].as_str())
        .ok_or("No emulator assigned to this ROM.")?;

    let core_path_owned = rom_override
        .and_then(|o| o.core_path.as_deref())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| meta["corePath"].as_str())
        .map(|s| crate::crossover::locator::expand(s.trim()));

    let custom = custom_presets
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(emulator_id));
    let emu_override = emulator_overrides.get(emulator_id);
    let (binary, emulator_name) =
        find_emulator_target(emulator_id, emulator_overrides, custom_presets)?;

    let template = emu_override
        .and_then(|o| o.args_template.as_deref())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| custom.map(|c| c.args_template.as_str()).filter(|s| !s.trim().is_empty()))
        .or_else(|| builtin_template(emulator_id))
        .ok_or_else(|| format!("No launch template configured for '{emulator_id}'."))?;

    let (program, args) = expand_command(&binary, template, rom_path, core_path_owned.as_deref())?;

    let child = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to launch {emulator_id}: {e}"))?;
    Ok(LaunchedRom {
        child,
        emulator_id: emulator_id.to_owned(),
        emulator_name,
    })
}
