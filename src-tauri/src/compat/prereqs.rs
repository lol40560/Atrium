use crate::compat::sniffer;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrereqItem {
    pub id: String,
    pub name: String,
    pub status: String,      // "missing" | "bundled" | "installed"
    pub action_kind: String, // "run_bundled" | "open_crossover" | "install_rosetta" | "open_download"
    pub installer_path: Option<String>,
    pub download_url: Option<String>,
    pub note: String,
}

pub const TEMURIN_JRE_URL: &str =
    "https://adoptium.net/temurin/releases/?os=mac&arch=aarch64&package=jre";

pub fn silent_flags_for_installer(path: &Path) -> Vec<&'static str> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.contains("vc_redist") || name.contains("vcredist") || name.contains("prereq") {
        vec!["/passive", "/norestart"]
    } else if name == "dxsetup.exe" || name.contains("dxwebsetup") {
        vec!["/silent"]
    } else {
        vec![]
    }
}

fn find_bundled_installers(install_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let roots = [
        install_dir.join("_CommonRedist"),
        install_dir.join("Redist"),
        install_dir.join("Engine/Extras/Redist"),
    ];
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&root)
            .max_depth(4)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !name.ends_with(".exe") {
                continue;
            }
            let kind = if name.contains("vc_redist") || name.contains("vcredist") {
                if name.contains("x64") || !name.contains("x86") {
                    "vcredist_x64"
                } else {
                    "vcredist_x86"
                }
            } else if name == "dxsetup.exe" || name.contains("dxwebsetup") {
                "directx"
            } else if name.contains("prereqsetup") {
                "ue_prereq"
            } else if name.starts_with("ndp") || name.contains("dotnet") {
                "dotnet"
            } else if name.contains("oalinst") {
                "openal"
            } else {
                continue;
            };
            if !found.iter().any(|(k, _)| k == kind) {
                found.push((kind.to_owned(), path.to_path_buf()));
            }
        }
    }
    found
}

fn dll_exists(bottle_path: &Path, dll: &str) -> bool {
    let sys32 = bottle_path.join("drive_c/windows/system32");
    if sys32.join(dll).is_file() {
        return true;
    }
    let target = dll.to_ascii_lowercase();
    if let Ok(entries) = std::fs::read_dir(&sys32) {
        return entries.filter_map(Result::ok).any(|e| {
            e.file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                == target
        });
    }
    false
}

