use crate::crossover::locator::home;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};

const STEAM_TTL: Duration = Duration::from_secs(10 * 24 * 3600);
const PCGW_TTL: Duration = Duration::from_secs(10 * 24 * 3600);
const AWACY_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const AWACY_URL: &str =
    "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/HEAD/games.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedRecipe {
    pub app_id: String,
    pub title: String,
    pub tier: String,
    pub graphics_backend: String,
    pub sync_mode: String,
    #[serde(default)]
    pub rosetta_avx: bool,
    #[serde(default)]
    pub enable_metal_fx: bool,
    #[serde(default)]
    pub min_ram_gb: Option<u64>,
    #[serde(default)]
    pub recommended_ram_gb: Option<u64>,
    #[serde(default)]
    pub demanding_3d: bool,
    #[serde(default)]
    pub native_mac_available: bool,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub anti_cheat: Option<String>,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamStoreMeta {
    pub mac_native: bool,
    pub min_ram_gb: Option<u64>,
    pub recommended_ram_gb: Option<u64>,
    pub directx_version: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwacyEntry {
    pub name: String,
    pub status: String,
    #[serde(default)]
    pub anticieats: Vec<String>,
    #[serde(default)]
    pub anticheats: Vec<String>,
    #[serde(default)]
    pub store_ids: Option<AwacyStoreIds>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwacyStoreIds {
    pub steam: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwacyMatch {
    pub status: String,
    pub anti_cheat: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PcgwMeta {
    pub apis: Vec<String>,
    pub engines: Vec<String>,
}

static RECIPES: LazyLock<Vec<CuratedRecipe>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../resources/compat_recipes.json")).unwrap_or_default()
});
static LAST_STEAM_REQ: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_PCGW_REQ: Mutex<Option<Instant>> = Mutex::new(None);
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static RAM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:memory|ram)\s*[:\-]?\s*(\d+)\s*gb").unwrap());
static RAM_ALT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(\d+)\s*gb\s*(?:of\s+)?ram\b").unwrap());
static DX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)directx\s*[:\-]?\s*(?:version\s*)?(\d+)").unwrap());

fn cache_dir() -> PathBuf {
    home().join("Library/Caches/com.atrium.mac/compat")
}

