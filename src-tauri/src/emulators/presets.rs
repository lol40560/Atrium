use crate::crossover::locator::{expand, home};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorPresetInfo {
    pub id: String,
    pub name: String,
    pub platforms: Vec<String>,
    pub extensions: Vec<String>,
    pub default_args_template: String,
    pub detected_path: Option<PathBuf>,
    pub needs_core: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorOverride {
    pub binary_path: Option<String>,
    pub args_template: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomEmulatorPreset {
    pub id: String,
    pub name: String,
    pub binary_path: String,
    pub extensions: Vec<String>,
    pub args_template: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetroArchCore {
    pub name: String,
    pub path: PathBuf,
}

struct BuiltinSpec {
    id: &'static str,
    name: &'static str,
    platforms: &'static [&'static str],
    extensions: &'static [&'static str],
    apps: &'static [&'static str],
    fallback_exec: &'static str,
    template: &'static str,
    needs_core: bool,
}

const BUILTINS: &[BuiltinSpec] = &[
    BuiltinSpec {
        id: "dolphin",
        name: "Dolphin",
        platforms: &["gamecube", "wii"],
        extensions: &["iso", "rvz", "gcz", "wbfs"],
        apps: &["Dolphin.app"],
        fallback_exec: "Dolphin",
        template: "--batch --exec=\"{rom}\"",
        needs_core: false,
    },
    BuiltinSpec {
        id: "pcsx2",
        name: "PCSX2",
        platforms: &["ps2"],
        extensions: &["iso", "chd", "cso"],
        apps: &["PCSX2.app", "PCSX2-Qt.app"],
        fallback_exec: "PCSX2",
        template: "-fullscreen -batch \"{rom}\"",
        needs_core: false,
    },
    BuiltinSpec {
        id: "ppsspp",
        name: "PPSSPP",
        platforms: &["psp"],
        extensions: &["iso", "cso", "chd"],
        apps: &["PPSSPPSDL.app", "PPSSPP.app"],
        fallback_exec: "PPSSPPSDL",
        template: "--fullscreen \"{rom}\"",
        needs_core: false,
    },
    BuiltinSpec {
        id: "ryujinx",
        name: "Ryujinx",
        platforms: &["switch"],
        extensions: &["nsp", "xci"],
        apps: &["Ryujinx.app", "Ryubing.app"],
        fallback_exec: "Ryujinx",
        template: "--fullscreen \"{rom}\"",
        needs_core: false,
    },
    BuiltinSpec {
        id: "retroarch",
        name: "RetroArch",
        platforms: &["gba", "snes", "n64", "ps1", "nds"],
        extensions: &["gba", "sfc", "smc", "z64", "n64", "nds", "chd", "cue"],
        apps: &["RetroArch.app"],
        fallback_exec: "RetroArch",
        template: "-f -L \"{core}\" \"{rom}\"",
        needs_core: true,
    },
];

fn is_executable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn bundle_executable(bundle: &Path, fallback: Option<&str>) -> Option<PathBuf> {
    if !bundle.is_dir() || bundle.extension().and_then(|e| e.to_str()) != Some("app") {
        return None;
    }
    let macos = bundle.join("Contents/MacOS");
    if let Ok(info) = plist::Value::from_file(bundle.join("Contents/Info.plist")) {
        if let Some(exec) = info
            .as_dictionary()
            .and_then(|d| d.get("CFBundleExecutable"))
            .and_then(|v| v.as_string())
            .filter(|s| !s.is_empty() && !s.contains('/'))
        {
            let candidate = macos.join(exec);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    if let Some(name) = fallback.or_else(|| bundle.file_stem().and_then(|s| s.to_str())) {
        let candidate = macos.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_executable(path: &Path) -> Option<PathBuf> {
    let raw = path.to_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let expanded = expand(raw);
    if !expanded.is_absolute() {
        return None;
    }
    if expanded.extension().and_then(|e| e.to_str()) == Some("app") && expanded.is_dir() {
        return bundle_executable(&expanded, None);
    }
    is_executable(&expanded).then_some(expanded)
}

fn detect_builtin(spec: &BuiltinSpec) -> Option<PathBuf> {
    let roots = [PathBuf::from("/Applications"), home().join("Applications")];
    for root in roots {
        for app in spec.apps {
            let bundle = root.join(app);
            if let Some(exec) = bundle_executable(&bundle, Some(spec.fallback_exec)) {
                return Some(exec);
            }
        }
    }
    None
}

pub fn builtin_presets() -> Vec<EmulatorPresetInfo> {
    BUILTINS
        .iter()
        .map(|s| EmulatorPresetInfo {
            id: s.id.into(),
            name: s.name.into(),
            platforms: s.platforms.iter().map(|p| (*p).into()).collect(),
            extensions: s.extensions.iter().map(|e| (*e).into()).collect(),
            default_args_template: s.template.into(),
            detected_path: detect_builtin(s),
            needs_core: s.needs_core,
        })
        .collect()
}

pub fn builtin_extensions(emulator_id: &str) -> Option<&'static [&'static str]> {
    BUILTINS
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(emulator_id))
        .map(|s| s.extensions)
}

pub fn builtin_template(emulator_id: &str) -> Option<&'static str> {
    BUILTINS
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(emulator_id))
        .map(|s| s.template)
}