fn app_uses_java(item: &Value, app_path: Option<&Path>) -> bool {
    let title = item["title"].as_str().unwrap_or("").to_ascii_lowercase();
    let bundle_id = item["nativeMeta"]["bundleId"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    if title.contains("minecraft")
        || title.contains("prism launcher")
        || bundle_id.contains("minecraft")
        || bundle_id.contains("prismlauncher")
        || bundle_id.contains("java")
    {
        return true;
    }
    if let Some(app) = app_path {
        for sub in ["Contents/Java", "Contents/Resources"] {
            let dir = app.join(sub);
            if !dir.is_dir() {
                continue;
            }
            let has_jar = WalkDir::new(dir)
                .max_depth(2)
                .into_iter()
                .filter_map(Result::ok)
                .any(|e| {
                    e.file_type().is_file()
                        && e.path()
                            .extension()
                            .and_then(|x| x.to_str())
                            .is_some_and(|x| x.eq_ignore_ascii_case("jar"))
                });
            if has_jar {
                return true;
            }
        }
    }
    false
}

fn rosetta_installed() -> bool {
    Path::new("/Library/Apple/usr/share/rosetta/rosetta").exists()
        || Path::new("/usr/libexec/rosetta/oahd").exists()
}

fn java_installed() -> bool {
    std::process::Command::new("/usr/libexec/java_home")
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn detect_prerequisites(item: &Value, bottle_path: Option<&Path>) -> Vec<PrereqItem> {
    let kind = item["kind"].as_str().unwrap_or("");
    let mut out = Vec::new();

    if kind == "crossover_steam" {
        let Some(install_str) = item["crossoverMeta"]["installDir"].as_str() else {
            return out;
        };
        let install_dir = Path::new(install_str);
        let bundled = find_bundled_installers(install_dir);
        let find_bundled = |id: &str| -> Option<PathBuf> {
            bundled
                .iter()
                .find(|(k, _)| k == id)
                .map(|(_, p)| p.clone())
        };

        if let Some(bp) = bottle_path {
            let has_vc = dll_exists(bp, "vcruntime140.dll") && dll_exists(bp, "msvcp140.dll");
            let vc_path = find_bundled("vcredist_x64").or_else(|| find_bundled("vcredist_x86"));
            if !has_vc || vc_path.is_some() {
                let (status, action_kind, installer_path, note) = if !has_vc {
                    if let Some(ref p) = vc_path {
                        (
                            "missing",
                            "run_bundled",
                            Some(p.to_string_lossy().into_owned()),
                            "Visual C++ runtime DLLs are missing in this bottle. Run the game's bundled installer.".into(),
                        )
                    } else {
                        (
                            "missing",
                            "open_crossover",
                            None,
                            "Install \"Microsoft Visual C++ Redistributable\" inside CrossOver for this bottle.".into(),
                        )
                    }
                } else {
                    (
                        "bundled",
                        "run_bundled",
                        vc_path.map(|p| p.to_string_lossy().into_owned()),
                        "Bundled Visual C++ installer included with this game if launch fails.".into(),
                    )
                };
                out.push(PrereqItem {
                    id: "vcredist".into(),
                    name: "Visual C++ Redistributable".into(),
                    status: status.into(),
                    action_kind: action_kind.into(),
                    installer_path,
                    download_url: None,
                    note,
                });
            }

            let has_dx = dll_exists(bp, "d3dcompiler_47.dll") && dll_exists(bp, "xinput1_3.dll");
            let dx_path = find_bundled("directx");
            if !has_dx || dx_path.is_some() {
                let (status, action_kind, installer_path, note) = if !has_dx {
                    if let Some(ref p) = dx_path {
                        (
                            "missing",
                            "run_bundled",
                            Some(p.to_string_lossy().into_owned()),
                            "DirectX helper DLLs are missing in this bottle. Run the bundled DirectX installer.".into(),
                        )
                    } else {
                        (
                            "missing",
                            "open_crossover",
                            None,
                            "Install \"DirectX for Modern Games\" inside CrossOver for this bottle.".into(),
                        )
                    }
                } else {
                    (
                        "bundled",
                        "run_bundled",
                        dx_path.map(|p| p.to_string_lossy().into_owned()),
                        "Bundled DirectX runtime installer available for first-time setup.".into(),
                    )
                };
                out.push(PrereqItem {
                    id: "directx".into(),
                    name: "DirectX Runtime".into(),
                    status: status.into(),
                    action_kind: action_kind.into(),
                    installer_path,
                    download_url: None,
                    note,
                });
            }
        }

        for (k, p) in bundled {
            let (name, note) = match k.as_str() {
                "ue_prereq" => (
                    "Unreal Engine Prerequisites",
                    "Official Unreal prerequisite bundle included with this game.",
                ),
                "dotnet" => (
                    ".NET Runtime",
                    "Bundled .NET installer included with this game.",
                ),
                "openal" => (
                    "OpenAL Audio Runtime",
                    "Bundled OpenAL audio installer included with this game.",
                ),
                _ => continue,
            };
            out.push(PrereqItem {
                id: k,
                name: name.into(),
                status: "bundled".into(),
                action_kind: "run_bundled".into(),
                installer_path: Some(p.to_string_lossy().into_owned()),
                download_url: None,
                note: note.into(),
            });
        }
    } else if kind == "macos_native" {
        let app_path = item["nativeMeta"]["appPath"].as_str().map(Path::new);
        let install_dir = item["nativeMeta"]["installDir"].as_str().map(Path::new);
        let sniff = sniffer::sniff_macos_app(app_path, install_dir);
        let needs_rosetta = sniff
            .arch
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case("x86_64"));
        if needs_rosetta && !rosetta_installed() {
            out.push(PrereqItem {
                id: "rosetta2".into(),
                name: "Rosetta 2".into(),
                status: "missing".into(),
                action_kind: "install_rosetta".into(),
                installer_path: None,
                download_url: None,
                note: "Required to run this Intel (x86_64) macOS app on Apple Silicon.".into(),
            });
        }
        if app_uses_java(item, app_path) && !java_installed() {
            out.push(PrereqItem {
                id: "java_jre".into(),
                name: "Java Runtime (Temurin)".into(),
                status: "missing".into(),
                action_kind: "open_download".into(),
                installer_path: None,
                download_url: Some(TEMURIN_JRE_URL.into()),
                note: "Java runtime was not detected. Download the official Apple Silicon Temurin JRE.".into(),
            });
        }
    }

    out
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let Ok(parsed) = tauri::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    matches!(
        host.as_str(),
        "adoptium.net" | "www.adoptium.net" | "learn.microsoft.com" | "aka.ms"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_silent_flags_for_known_installers() {
        assert_eq!(
            silent_flags_for_installer(Path::new("/tmp/vc_redist.x64.exe")),
            vec!["/passive", "/norestart"]
        );
        assert_eq!(
            silent_flags_for_installer(Path::new("/tmp/UE4PrereqSetup_x64.exe")),
            vec!["/passive", "/norestart"]
        );
        assert_eq!(
            silent_flags_for_installer(Path::new("/tmp/DXSETUP.exe")),
            vec!["/silent"]
        );
        assert!(silent_flags_for_installer(Path::new("/tmp/custom_setup.exe")).is_empty());
    }

    #[test]
    fn detects_bundled_commonredist_and_missing_system32_dlls() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Game");
        let vc_dir = game.join("_CommonRedist/vcredist/2022");
        let dx_dir = game.join("_CommonRedist/DirectX/Jun2010");
        std::fs::create_dir_all(&vc_dir).unwrap();
        std::fs::create_dir_all(&dx_dir).unwrap();
        std::fs::write(vc_dir.join("vc_redist.x64.exe"), b"MZ").unwrap();
        std::fs::write(dx_dir.join("DXSETUP.exe"), b"MZ").unwrap();

        let bottle = tmp.path().join("Bottle");
        let sys32 = bottle.join("drive_c/windows/system32");
        std::fs::create_dir_all(&sys32).unwrap();
        // Present only DirectX DLLs, leave VC++ missing.
        std::fs::write(sys32.join("d3dcompiler_47.dll"), b"MZ").unwrap();
        std::fs::write(sys32.join("xinput1_3.dll"), b"MZ").unwrap();

        let item = json!({
            "id": "cx:Steam:123",
            "kind": "crossover_steam",
            "title": "Test Game",
            "crossoverMeta": {
                "appId": "123",
                "bottleName": "Bottle",
                "installDir": game.to_string_lossy()
            }
        });
        let found = detect_prerequisites(&item, Some(&bottle));
        let vc = found.iter().find(|p| p.id == "vcredist").unwrap();
        assert_eq!(vc.status, "missing");
        assert_eq!(vc.action_kind, "run_bundled");
        assert!(vc.installer_path.as_deref().unwrap().contains("vc_redist.x64.exe"));

        let dx = found.iter().find(|p| p.id == "directx").unwrap();
        assert_eq!(dx.status, "bundled");
        assert_eq!(dx.action_kind, "run_bundled");
    }

    #[test]
    fn validates_download_url_allowlist() {
        assert!(is_allowed_download_url(TEMURIN_JRE_URL));
        assert!(is_allowed_download_url("https://aka.ms/vs/17/release/vc_redist.x64.exe"));
        assert!(!is_allowed_download_url("http://adoptium.net/file"));
        assert!(!is_allowed_download_url("https://evil.example.com/setup.exe"));
    }
}
