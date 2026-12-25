use super::presets::{builtin_extensions, platform_default_extensions, CustomEmulatorPreset};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    sync::LazyLock,
};
use walkdir::WalkDir;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RomFolderConfig {
    pub id: String,
    pub path: PathBuf,
    pub platform: String,
    pub emulator_id: String,
    pub core_path: Option<PathBuf>,
}

static DISC_PAREN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\(\s*(?:(?:disc|disk|cd)\s*(\d+(?:\s*of\s*\d+)?|side\s*[ab])|side\s*([ab]))\s*\)")
        .unwrap()
});
static BRACKET_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());
static PAREN_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^)]*)\)").unwrap());
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static VERSION_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:rev\.?\s*[a-z0-9.]+|v\d+(?:\.\d+)*[a-z]?|ver\.?\s*\d+(?:\.\d+)*[a-z]?)$").unwrap());
static DISC_INNER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:disc|disk|cd)\s*(?:\d+(?:\s*of\s*\d+)?|side\s*[ab])$|^side\s*[ab]$").unwrap());
static RELEASE_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:beta|proto|alpha|demo|sample|unl|alt|kiosk|rerelease|virtual console|switch online|sgb enhanced|gb compatible|np|gamecube|ps2|wii|3ds virtual console|wii u virtual console|pirate|aftermarket|promo|debug|preview|bonus|limited|edition|nintendo|sony|sega|europe|usa|japan|world|asia|korea|taiwan|china|australia|brazil|canada|france|germany|italy|spain|sweden|netherlands|uk|ntsc(?:-[uj])?|pal|unknown)(?:\s*\d+)?$").unwrap()
});
static LANG_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[a-z]{2}(?:-[a-z]{2})?(?:\+[a-z]{2})?$").unwrap());
static REGION_TOKENS: &[&str] = &[
    "usa", "japan", "europe", "world", "asia", "korea", "taiwan", "china", "australia", "brazil",
    "canada", "france", "germany", "italy", "spain", "sweden", "netherlands", "uk", "england",
    "hong kong", "scandinavia", "nordic", "latin america", "ntsc", "ntsc-u", "ntsc-j", "pal",
    "unknown", "russia", "poland", "portugal", "greece", "denmark", "norway", "finland",
];

fn is_strippable_paren(inner: &str) -> bool {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return true;
    }
    if VERSION_TAG.is_match(trimmed) || DISC_INNER.is_match(trimmed) || RELEASE_TAG.is_match(trimmed)
    {
        return true;
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return true;
    }
    // Check if every comma-separated token is a known region or 2-letter ISO language code.
    parts.iter().all(|part| {
        let lower = part.to_ascii_lowercase();
        REGION_TOKENS.contains(&lower.as_str()) || LANG_CODE.is_match(part)
    })
}

pub fn clean_rom_title(stem: &str) -> (String, Option<String>) {
    let normalized_stem = if !stem.contains(' ') && stem.contains('_') {
        stem.replace('_', " ")
    } else {
        stem.to_string()
    };

    let mut disc: Option<String> = None;
    if let Some(caps) = DISC_PAREN.captures(&normalized_stem) {
        if let Some(m) = caps.get(1) {
            let val = m.as_str().trim();
            let lower = val.to_ascii_lowercase();
            disc = Some(if lower.starts_with("side") {
                let letter = val.chars().last().unwrap_or('A').to_ascii_uppercase();
                format!("Side {letter}")
            } else {
                format!("Disc {}", WHITESPACE.replace_all(&val.replace("OF", "of").replace("Of", "of"), " "))
            });
        } else if let Some(m) = caps.get(2) {
            let letter = m.as_str().trim().to_ascii_uppercase();
            disc = Some(format!("Side {letter}"));
        }
    }

    // Strip GoodTools/dump square bracket tags like [!], [b1], [T+Eng].
    let without_brackets = BRACKET_TAG.replace_all(&normalized_stem, "");

    // Strip recognized No-Intro / Redump parenthesis tags while keeping meaningful subtitle parens.
    let without_tags = PAREN_TAG.replace_all(&without_brackets, |caps: &regex::Captures| {
        let inner = caps.get(1).map_or("", |m| m.as_str());
        if is_strippable_paren(inner) {
            String::new()
        } else {
            caps.get(0).map_or("", |m| m.as_str()).to_string()
        }
    });

    let collapsed = WHITESPACE.replace_all(&without_tags, " ");
    let cleaned = collapsed
        .trim()
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.'))
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '_' | '.'))
        .to_string();

    if cleaned.is_empty() {
        (stem.trim().to_string(), disc)
    } else {
        (cleaned, disc)
    }
}

fn folder_extensions(folder: &RomFolderConfig, custom: &[CustomEmulatorPreset]) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Some(exts) = builtin_extensions(&folder.emulator_id) {
        for ext in exts {
            set.insert(ext.to_ascii_lowercase());
        }
    } else if let Some(preset) = custom
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&folder.emulator_id))
    {
        for ext in &preset.extensions {
            let clean = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            if !clean.is_empty() {
                set.insert(clean);
            }
        }
    }
    if set.is_empty() {
        for ext in platform_default_extensions(&folder.platform) {
            set.insert((*ext).to_string());
        }
    }
    set
}