pub fn builtin_detected(emulator_id: &str) -> Option<PathBuf> {
    BUILTINS
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(emulator_id))
        .and_then(detect_builtin)
}

pub fn platform_default_extensions(platform: &str) -> &'static [&'static str] {
    match platform.to_ascii_lowercase().as_str() {
        "switch" => &["nsp", "xci"],
        "ps2" => &["iso", "chd", "cso"],
        "gamecube" | "wii" => &["iso", "rvz", "gcz", "wbfs"],
        "psp" => &["iso", "cso", "chd"],
        "ps1" => &["chd", "cue", "bin", "iso", "pbp"],
        "gba" => &["gba"],
        "snes" => &["sfc", "smc"],
        "n64" => &["z64", "n64", "v64"],
        "nds" => &["nds"],
        _ => &["iso", "chd", "cso", "rvz", "gcz", "wbfs", "nsp", "xci", "gba", "sfc", "smc", "z64", "n64", "nds", "cue"],
    }
}

pub fn scan_retroarch_cores() -> Vec<RetroArchCore> {
    let dir = home().join("Library/Application Support/RetroArch/cores");
    let mut cores: Vec<RetroArchCore> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("dylib") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            Some(RetroArchCore { name, path })
        })
        .collect();
    cores.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    cores
}

pub fn emulator_app_names(custom: &[CustomEmulatorPreset]) -> Vec<String> {
    let mut names: Vec<String> = [
        "Dolphin",
        "PCSX2",
        "PCSX2-Qt",
        "PPSSPPSDL",
        "PPSSPP",
        "Ryujinx",
        "Ryubing",
        "RetroArch",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for preset in custom {
        let trimmed = preset.name.trim();
        if !trimmed.is_empty() {
            names.push(trimmed.to_owned());
        }
        let path = Path::new(preset.binary_path.trim());
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let stem = stem.trim();
            if !stem.is_empty() {
                names.push(stem.to_owned());
            }
        }
    }
    names
}

