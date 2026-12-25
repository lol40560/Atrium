use serde_json::{json, Value};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
pub fn drive(path: &Path) -> Option<&str> {
    let mut parts = path.strip_prefix("/Volumes").ok()?.components();
    let Component::Normal(name) = parts.next()? else {
        return None;
    };
    if parts.any(|c| c == Component::ParentDir) {
        return None;
    }
    name.to_str()
}
#[tauri::command]
pub fn mounted_volumes() -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}
pub fn location(item: &Value) -> Option<&Path> {
    item["movieMeta"]["filePath"]
        .as_str()
        .or(item["emulatorMeta"]["romPath"].as_str())
        .or(item["crossoverMeta"]["installDir"].as_str())
        .or(item["nativeMeta"]["installDir"].as_str())
        .or(item["nativeMeta"]["appPath"].as_str())
        .map(Path::new)
}
// Snapshots are for presentation only. Never add disconnected entries to the launch registry.
pub fn restore(
    items: &mut Vec<Value>,
    snapshot: &Path,
    folders: Option<&[PathBuf]>,
    mounted: &[String],
) {
    let old: Vec<Value> = fs::read(snapshot)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let online = |drive: &str| mounted.iter().any(|n| n == drive);
    for mut item in old.iter().cloned() {
        let Some(path) = location(&item) else {
            continue;
        };
        let Some(name) = drive(path) else { continue };
        if online(name)
            || folders.is_some_and(|roots| !roots.iter().any(|r| path.starts_with(r)))
            || items.iter().any(|v| v["id"] == item["id"])
        {
            continue;
        }
        item["offlineDrive"] = json!(name);
        items.push(item);
    }
    let mut external = vec![];
    for item in items.iter_mut() {
        if let Some(name) = location(item).and_then(drive) {
            if !online(name) {
                item["offlineDrive"] = json!(name)
            }
            external.push(item.clone())
        }
    }
    if external != old {
        let _ = super::write(snapshot, &external);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_paths() {
        assert_eq!(
            drive(Path::new("/Volumes/My cute SSD/SteamLibrary/game")),
            Some("My cute SSD")
        );
        for path in ["/Volumes", "/Volumes2/A", "/Volumes/D/../B", "/Users/a"] {
            assert!(drive(Path::new(path)).is_none())
        }
    }
    #[test]
    fn unplug_and_reconnect() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("movies.json");
        let entry =
            json!({"id":"film","movieMeta":{"filePath":"/Volumes/SSD/Movies/A.mkv"},"title":"A"});
        let roots = [PathBuf::from("/Volumes/SSD/Movies")];
        let mut items = vec![entry.clone()];
        restore(&mut items, &file, Some(&roots), &["SSD".into()]);
        items.clear();
        restore(&mut items, &file, Some(&roots), &[]);
        assert_eq!(items[0]["offlineDrive"], "SSD");
        items = vec![entry.clone()];
        restore(&mut items, &file, Some(&roots), &["SSD".into()]);
        assert_eq!(items, vec![entry]);
        items.clear();
        restore(&mut items, &file, Some(&[]), &[]);
        assert!(items.is_empty());
    }
    #[test]
    fn rom_external_volume_offline_and_restore() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("external-roms.json");
        let entry = json!({
            "id": "emu:ps2:abc123",
            "kind": "emulator_rom",
            "title": "Shadow of the Colossus",
            "emulatorMeta": {
                "platform": "ps2",
                "emulatorId": "pcsx2",
                "romPath": "/Volumes/RetroSSD/PS2/Game.iso",
                "fileSizeBytes": 1000
            }
        });
        let roots = [PathBuf::from("/Volumes/RetroSSD/PS2")];
        let mut items = vec![entry.clone()];
        restore(&mut items, &file, Some(&roots), &["RetroSSD".into()]);
        assert!(items[0]["offlineDrive"].is_null());
        items.clear();
        restore(&mut items, &file, Some(&roots), &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["offlineDrive"], "RetroSSD");
        items = vec![entry.clone()];
        restore(&mut items, &file, Some(&roots), &["RetroSSD".into()]);
        assert_eq!(items, vec![entry]);
    }
}