fn hash_id(path: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(path.as_bytes()));
    digest[..16].to_string()
}

pub fn scan(folders: &[RomFolderConfig], custom_presets: &[CustomEmulatorPreset]) -> Vec<Value> {
    let mut items = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut visited_dirs = HashSet::new();

    for folder in folders {
        if !folder.path.is_absolute() || !folder.path.is_dir() {
            continue;
        }
        let exts = folder_extensions(folder, custom_presets);
        let root = folder.path.canonicalize().unwrap_or_else(|_| folder.path.clone());
        let platform = folder.platform.trim().to_ascii_lowercase();
        let emulator_id = folder.emulator_id.trim().to_string();

        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.') {
                    return false;
                }
                !e.file_type().is_dir() || visited_dirs.insert(e.path().to_owned())
            })
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.into_path();
            let Some(path_str) = path.to_str() else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !exts.contains(&ext) {
                continue;
            }
            let id = format!("emu:{platform}:{}", hash_id(path_str));
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(path_str);
            let (title, disc_subtitle) = clean_rom_title(stem);
            let file_size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let mut emu_meta = json!({
                "platform": platform,
                "emulatorId": emulator_id,
                "romPath": path,
                "fileSizeBytes": file_size_bytes,
            });
            if let Some(core) = folder.core_path.as_ref().filter(|p| !p.as_os_str().is_empty()) {
                emu_meta["corePath"] = json!(core);
            }
            let mut item = json!({
                "id": id,
                "kind": "emulator_rom",
                "title": title,
                "artwork": {},
                "emulatorMeta": emu_meta,
            });
            if let Some(sub) = disc_subtitle {
                item["subtitle"] = json!(sub);
            }
            items.push(item);
        }
    }

    items.sort_by(|a, b| {
        let ta = a["title"].as_str().unwrap_or("").to_lowercase();
        let tb = b["title"].as_str().unwrap_or("").to_lowercase();
        ta.cmp(&tb).then_with(|| {
            let sa = a["subtitle"].as_str().unwrap_or("");
            let sb = b["subtitle"].as_str().unwrap_or("");
            sa.cmp(sb)
        })
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_nointro_redump_tags_and_preserves_disc() {
        assert_eq!(
            clean_rom_title("Final Fantasy X (USA) (En,Fr,De,Es,It) (Rev 1) [!]"),
            ("Final Fantasy X".into(), None)
        );
        assert_eq!(
            clean_rom_title("Metal Gear Solid (USA) (Disc 1) (v1.1)"),
            ("Metal Gear Solid".into(), Some("Disc 1".into()))
        );
        assert_eq!(
            clean_rom_title("Chrono Trigger (Japan) (Rev A) [T+Eng]"),
            ("Chrono Trigger".into(), None)
        );
        assert_eq!(
            clean_rom_title("The Legend of Zelda - The Wind Waker (USA, Europe) (v1.02) (Disc 2 of 2)"),
            (
                "The Legend of Zelda - The Wind Waker".into(),
                Some("Disc 2 of 2".into())
            )
        );
        assert_eq!(
            clean_rom_title("Super_Mario_World_(USA)_[!]"),
            ("Super Mario World".into(), None)
        );
        assert_eq!(
            clean_rom_title("Pokemon - Emerald Version (USA, Europe)"),
            ("Pokemon - Emerald Version".into(), None)
        );
        assert_eq!(
            clean_rom_title("Shenmue (USA) (Side A)"),
            ("Shenmue".into(), Some("Side A".into()))
        );
        assert_eq!(
            clean_rom_title("Castlevania - Symphony of the Night (Director's Cut) (USA)"),
            ("Castlevania - Symphony of the Night (Director's Cut)".into(), None)
        );
    }

    #[test]
    fn scans_rom_folder_by_preset_extensions() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Wind Waker (USA) (Rev 1).rvz"), b"abcd").unwrap();
        fs::write(dir.path().join("Melee (USA) (v1.02).iso"), b"123456").unwrap();
        fs::write(dir.path().join("notes.txt"), b"ignore").unwrap();
        fs::write(dir.path().join(".hidden.iso"), b"ignore").unwrap();

        let folders = vec![RomFolderConfig {
            id: "gc-1".into(),
            path: dir.path().to_path_buf(),
            platform: "gamecube".into(),
            emulator_id: "dolphin".into(),
            core_path: None,
        }];
        let items = scan(&folders, &[]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["title"], "Melee");
        assert_eq!(items[0]["emulatorMeta"]["fileSizeBytes"], 6);
        assert_eq!(items[1]["title"], "Wind Waker");
        assert_eq!(items[1]["emulatorMeta"]["fileSizeBytes"], 4);
        assert_eq!(items[1]["kind"], "emulator_rom");
        assert_eq!(items[1]["emulatorMeta"]["platform"], "gamecube");
    }
}