/// Quote-aware tokenizer that never invokes a shell.
/// Preserves `{bin}`, `{rom}`, `{core}` tokens so substitution happens strictly inside each argv element.
fn tokenize_template(template: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => {
                    if let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '\\') {
                            current.push(chars.next().unwrap());
                        } else {
                            current.push('\\');
                        }
                    } else {
                        current.push('\\');
                    }
                }
                _ => current.push(ch),
            },
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            Some(_) => unreachable!(),
            None => match ch {
                c if c.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                '"' | '\'' => {
                    in_token = true;
                    quote = Some(ch);
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                _ => {
                    in_token = true;
                    current.push(ch);
                }
            },
        }
    }

    if quote.is_some() {
        return Err("Unclosed quote in launch arguments template.".into());
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

pub fn expand_command(
    binary: &Path,
    template: &str,
    rom: &Path,
    core: Option<&Path>,
) -> Result<(PathBuf, Vec<String>), String> {
    let template = template.trim();
    if template.is_empty() {
        return Err("Launch arguments template is empty.".into());
    }
    if !template.contains("{rom}") {
        return Err("Launch arguments template must include {rom}.".into());
    }
    let needs_core = template.contains("{core}");
    let core_str = if needs_core {
        let Some(p) = core.filter(|p| !p.as_os_str().is_empty()) else {
            return Err("Select a RetroArch core (.dylib) before launching.".into());
        };
        Some(p.to_string_lossy().into_owned())
    } else {
        None
    };

    let raw_tokens = tokenize_template(template)?;
    if raw_tokens.is_empty() {
        return Err("Launch arguments template is empty.".into());
    }

    let bin_str = binary.to_string_lossy();
    let rom_str = rom.to_string_lossy();
    let first_is_bin = raw_tokens[0] == "{bin}";

    let start_idx = if first_is_bin { 1 } else { 0 };
    let mut args = Vec::with_capacity(raw_tokens.len().saturating_sub(start_idx));
    for token in &raw_tokens[start_idx..] {
        let mut expanded = token.replace("{bin}", &bin_str).replace("{rom}", &rom_str);
        if let Some(ref c) = core_str {
            expanded = expanded.replace("{core}", c);
        }
        args.push(expanded);
    }

    Ok((binary.to_path_buf(), args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_dolphin_exec_with_spaces_and_quotes() {
        let bin = Path::new("/Applications/Dolphin.app/Contents/MacOS/Dolphin");
        let rom = Path::new("/Volumes/My SSD/GC/Link's Awakening \"DX\" (USA) [Rev 1].rvz");
        let (prog, args) = expand_command(bin, "--batch --exec=\"{rom}\"", rom, None).unwrap();
        assert_eq!(prog, bin);
        assert_eq!(
            args,
            vec![
                "--batch",
                "--exec=/Volumes/My SSD/GC/Link's Awakening \"DX\" (USA) [Rev 1].rvz"
            ]
        );
    }

    #[test]
    fn expands_retroarch_with_bin_core_and_rom() {
        let bin = Path::new("/Applications/RetroArch.app/Contents/MacOS/RetroArch");
        let core = Path::new("/Users/test/Library/Application Support/RetroArch/cores/mgba_libretro.dylib");
        let rom = Path::new("/Volumes/Retro Drive/GBA/Metroid Fusion (USA).gba");
        let (prog, args) = expand_command(bin, "{bin} -f -L \"{core}\" \"{rom}\"", rom, Some(core)).unwrap();
        assert_eq!(prog, bin);
        assert_eq!(
            args,
            vec![
                "-f",
                "-L",
                "/Users/test/Library/Application Support/RetroArch/cores/mgba_libretro.dylib",
                "/Volumes/Retro Drive/GBA/Metroid Fusion (USA).gba",
            ]
        );
    }

    #[test]
    fn expands_pcsx2_template() {
        let bin = Path::new("/Applications/PCSX2.app/Contents/MacOS/PCSX2");
        let rom = Path::new("/Volumes/SSD/PS2/Shadow of the Colossus (USA).chd");
        let (prog, args) = expand_command(bin, "-fullscreen -batch \"{rom}\"", rom, None).unwrap();
        assert_eq!(prog, bin);
        assert_eq!(
            args,
            vec![
                "-fullscreen",
                "-batch",
                "/Volumes/SSD/PS2/Shadow of the Colossus (USA).chd"
            ]
        );
    }

    #[test]
    fn rejects_missing_placeholders_and_unclosed_quotes() {
        let bin = Path::new("/Applications/PCSX2.app/Contents/MacOS/PCSX2");
        let rom = Path::new("/tmp/game.iso");
        assert!(expand_command(bin, "-fullscreen -batch", rom, None)
            .unwrap_err()
            .contains("{rom}"));
        assert!(expand_command(bin, "-f -L \"{core}\" \"{rom}\"", rom, None)
            .unwrap_err()
            .contains("core"));
        assert!(expand_command(bin, "--exec=\"{rom}", rom, None).is_err());
    }

    #[test]
    fn shell_metacharacters_stay_inside_single_arg() {
        let bin = Path::new("/usr/local/bin/custom-emu");
        let rom = Path::new("/Volumes/SSD/Game; rm -rf $HOME $(id).iso");
        let (_, args) = expand_command(bin, "--run \"{rom}\"", rom, None).unwrap();
        assert_eq!(args.len(), 2);
        assert_eq!(args[1], "/Volumes/SSD/Game; rm -rf $HOME $(id).iso");
    }

    #[test]
    fn includes_custom_emulator_app_names() {
        let custom = vec![CustomEmulatorPreset {
            id: "azahar".into(),
            name: "Azahar".into(),
            binary_path: "/Applications/Azahar.app".into(),
            extensions: vec!["3ds".into()],
            args_template: "{bin} \"{rom}\"".into(),
        }];
        let names = emulator_app_names(&custom);
        assert!(names.contains(&"Dolphin".to_string()));
        assert!(names.contains(&"PCSX2".to_string()));
        assert!(names.contains(&"Ryujinx".to_string()));
        assert!(names.contains(&"RetroArch".to_string()));
        assert!(names.contains(&"Azahar".to_string()));
    }
}
