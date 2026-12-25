use super::vdf_parser::parse;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub(crate) fn dosdevices(bottle: &Path, win: &str) -> Option<PathBuf> {
    let path = win.replace('\\', "/");
    let (drive, rest) = path.split_once(":/")?;
    if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let mut root = bottle
        .join("dosdevices")
        .join(format!("{}:", drive.to_ascii_lowercase()))
        .canonicalize()
        .ok()?;
    for part in rest.split('/') {
        if part == ".." {
            return None;
        }
        root.push(part)
    }
    Some(root)
}
fn manifest(dir: &Path, path: &Path, bottle: Option<&str>) -> Option<Value> {
    let v = parse(&fs::read_to_string(path).ok()?).ok()?;
    let a = v.get("AppState")?;
    let id = a.field("appid")?.parse::<u32>().ok()?.to_string();
    let title = a.field("name")?;
    let lower = title.to_lowercase();
    if id == "228980" || lower.contains("proton") || lower.contains("steam linux runtime") {
        return None;
    }
    let folder = a.field("installdir")?;
    if folder.contains(['/', '\\']) || matches!(folder, "." | ".." | "") {
        return None;
    }
    let install = dir.join("common").join(folder);
    let app_state = super::state::parse_app_state(a);
    let mut item = json!({
        "title": title,
        "lastUsedUnix": app_state.last_played,
        "steamState": app_state,
        "artwork": {}
    });
    if let Some(name) = bottle {
        item["id"] = json!(format!("cx:{name}:{id}"));
        item["kind"] = json!("crossover_steam");
        item["subtitle"] = json!(name);
        item["crossoverMeta"] = json!({"appId":id,"bottleName":name,"installDir":install,"sizeOnDiskBytes":a.field("SizeOnDisk").and_then(|s|s.parse::<u64>().ok()).unwrap_or(0)});
    } else {
        if !install.is_dir()
            || a.field("StateFlags")
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|flags| flags & 4 == 0)
        {
            return None;
        }
        // A library may be shared with Windows. Keep games with a Mac bundle
        // or a standalone Mach-O executable, never a Windows-only depot.
        let mut app = None;
        let mut executable = false;
        for entry in walkdir::WalkDir::new(&install)
            .max_depth(3)
            .into_iter()
            .flatten()
        {
            let p = entry.path();
            if p.extension().is_some_and(|x| x == "app") && p.join("Contents/Info.plist").is_file()
            {
                app = Some(p.to_owned());
                break;
            }
            if entry.depth() == 1 && entry.file_type().is_file() {
                use std::{io::Read, os::unix::fs::PermissionsExt};
                let mut header = [0u8; 4];
                if entry
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
                    && fs::File::open(p)
                        .and_then(|mut f| f.read_exact(&mut header))
                        .is_ok()
                    && matches!(
                        u32::from_be_bytes(header),
                        0xcffaedfe | 0xcafebabe | 0xcafebabf
                    )
                {
                    executable = true
                }
            }
        }
        if app.is_none() && !executable {
            return None;
        }
        let bundle = app
            .as_ref()
            .and_then(|p| plist::Value::from_file(p.join("Contents/Info.plist")).ok())
            .and_then(|v| {
                v.as_dictionary()?
                    .get("CFBundleIdentifier")?
                    .as_string()
                    .map(String::from)
            });
        item["id"] = json!(format!("mac:steam:{id}"));
        item["kind"] = json!("macos_native");
        item["subtitle"] = json!("Steam · macOS");
        item["nativeMeta"] =
            json!({"appPath":app,"bundleId":bundle,"steamAppId":id,"installDir":install});
    }
    Some(item)
}
pub fn scan(bottle: &Path, name: &str) -> Vec<Value> {
    let roots = ["Program Files (x86)/Steam", "Program Files/Steam", "Steam"]
        .map(|base| bottle.join("drive_c").join(base));
    collect(roots, Some(name), |s| dosdevices(bottle, s))
}
pub fn native(steam: PathBuf) -> Vec<Value> {
    collect([steam], None, |s| {
        Path::new(s).is_absolute().then(|| PathBuf::from(s))
    })
}
pub(crate) fn steamapps_dirs(
    roots: impl IntoIterator<Item = PathBuf>,
    resolve: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = vec![];
    for steam in roots {
        dirs.push(steam.join("steamapps"));
        for file in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            if let Some(v) = fs::read_to_string(steam.join(file))
                .ok()
                .and_then(|s| parse(&s).ok())
            {
                if let Some(folders) = v.get("libraryfolders") {
                    for (key, val) in folders.entries() {
                        if key.parse::<usize>().is_err() {
                            continue;
                        }
                        if let Some(root) = val.field("path").or(val.text()).and_then(&resolve) {
                            dirs.push(root.join("steamapps"))
                        }
                    }
                }
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    dirs
}
fn collect(
    roots: impl IntoIterator<Item = PathBuf>,
    name: Option<&str>,
    resolve: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<Value> {
    let dirs = steamapps_dirs(roots, resolve);
    let mut games = vec![];
    for dir in dirs {
        for f in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = f.file_name();
            let n = n.to_string_lossy();
            if n.starts_with("appmanifest_") && n.ends_with(".acf") {
                if let Some(game) = manifest(&dir, &f.path(), name) {
                    games.push(game)
                }
            }
        }
    }
    games.sort_by_key(|g| g["id"].to_string());
    games.dedup_by(|a, b| a["id"] == b["id"]);
    games
}

pub fn remove_shortcuts(items: &mut Vec<Value>) {
    let mut dirs = vec![];
    let mut ids = std::collections::HashSet::new();
    let mut bundles = std::collections::HashSet::new();
    for item in items.iter() {
        if let Some(id) = item["nativeMeta"]["steamAppId"].as_str() {
            ids.insert(id.to_owned());
            if let Some(bundle) = item["nativeMeta"]["bundleId"]
                .as_str()
                .filter(|b| !b.is_empty())
            {
                bundles.insert(bundle.to_owned());
            }
            if let Some(dir) = item["nativeMeta"]["installDir"].as_str() {
                dirs.push(PathBuf::from(dir))
            }
        }
    }
    items.retain(|item| {
        let meta = &item["nativeMeta"];
        if !meta["steamAppId"].is_null() {
            return true;
        }
        let Some(path) = meta["appPath"].as_str().map(Path::new) else {
            return true;
        };
        if meta["bundleId"]
            .as_str()
            .is_some_and(|b| bundles.contains(b))
            || dirs.iter().any(|dir| path.starts_with(dir))
        {
            return false;
        }
        let shortcut = path.join("Contents/MacOS/run.sh");
        if !shortcut.is_symlink()
            && shortcut
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 8192)
        {
            if let Ok(text) = fs::read_to_string(shortcut) {
                return !text
                    .split_whitespace()
                    .filter_map(|t| t.trim_matches('"').strip_prefix("steam://run/"))
                    .any(|id| ids.contains(id));
            }
        }
        true
    })
}
fn steam_args(id: &str) -> Result<[String; 3], String> {
    let app = id.parse::<u32>().map_err(|_| "Invalid Steam AppID")?;
    Ok([
        "-b".into(),
        "com.valvesoftware.steam".into(),
        format!("steam://run/{app}"),
    ])
}
pub async fn launch_native(id: &str) -> Result<(), String> {
    if tokio::process::Command::new("/usr/bin/open")
        .args(steam_args(id)?)
        .status()
        .await
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("Could not open Steam for macOS.".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn mac_libraries_and_shortcuts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("steamapps");
        let ext = tmp.path().join("My cute SSD");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("libraryfolders.vdf"),
            format!(
                r#"libraryfolders {{1 {{ path "{}" }} 2 "{}" }}"#,
                ext.display(),
                ext.display()
            ),
        )
        .unwrap();
        for (root, id, flags) in [
            (&dir, 1, 4),
            (&ext.join("steamapps"), 2, 6),
            (&ext.join("steamapps"), 3, 1),
            (&ext.join("steamapps"), 1, 4),
        ] {
            let info = root.join(format!("common/game{id}/game.app/Contents"));
            fs::create_dir_all(&info).unwrap();
            fs::write(info.join("Info.plist"), "").unwrap();
            fs::write(root.join(format!("appmanifest_{id}.acf")),format!(r#"AppState {{ appid {id} name "Game {id}" StateFlags {flags} installdir game{id} }}"#)).unwrap()
        }
        let mut items = native(tmp.path().into());
        assert_eq!(items.len(), 2);
        assert_eq!(items[1]["nativeMeta"]["steamAppId"], "2");
        let link = tmp.path().join("shortcut.app");
        fs::create_dir_all(link.join("Contents/MacOS")).unwrap();
        fs::write(link.join("Contents/MacOS/run.sh"), "open steam://run/2").unwrap();
        items.push(json!({"nativeMeta":{"appPath":link}}));
        remove_shortcuts(&mut items);
        assert_eq!(items.len(), 2);
        assert_eq!(
            steam_args("391540").unwrap(),
            ["-b", "com.valvesoftware.steam", "steam://run/391540"]
        );
        assert!(steam_args("5/other").is_err())
    }
    #[test]
    fn dosdevices_external_and_filter() {
        let t = tempfile::tempdir().unwrap();
        let b = t.path();
        fs::create_dir(b.join("dosdevices")).unwrap();
        symlink("../drive_c", b.join("dosdevices/c:")).unwrap();
        symlink("/", b.join("dosdevices/z:")).unwrap();
        let dir = b.join("drive_c/Steam/steamapps");
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            dosdevices(b, r"C:\Steam").unwrap(),
            b.canonicalize().unwrap().join("drive_c/Steam")
        );
        assert_eq!(
            dosdevices(b, r"Z:\Volumes\SSD").unwrap(),
            PathBuf::from("/Volumes/SSD")
        );
        assert!(dosdevices(b, r"D:\Games").is_none());
        let ext = b.join("My SSD/steamapps");
        fs::create_dir_all(&ext).unwrap();
        symlink(b, b.join("dosdevices/e:")).unwrap();
        fs::write(
            dir.join("libraryfolders.vdf"),
            r#"libraryfolders {1 { path "E:\\My SSD" }}"#,
        )
        .unwrap();
        for (id, title) in [
            (1, "Game"),
            (2, "Proton 6"),
            (3, "Steam Linux Runtime"),
            (228980, "Tools"),
        ] {
            fs::write(
                ext.join(format!("appmanifest_{id}.acf")),
                format!("AppState {{appid {id} name \"{title}\" installdir Game}}"),
            )
            .unwrap()
        }
        let games = scan(b, "Steam");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0]["title"], "Game")
    }
}
