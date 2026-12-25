use crate::crossover::locator::home;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub fn item(path: &Path, selected: bool) -> Option<Value> {
    if !path.is_absolute() || path.extension()? != "app" || !path.is_dir() {
        return None;
    }
    let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
    let dict = info.as_dictionary()?;
    let field = |key: &str| dict.get(key).and_then(|v| v.as_string());
    let title = path.file_stem()?.to_str()?;
    let id = field("CFBundleIdentifier");
    if !selected
        && !matches!(
            title,
            "Roblox"
                | "Minecraft"
                | "Minecraft Launcher"
                | "League of Legends"
                | "World of Warcraft"
                | "Hades"
                | "Stardew Valley"
                | "osu!"
                | "The Sims 4"
        )
        && !field("LSApplicationCategoryType").is_some_and(|s| s.ends_with("games"))
    {
        return None;
    }
    Some(
        json!({"id":format!("mac:{}",id.unwrap_or(path.to_str()?)),"title":title,"kind":"macos_native","subtitle":"macOS Native","artwork":{},"nativeMeta":{"appPath":path,"bundleId":id}}),
    )
}
pub fn scan(paths: Vec<PathBuf>) -> Vec<Value> {
    let mounted = crate::storage::volumes::mounted_volumes();
    let mut games: Vec<_> = paths
        .iter()
        .filter_map(|p| {
            if let Some(v) = item(p, true) {
                return Some(v);
            }
            if !p.exists() && p.is_absolute() && p.extension().is_some_and(|e| e == "app") {
                // Keep external-drive entries handled by volumes::restore instead.
                if let Some(drive) = crate::storage::volumes::drive(p) {
                    if !mounted.iter().any(|m| m == drive) {
                        return None;
                    }
                }
                let title = p.file_stem()?.to_str()?;
                return Some(json!({
                    "id": format!("mac:{}", p.to_string_lossy()),
                    "title": title,
                    "kind": "macos_native",
                    "subtitle": "macOS Native",
                    "artwork": {},
                    "appMissing": true,
                    "nativeMeta": { "appPath": p }
                }));
            }
            None
        })
        .collect();
    for dir in [PathBuf::from("/Applications"), home().join("Applications")] {
        for f in fs::read_dir(dir).into_iter().flatten().flatten() {
            if let Some(v) = item(&f.path(), false) {
                if !games.iter().any(|g| g["id"] == v["id"]) {
                    games.push(v)
                }
            }
        }
    }
    games
}
pub async fn open(flag: &str, path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("Path unavailable".into());
    }
    if tokio::process::Command::new("/usr/bin/open")
        .arg(flag)
        .arg(path)
        .status()
        .await
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("macOS could not open this item".into())
    }
}