fn read_cache<T: for<'de> Deserialize<'de>>(name: &str, ttl: Duration) -> Option<T> {
    let path = cache_dir().join(name);
    let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let age = SystemTime::now().duration_since(mtime).ok()?;
    if age > ttl {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_cache<T: Serialize>(name: &str, data: &T) {
    let dir = cache_dir();
    let path = dir.join(name);
    let _ = crate::storage::write(&path, data);
}

fn normalize_title(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

pub fn find_recipe(app_id: Option<&str>, title: &str) -> Option<&'static CuratedRecipe> {
    if let Some(id) = app_id.filter(|s| !s.is_empty()) {
        if let Some(r) = RECIPES.iter().find(|r| r.app_id == id) {
            return Some(r);
        }
    }
    let norm = normalize_title(title);
    if norm.is_empty() {
        return None;
    }
    RECIPES.iter().find(|r| normalize_title(&r.title) == norm)
}

fn strip_html(html: &str) -> String {
    TAG_RE.replace_all(html, " ").replace("&nbsp;", " ")
}

fn parse_ram_gb(text: &str) -> Option<u64> {
    RAM_RE
        .captures(text)
        .or_else(|| RAM_ALT_RE.captures(text))
        .and_then(|c| c.get(1)?.as_str().parse::<u64>().ok())
        .filter(|&gb| (1..=256).contains(&gb))
}

fn parse_dx(text: &str) -> Option<u32> {
    DX_RE
        .captures_iter(text)
        .filter_map(|c| c.get(1)?.as_str().parse::<u32>().ok())
        .filter(|&v| (9..=12).contains(&v))
        .max()
}

pub fn parse_steam_appdetails(val: &Value, app_id: &str) -> Option<SteamStoreMeta> {
    let entry = val.get(app_id)?;
    if entry.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let data = entry.get("data")?;
    let mac_native = data
        .get("platforms")
        .and_then(|p| p.get("mac"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let pc_req = data.get("pc_requirements");
    let min_text = pc_req
        .and_then(|r| r.get("minimum"))
        .and_then(|v| v.as_str())
        .map(strip_html)
        .unwrap_or_default();
    let rec_text = pc_req
        .and_then(|r| r.get("recommended"))
        .and_then(|v| v.as_str())
        .map(strip_html)
        .unwrap_or_default();

    let min_ram_gb = parse_ram_gb(&min_text);
    let recommended_ram_gb = parse_ram_gb(&rec_text).or(min_ram_gb);
    let directx_version = parse_dx(&rec_text).or_else(|| parse_dx(&min_text));

    Some(SteamStoreMeta {
        mac_native,
        min_ram_gb,
        recommended_ram_gb,
        directx_version,
    })
}

pub fn match_awacy(
    entries: &[AwacyEntry],
    title: &str,
    app_id: Option<&str>,
) -> Option<AwacyMatch> {
    let norm = normalize_title(title);
    let found = app_id
        .filter(|id| !id.is_empty())
        .and_then(|id| {
            entries.iter().find(|e| {
                e.store_ids
                    .as_ref()
                    .and_then(|s| s.steam.as_deref())
                    .is_some_and(|sid| sid == id)
            })
        })
        .or_else(|| {
            (!norm.is_empty())
                .then(|| entries.iter().find(|e| normalize_title(&e.name) == norm))
                .flatten()
        })?;
    let anti_cheat = found
        .anticheats
        .first()
        .or_else(|| found.anticieats.first())
        .cloned();
    Some(AwacyMatch {
        status: found.status.clone(),
        anti_cheat,
    })
}

async fn rate_wait_async(slot: &Mutex<Option<Instant>>, min_gap: Duration) {
    let wait = {
        let mut guard = slot.lock().unwrap();
        let wait = guard
            .map(|last| min_gap.saturating_sub(last.elapsed()))
            .unwrap_or(Duration::ZERO);
        *guard = Some(Instant::now() + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

pub fn cached_steam_store(app_id: &str) -> Option<SteamStoreMeta> {
    if app_id.parse::<u32>().is_err() {
        return None;
    }
    read_cache::<SteamStoreMeta>(&format!("steam_{app_id}.json"), STEAM_TTL)
}

pub async fn fetch_steam_store(app_id: &str, allow_network: bool) -> Option<SteamStoreMeta> {
    if let Some(cached) = cached_steam_store(app_id) {
        return Some(cached);
    }
    if !allow_network || app_id.parse::<u32>().is_err() {
        return None;
    }
    rate_wait_async(&LAST_STEAM_REQ, Duration::from_millis(350)).await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("Atrium/1.0 (macOS Game Launcher)")
        .build()
        .ok()?;
    let url = format!("https://store.steampowered.com/api/appdetails?appids={app_id}&l=english");
    let val: Value = client.get(url).send().await.ok()?.json().await.ok()?;
    let parsed = parse_steam_appdetails(&val, app_id)?;
    write_cache(&format!("steam_{app_id}.json"), &parsed);
    Some(parsed)
}

pub fn cached_awacy() -> Option<Vec<AwacyEntry>> {
    read_cache::<Vec<AwacyEntry>>("awacy_games.json", AWACY_TTL)
}

pub async fn fetch_awacy(allow_network: bool) -> Option<Vec<AwacyEntry>> {
    if let Some(cached) = cached_awacy() {
        return Some(cached);
    }
    if !allow_network {
        return None;
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent("Atrium/1.0 (macOS Game Launcher)")
        .build()
        .ok()?;
    let entries: Vec<AwacyEntry> = client.get(AWACY_URL).send().await.ok()?.json().await.ok()?;
    write_cache("awacy_games.json", &entries);
    Some(entries)
}

pub fn cached_pcgw(app_id: &str) -> Option<PcgwMeta> {
    if app_id.parse::<u32>().is_err() {
        return None;
    }
    read_cache::<PcgwMeta>(&format!("pcgw_{app_id}.json"), PCGW_TTL)
}

pub async fn fetch_pcgw(app_id: &str, allow_network: bool) -> Option<PcgwMeta> {
    if let Some(cached) = cached_pcgw(app_id) {
        return Some(cached);
    }
    if !allow_network || app_id.parse::<u32>().is_err() {
        return None;
    }
    rate_wait_async(&LAST_PCGW_REQ, Duration::from_millis(1000)).await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent("Atrium/1.0 (macOS Game Launcher)")
        .build()
        .ok()?;
    let resp = client
        .get("https://www.pcgamingwiki.com/w/api.php")
        .query(&[
            ("action", "cargoquery"),
            ("tables", "Infobox_game,API"),
            ("join_on", "Infobox_game._pageID=API._pageID"),
            (
                "fields",
                "API.Direct3D_versions,API.Vulkan_versions,API.OpenGL_versions,API.Metal_support,Infobox_game.Engines",
            ),
            ("where", &format!("Infobox_game.Steam_AppID HOLDS \"{app_id}\"")),
            ("limit", "1"),
            ("format", "json"),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let row = val.get("cargoquery")?.as_array()?.first()?.get("title")?;
    let mut apis = Vec::new();
    if let Some(d3d) = row.get("Direct3D versions").and_then(|v| v.as_str()) {
        if d3d.contains("12") {
            apis.push("DX12".into());
        }
        if d3d.contains("11") {
            apis.push("DX11".into());
        }
        if d3d.contains("10") {
            apis.push("DX10".into());
        }
        if d3d.contains("9") {
            apis.push("DX9".into());
        }
    }
    if row
        .get("Vulkan versions")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty())
    {
        apis.push("Vulkan".into());
    }
    if row
        .get("Metal support")
        .and_then(|v| v.as_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("true"))
    {
        apis.push("Metal".into());
    }
    let engines = row
        .get("Engines")
        .and_then(|v| v.as_str())
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_owned())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let meta = PcgwMeta { apis, engines };
    write_cache(&format!("pcgw_{app_id}.json"), &meta);
    Some(meta)
}

fn encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn community_links(title: &str) -> (String, String) {
    let q = encode_query(title);
    (
        format!("https://www.codeweavers.com/compatibility?search={q}"),
        format!("https://macgamingdb.app/?q={q}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_steam_appdetails_requirements_and_mac_flag() {
        let payload = json!({
            "1091500": {
                "success": true,
                "data": {
                    "platforms": { "windows": true, "mac": true, "linux": false },
                    "pc_requirements": {
                        "minimum": "<ul><li><strong>Memory:</strong> 12 GB RAM</li><li><strong>DirectX:</strong> Version 12</li></ul>",
                        "recommended": "<ul><li><strong>Memory:</strong> 16 GB RAM</li><li><strong>DirectX:</strong> Version 12</li></ul>"
                    }
                }
            }
        });
        let meta = parse_steam_appdetails(&payload, "1091500").unwrap();
        assert!(meta.mac_native);
        assert_eq!(meta.min_ram_gb, Some(12));
        assert_eq!(meta.recommended_ram_gb, Some(16));
        assert_eq!(meta.directx_version, Some(12));

        let missing = json!({ "999": { "success": false } });
        assert!(parse_steam_appdetails(&missing, "999").is_none());
    }

    #[test]
    fn matches_awacy_by_appid_and_normalized_title() {
        let entries = vec![
            AwacyEntry {
                name: "Apex Legends".into(),
                status: "Denied".into(),
                anticieats: vec![],
                anticheats: vec!["Easy Anti-Cheat".into()],
                store_ids: Some(AwacyStoreIds {
                    steam: Some("1172470".into()),
                }),
            },
            AwacyEntry {
                name: "ELDEN RING".into(),
                status: "Supported".into(),
                anticieats: vec![],
                anticheats: vec!["Easy Anti-Cheat".into()],
                store_ids: Some(AwacyStoreIds {
                    steam: Some("1245620".into()),
                }),
            },
        ];

        let m1 = match_awacy(&entries, "Wrong Title", Some("1172470")).unwrap();
        assert_eq!(m1.status, "Denied");
        assert_eq!(m1.anti_cheat.as_deref(), Some("Easy Anti-Cheat"));

        let m2 = match_awacy(&entries, "Elden Ring!", None).unwrap();
        assert_eq!(m2.status, "Supported");

        assert!(match_awacy(&entries, "Unknown Game", Some("999999")).is_none());
    }

    #[test]
    fn loads_bundled_curated_recipes() {
        let cp = find_recipe(Some("1091500"), "Cyberpunk 2077").unwrap();
        assert_eq!(cp.graphics_backend, "d3dmetal");
        assert!(cp.enable_metal_fx);
        let apex = find_recipe(Some("1172470"), "Apex Legends").unwrap();
        assert!(apex.blocked);
        assert_eq!(apex.anti_cheat.as_deref(), Some("Easy Anti-Cheat"));
    }
}
