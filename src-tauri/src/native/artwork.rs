use crate::{
    credentials::{key, save_key},
    crossover::locator::home,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::HashSet,
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
const SERVICE: &str = "SteamGridDB";
const MAX: usize = 24 * 1024 * 1024;
static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
});
static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
fn root() -> PathBuf {
    home().join("Library/Caches/com.atrium.mac/artwork")
}
#[tauri::command]
pub async fn grid_key(value: Option<String>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(v) = value {
            save_key(SERVICE, &v)?
        }
        Ok(!key(SERVICE)?.is_empty())
    })
    .await
    .map_err(|e| e.to_string())?
}
fn icons(info: &plist::Value) -> Vec<String> {
    let mut names = vec![];
    for field in ["CFBundleIconFile", "CFBundleIconName"] {
        if let Some(s) = info
            .as_dictionary()
            .and_then(|d| d.get(field))
            .and_then(|x| x.as_string())
            .filter(|s| !s.is_empty() && !s.contains('/'))
        {
            names.push(format!("{}.icns", s.trim_end_matches(".icns")))
        }
    }
    names
}
fn icon(bundle: &Path, dir: &Path) -> Option<PathBuf> {
    let contents = bundle.join("Contents");
    let info = plist::Value::from_file(contents.join("Info.plist")).ok()?;
    let resources = contents.join("Resources");
    let src = icons(&info)
        .into_iter()
        .chain(["AppIcon.icns".into()])
        .map(|s| resources.join(s))
        .find(|s| s.is_file() && !s.is_symlink())?;
    let out = dir.join("icon.png");
    if out.is_file()
        && out.metadata().ok()?.modified().ok()? >= src.metadata().ok()?.modified().ok()?
    {
        return Some(out);
    }
    let tmp = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(dir)
        .ok()?;
    let ok = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png"])
        .arg(src)
        .arg("--out")
        .arg(tmp.path())
        .output()
        .ok()?;
    if !ok.status.success() || tmp.path().metadata().ok()?.len() == 0 {
        return None;
    }
    tmp.persist(&out).ok()?;
    Some(out)
}
fn store(dir: &Path, stem: &str, data: &[u8]) -> Option<PathBuf> {
    let ext = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(b"\xff\xd8\xff") {
        "jpg"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        return None;
    };
    let out = dir.join(format!("{stem}.{ext}"));
    let mut temp = tempfile::NamedTempFile::new_in(dir).ok()?;
    temp.write_all(data).ok()?;
    temp.persist(&out).ok()?;
    Some(out)
}
#[tauri::command]
pub async fn pick_artwork() -> Result<Option<PathBuf>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("Artwork", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let path = file.path();
        if path.metadata().map_err(|e| e.to_string())?.len() > MAX as u64 {
            return Err("Choose an image under 24 MB".to_string());
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let dir = root().join("custom");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        store(&dir, &format!("{:x}", Sha256::digest(&bytes)), &bytes)
            .map(Some)
            .ok_or("Choose a readable PNG, JPEG or WebP.".into())
    })
    .await
    .map_err(|e| e.to_string())?
}
fn query_params(kind: &str, primary: bool) -> Vec<(&'static str, &'static str)> {
    let mut params = vec![
        ("nsfw", "false"),
        ("humor", "false"),
        ("epilepsy", "false"),
    ];
    match (kind, primary) {
        ("poster", true) => {
            params.push(("dimensions", "600x900"));
            params.push(("types", "static"));
        }
        ("poster", false) => {
            params.push(("types", "static"));
        }
        ("logo", true) => {
            params.push(("mimes", "image/png"));
            params.push(("types", "static"));
            params.push(("styles", "white,official"));
        }
        ("logo", false) => {
            params.push(("mimes", "image/png"));
            params.push(("types", "static"));
        }
        ("hero", true) => {
            params.push(("types", "static"));
            params.push(("styles", "alternate,blurred,material"));
        }
        ("hero", false) => {
            params.push(("types", "static"));
        }
        _ => {}
    }
    params
}
fn build_sgdb_url(parts: &[&str], params: &[(&str, &str)]) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse("https://www.steamgriddb.com/api/v2/").ok()?;
    url.path_segments_mut().ok()?.pop_if_empty().extend(parts);
    if !params.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    Some(url)
}
fn valid_sgdb_asset_url(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https" || !url.host_str()?.ends_with(".steamgriddb.com") {
        return None;
    }
    Some(url)
}
async fn api(key: &str, parts: &[&str], params: &[(&str, &str)]) -> Option<Vec<Value>> {
    let url = build_sgdb_url(parts, params)?;
    let data = HTTP
        .get(url)
        .bearer_auth(key)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Value>()
        .await
        .ok()?;
    Some(data["data"].as_array()?.clone())
}
fn style_rank(kind: &str, style: &str) -> u8 {
    let s = style.trim().to_ascii_lowercase();
    match kind {
        "logo" => match s.as_str() {
            "white" => 4,
            "official" => 3,
            "custom" => 2,
            "black" => 0,
            _ => 1,
        },
        "poster" => match s.as_str() {
            "official" => 4,
            "alternate" => 3,
            "white_logo" | "material" => 2,
            "blurred" | "no_logo" => 1,
            _ => 0,
        },
        "hero" => match s.as_str() {
            "alternate" => 3,
            "blurred" | "material" => 2,
            _ => 1,
        },
        _ => 0,
    }
}
fn is_animated(v: &Value) -> bool {
    if v["animated"] == true {
        return true;
    }
    if v["type"]
        .as_str()
        .is_some_and(|t| t.eq_ignore_ascii_case("animated"))
    {
        return true;
    }
    if v["mime"]
        .as_str()
        .is_some_and(|m| m.eq_ignore_ascii_case("image/gif"))
    {
        return true;
    }
    false
}
fn rank_candidates<'a>(items: &'a [Value], kind: &str) -> Vec<&'a Value> {
    let mut ranked: Vec<&'a Value> = items
        .iter()
        .filter(|v| {
            if ["nsfw", "humor", "epilepsy"].iter().any(|k| v[k] == true) {
                return false;
            }
            if is_animated(v) {
                return false;
            }
            let Some(url_str) = v["url"].as_str() else {
                return false;
            };
            if valid_sgdb_asset_url(url_str).is_none() {
                return false;
            }
            let w = v["width"].as_u64().unwrap_or_default();
            let h = v["height"].as_u64().unwrap_or_default();
            match kind {
                "poster" => w > 0 && h > 0 && w * 3 == h * 2,
                "hero" => h > 0 && w > h,
                "logo" => {
                    let mime = v["mime"].as_str();
                    mime == Some("image/png")
                        || (mime.is_none() && url_str.to_ascii_lowercase().ends_with(".png"))
                }
                _ => false,
            }
        })
        .collect();

    ranked.sort_by_key(|v| {
        let style = v["style"].as_str().unwrap_or_default();
        let url_lower = v["url"].as_str().unwrap_or_default().to_ascii_lowercase();
        let is_static = !url_lower.ends_with(".gif");
        let w = v["width"].as_u64().unwrap_or_default();
        let h = v["height"].as_u64().unwrap_or_default();
        let area = w.saturating_mul(h);
        let (res_primary, res_secondary) = match kind {
            "poster" => (w >= 600 && h >= 900, area),
            "hero" => (w * 9 == h * 16, u64::from(w >= 1920) * u64::MAX / 2 + area.min(u64::MAX / 2)),
            "logo" => (w >= 400, area),
            _ => (false, 0),
        };
        let community = v["score"].as_i64().unwrap_or(0)
            + (v["upvotes"].as_i64().unwrap_or(0) - v["downvotes"].as_i64().unwrap_or(0));
        let id = v["id"].as_u64().unwrap_or(u64::MAX);
        Reverse((
            style_rank(kind, style),
            is_static,
            res_primary,
            res_secondary,
            community,
            Reverse(id),
        ))
    });
    ranked
}
#[cfg(test)]
fn best<'a>(items: &'a [Value], kind: &str) -> Option<&'a str> {
    rank_candidates(items, kind)
        .first()
        .and_then(|v| v["url"].as_str())
}
fn logo_has_transparent_corner(data: &[u8]) -> bool {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let info = reader.info();
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return false;
    }
    let (stride, alpha_offset) = match reader.output_color_type().0 {
        png::ColorType::Rgba => (4usize, 3usize),
        png::ColorType::GrayscaleAlpha => (2usize, 1usize),
        _ => return false,
    };
    let Some(buf_size) = reader.output_buffer_size() else {
        return false;
    };
    if buf_size > 64 * 1024 * 1024 {
        return false;
    }
    let mut buf = vec![0u8; buf_size];
    let Ok(frame) = reader.next_frame(&mut buf) else {
        return false;
    };
    let line_size = w.saturating_mul(stride);
    let needed = line_size.saturating_mul(h);
    if frame.buffer_size() < needed || buf.len() < needed {
        return false;
    }
    let alpha_at = |x: usize, y: usize| -> u8 {
        buf[y * line_size + x * stride + alpha_offset]
    };
    let corners = [
        alpha_at(0, 0),
        alpha_at(w - 1, 0),
        alpha_at(0, h - 1),
        alpha_at(w - 1, h - 1),
    ];
    !corners.iter().all(|&a| a == 255)
}
async fn download_bytes(url: reqwest::Url) -> Option<Vec<u8>> {
    let mut res = HTTP.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX {
            return None;
        }
        bytes.extend_from_slice(&chunk)
    }
    Some(bytes)
}
async fn fetch(dir: &Path, kind: &str, endpoint: &str, id: &str, key: &str) -> Option<PathBuf> {
    let mut tried = HashSet::new();
    for primary in [true, false] {
        let params = query_params(kind, primary);
        let Some(items) = api(key, &[endpoint, "game", id], &params).await else {
            continue;
        };
        for cand in rank_candidates(&items, kind).into_iter().take(8) {
            let Some(url_str) = cand["url"].as_str() else {
                continue;
            };
            if !tried.insert(url_str.to_string()) {
                continue;
            }
            let Some(url) = valid_sgdb_asset_url(url_str) else {
                continue;
            };
            let Some(bytes) = download_bytes(url).await else {
                continue;
            };
            if kind == "logo" && !logo_has_transparent_corner(&bytes) {
                continue;
            }
            if let Some(path) = store(dir, kind, &bytes) {
                return Some(path);
            }
        }
    }
    None
}
async fn download(dir: &Path, kind: &str, url: reqwest::Url) -> Option<PathBuf> {
    let bytes = download_bytes(url).await?;
    store(dir, kind, &bytes)
}
#[tauri::command]
pub async fn album_cover(source: String) -> Option<PathBuf> {
    let url = reqwest::Url::parse(&source).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("i.scdn.co")
        || url.port().is_some()
        || !url.path().starts_with("/image/")
    {
        return None;
    }
    let dir = root().join("spotify");
    fs::create_dir_all(&dir).ok()?;
    let name = format!("{:x}", Sha256::digest(source));
    if let Some(file) = cached(&dir, &name) {
        return Some(file);
    }
    download(&dir, &name, url).await
}
fn cached(dir: &Path, name: &str) -> Option<PathBuf> {
    ["png", "webp", "jpg"]
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .into_iter()
        .find(|p| p.is_file())
}
async fn lookup_steamgriddb(dir: &Path, title: &str, preview: bool) -> Value {
    let mut result = json!({});
    let mut missing = vec![];
    for (kind, endpoint) in [("poster", "grids"), ("hero", "heroes"), ("logo", "logos")] {
        if let Some(p) = cached(dir, kind) {
            result[kind] = json!(p)
        } else {
            missing.push((kind, endpoint))
        }
    }
    if !preview && !missing.is_empty() {
        let key = tauri::async_runtime::spawn_blocking(|| key(SERVICE))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        if !key.is_empty() {
            let base_params = query_params("", true);
            if let Some(matches) = api(&key, &["search", "autocomplete", title], &base_params).await
            {
                if let Some(id) = matches
                    .iter()
                    .find(|v| {
                        v["name"]
                            .as_str()
                            .is_some_and(|n| n.eq_ignore_ascii_case(title))
                    })
                    .or(matches.first())
                    .and_then(|v| v["id"].as_u64())
                {
                    for (kind, endpoint) in missing {
                        result[kind] =
                            json!(fetch(dir, kind, endpoint, &id.to_string(), &key).await)
                    }
                }
            }
        }
    }
    result
}
fn slug_dir(bucket: &str, title: &str, id: &str) -> PathBuf {
    let slug: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .take(48)
        .collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "item" } else { slug };
    root().join(bucket).join(format!(
        "{}-{}",
        slug,
        &format!("{:x}", Sha256::digest(id))[..10]
    ))
}
fn normalize_slot(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "poster" | "grids" => Some(("poster", "grids")),
        "hero" | "heroes" => Some(("hero", "heroes")),
        "logo" | "logos" => Some(("logo", "logos")),
        _ => None,
    }
}
fn remove_cached_slot(dir: &Path, stem: &str) {
    for ext in ["png", "webp", "jpg"] {
        let _ = fs::remove_file(dir.join(format!("{stem}.{ext}")));
    }
}
#[tauri::command]
pub async fn search_steamgriddb_candidates(
    title: String,
    kind: String,
) -> Result<Vec<Value>, String> {
    let Some((slot, endpoint)) = normalize_slot(&kind) else {
        return Err("Unsupported artwork kind.".into());
    };
    let title = title.trim().to_string();
    if title.is_empty() {
        return Ok(vec![]);
    }
    let key = tauri::async_runtime::spawn_blocking(|| key(SERVICE))
        .await
        .map_err(|e| e.to_string())??;
    if key.is_empty() {
        return Err("Add a SteamGridDB API key in Settings first.".into());
    }
    let base_params = query_params("", true);
    let Some(matches) = api(&key, &["search", "autocomplete", &title], &base_params).await else {
        return Err("Could not reach SteamGridDB.".into());
    };
    let Some(game_id) = matches
        .iter()
        .find(|v| {
            v["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(&title))
        })
        .or(matches.first())
        .and_then(|v| v["id"].as_u64())
    else {
        return Ok(vec![]);
    };
    let id_str = game_id.to_string();
    let mut pool = Vec::new();
    let mut seen_ids = HashSet::new();
    for primary in [true, false] {
        let params = query_params(slot, primary);
        if let Some(items) = api(&key, &[endpoint, "game", &id_str], &params).await {
            for item in items {
                let dedup = item["id"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| item["url"].as_str().map(String::from));
                if let Some(k) = dedup {
                    if seen_ids.insert(k) {
                        pool.push(item);
                    }
                }
            }
        }
        if rank_candidates(&pool, slot).len() >= 12 {
            break;
        }
    }
    let results = rank_candidates(&pool, slot)
        .into_iter()
        .take(12)
        .filter_map(|v| {
            let url = v["url"].as_str()?;
            valid_sgdb_asset_url(url)?;
            let thumb = v["thumb"]
                .as_str()
                .filter(|t| valid_sgdb_asset_url(t).is_some())
                .unwrap_or(url);
            Some(json!({
                "id": v["id"],
                "url": url,
                "thumb": thumb,
                "width": v["width"],
                "height": v["height"],
                "style": v["style"],
                "mime": v["mime"],
                "score": v["score"],
            }))
        })
        .collect();
    Ok(results)
}
#[tauri::command]
pub async fn apply_steamgriddb_artwork(
    app: tauri::AppHandle,
    id: String,
    kind: String,
    url: String,
) -> Result<PathBuf, String> {
    let Some((slot, _)) = normalize_slot(&kind) else {
        return Err("Unsupported artwork kind.".into());
    };
    let parsed = valid_sgdb_asset_url(&url).ok_or("Invalid SteamGridDB image URL.")?;
    let bytes = download_bytes(parsed)
        .await
        .ok_or("Failed to download artwork from SteamGridDB.")?;
    let maybe_game = tauri::Manager::state::<crate::Runtime>(&app)
        .game(&id)
        .ok();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(game) = maybe_game.as_ref() {
            let bucket = if game["kind"] == "emulator_rom" {
                Some("roms")
            } else if game["nativeMeta"].is_object() && game["nativeMeta"]["steamAppId"].is_null() {
                Some("native")
            } else {
                None
            };
            if let (Some(bucket), Some(title), Some(gid)) =
                (bucket, game["title"].as_str(), game["id"].as_str())
            {
                let dir = slug_dir(bucket, title, gid);
                if fs::create_dir_all(&dir).is_ok() {
                    remove_cached_slot(&dir, slot);
                    let _ = store(&dir, slot, &bytes);
                }
            }
        }
        let custom_dir = root().join("custom");
        fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;
        store(
            &custom_dir,
            &format!("{:x}", Sha256::digest(&bytes)),
            &bytes,
        )
        .ok_or("Downloaded file is not a valid PNG, JPEG, or WebP.".into())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn clear_artwork_cache(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let maybe_game = tauri::Manager::state::<crate::Runtime>(&app)
        .game(&id)
        .ok();
    tauri::async_runtime::spawn_blocking(move || {
        let base = root();
        if let Some(game) = maybe_game.as_ref() {
            if let Some(app_id) = game["nativeMeta"]["steamAppId"]
                .as_str()
                .or(game["crossoverMeta"]["appId"].as_str())
            {
                for kind in ["poster", "hero", "logo", "tile"] {
                    remove_cached_slot(&base, &format!("{app_id}-{kind}"));
                }
            } else if game["kind"] == "emulator_rom" {
                if let (Some(title), Some(gid)) = (game["title"].as_str(), game["id"].as_str()) {
                    let dir = slug_dir("roms", title, gid);
                    for slot in ["poster", "hero", "logo"] {
                        remove_cached_slot(&dir, slot);
                    }
                }
            } else if game["nativeMeta"].is_object() {
                if let (Some(title), Some(gid)) = (game["title"].as_str(), game["id"].as_str()) {
                    let dir = slug_dir("native", title, gid);
                    for slot in ["poster", "hero", "logo"] {
                        remove_cached_slot(&dir, slot);
                    }
                }
            }
        } else if let Some(app_id) = id
            .strip_prefix("mac:steam:")
            .or_else(|| id.strip_prefix("cx:").and_then(|rest| rest.rsplit(':').next()))
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            for kind in ["poster", "hero", "logo", "tile"] {
                remove_cached_slot(&base, &format!("{app_id}-{kind}"));
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn rom_artwork(app: tauri::AppHandle, id: String, preview: bool) -> Option<Value> {
    if preview {
        return None;
    }
    let game = tauri::Manager::state::<crate::Runtime>(&app)
        .game(&id)
        .ok()?;
    if game["kind"] != "emulator_rom" {
        return None;
    }
    let title = game["title"].as_str()?;
    let dir = slug_dir("roms", title, game["id"].as_str()?);
    let _permit = LIMIT.acquire().await.ok()?;
    fs::create_dir_all(&dir).ok()?;
    Some(lookup_steamgriddb(&dir, title, false).await)
}
#[tauri::command]
pub async fn native_artwork(app: tauri::AppHandle, id: String, preview: bool) -> Option<Value> {
    let game = if preview && matches!(id.as_str(), "mac:Roblox" | "mac:Minecraft") {
        super::scanner::item(Path::new(&format!("/Applications/{}.app", &id[4..])), false)?
    } else {
        tauri::Manager::state::<crate::Runtime>(&app)
            .game(&id)
            .ok()?
    };
    let path = PathBuf::from(game["nativeMeta"]["appPath"].as_str()?);
    let title = game["title"].as_str()?;
    let dir = slug_dir("native", title, game["id"].as_str()?);
    let _permit = LIMIT.acquire().await.ok()?;
    fs::create_dir_all(&dir).ok()?;
    let dest = dir.clone();
    let icon = tauri::async_runtime::spawn_blocking(move || icon(&path, &dest))
        .await
        .ok()
        .flatten();
    let mut result = lookup_steamgriddb(&dir, title, preview).await;
    result["icon"] = json!(icon);
    Some(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(store(dir, "poster", b"<html>").is_none());
        let png = include_bytes!("../../icons/icon.png");
        let file = store(dir, "poster", png).unwrap();
        assert_eq!(cached(dir, "poster").unwrap(), file);
        assert_eq!(fs::read(file).unwrap(), png);
    }
    #[test]
    fn plist_keys() {
        let value = plist::to_value(
            &json!({"CFBundleIconFile":"Game.icns","CFBundleIconName":"Alternate"}),
        )
        .unwrap();
        assert_eq!(icons(&value), ["Game.icns", "Alternate.icns"]);
        assert!(icons(&plist::to_value(&json!({"CFBundleIconFile":"../bad"})).unwrap()).is_empty())
    }
    #[test]
    fn highest_matching_art() {
        let rows = [
            json!({"id":1,"width":600,"height":900,"score":3,"style":"official","url":"https://cdn2.steamgriddb.com/grid/a.png"}),
            json!({"id":2,"width":600,"height":900,"score":4,"style":"official","url":"https://cdn2.steamgriddb.com/grid/b.png"}),
            json!({"id":3,"width":920,"height":430,"score":5,"style":"official","url":"https://cdn2.steamgriddb.com/grid/c.png"}),
        ];
        assert_eq!(best(&rows, "poster"), Some("https://cdn2.steamgriddb.com/grid/b.png"))
    }
    #[test]
    fn sgdb_query_params_and_url() {
        let grid_url = build_sgdb_url(&["grids", "game", "123"], &query_params("poster", true))
            .unwrap()
            .to_string();
        assert!(grid_url.contains("nsfw=false"));
        assert!(grid_url.contains("humor=false"));
        assert!(grid_url.contains("epilepsy=false"));
        assert!(grid_url.contains("dimensions=600x900"));
        assert!(grid_url.contains("types=static"));

        let logo_primary = build_sgdb_url(&["logos", "game", "123"], &query_params("logo", true))
            .unwrap()
            .to_string();
        assert!(logo_primary.contains("mimes=image%2Fpng"));
        assert!(logo_primary.contains("styles=white%2Cofficial"));

        let logo_fallback = build_sgdb_url(&["logos", "game", "123"], &query_params("logo", false))
            .unwrap()
            .to_string();
        assert!(logo_fallback.contains("mimes=image%2Fpng"));
        assert!(!logo_fallback.contains("styles="));

        let hero_primary = build_sgdb_url(&["heroes", "game", "123"], &query_params("hero", true))
            .unwrap()
            .to_string();
        assert!(hero_primary.contains("types=static"));
        assert!(hero_primary.contains("styles=alternate%2Cblurred%2Cmaterial"));
    }
    #[test]
    fn candidate_ranking_prefers_clean_styles_and_scores() {
        let logos = [
            json!({"id":10,"width":800,"height":200,"mime":"image/png","style":"black","score":99,"url":"https://cdn2.steamgriddb.com/logo/black.png"}),
            json!({"id":11,"width":800,"height":200,"mime":"image/png","style":"white","humor":true,"score":99,"url":"https://cdn2.steamgriddb.com/logo/meme.png"}),
            json!({"id":12,"width":800,"height":200,"mime":"image/png","style":"official","score":10,"url":"https://cdn2.steamgriddb.com/logo/official.png"}),
            json!({"id":13,"width":800,"height":200,"mime":"image/png","style":"white","score":5,"upvotes":3,"url":"https://cdn2.steamgriddb.com/logo/white1.png"}),
            json!({"id":14,"width":800,"height":200,"mime":"image/png","style":"white","score":5,"upvotes":1,"url":"https://cdn2.steamgriddb.com/logo/white2.png"}),
        ];
        let ranked = rank_candidates(&logos, "logo");
        assert_eq!(ranked.len(), 4);
        assert_eq!(ranked[0]["url"], "https://cdn2.steamgriddb.com/logo/white1.png");
        assert_eq!(ranked[1]["url"], "https://cdn2.steamgriddb.com/logo/white2.png");
        assert_eq!(ranked[2]["url"], "https://cdn2.steamgriddb.com/logo/official.png");
        assert_eq!(ranked[3]["url"], "https://cdn2.steamgriddb.com/logo/black.png");

        let posters = [
            json!({"id":2,"width":600,"height":900,"style":"alternate","score":10,"animated":true,"url":"https://cdn2.steamgriddb.com/grid/anim.png"}),
            json!({"id":3,"width":600,"height":900,"style":"alternate","score":10,"url":"https://cdn2.steamgriddb.com/grid/alt.png"}),
            json!({"id":1,"width":600,"height":900,"style":"official","score":2,"url":"https://cdn2.steamgriddb.com/grid/off.png"}),
            json!({"id":4,"width":600,"height":900,"style":"official","score":2,"url":"https://cdn2.steamgriddb.com/grid/off2.png"}),
        ];
        let ranked_p = rank_candidates(&posters, "poster");
        assert_eq!(ranked_p.len(), 3);
        // Deterministic tie-breaker: lower id wins when style/res/score match.
        assert_eq!(ranked_p[0]["url"], "https://cdn2.steamgriddb.com/grid/off.png");
        assert_eq!(ranked_p[1]["url"], "https://cdn2.steamgriddb.com/grid/off2.png");
        assert_eq!(ranked_p[2]["url"], "https://cdn2.steamgriddb.com/grid/alt.png");

        let heroes = [
            json!({"id":1,"width":1920,"height":620,"style":"material","score":5,"url":"https://cdn2.steamgriddb.com/hero/mat.png"}),
            json!({"id":2,"width":1920,"height":620,"style":"alternate","score":1,"url":"https://cdn2.steamgriddb.com/hero/alt.png"}),
            json!({"id":3,"width":1920,"height":620,"style":"alternate","nsfw":true,"score":99,"url":"https://cdn2.steamgriddb.com/hero/nsfw.png"}),
        ];
        assert_eq!(best(&heroes, "hero"), Some("https://cdn2.steamgriddb.com/hero/alt.png"));
    }
    fn encode_png(color: png::ColorType, data: &[u8], trns: Option<&[u8]>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(color);
            enc.set_depth(png::BitDepth::Eight);
            if color == png::ColorType::Indexed {
                enc.set_palette(vec![0, 255, 0, 255, 255, 255]);
            }
            if let Some(t) = trns {
                enc.set_trns(t.to_vec());
            }
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(data).unwrap();
        }
        out
    }
    #[test]
    fn opaque_corner_logo_check() {
        // 1. Solid opaque green-screen rectangle -> reject.
        let green = encode_png(
            png::ColorType::Rgba,
            &[
                0, 255, 0, 255, 0, 255, 0, 255,
                0, 255, 0, 255, 0, 255, 0, 255,
            ],
            None,
        );
        assert!(!logo_has_transparent_corner(&green));

        // 2. RGB PNG with no alpha channel -> reject.
        let rgb = encode_png(
            png::ColorType::Rgb,
            &[
                255, 255, 255, 255, 255, 255,
                255, 255, 255, 255, 255, 255,
            ],
            None,
        );
        assert!(!logo_has_transparent_corner(&rgb));

        // 3. RGBA PNG with transparent corners -> accept.
        let transparent = encode_png(
            png::ColorType::Rgba,
            &[
                0, 0, 0, 0, 255, 255, 255, 255,
                255, 255, 255, 255, 0, 0, 0, 0,
            ],
            None,
        );
        assert!(logo_has_transparent_corner(&transparent));

        // 4. Indexed PNG with tRNS alpha on palette entry 0 -> accept.
        let indexed = encode_png(png::ColorType::Indexed, &[0, 1, 1, 0], Some(&[0, 255]));
        assert!(logo_has_transparent_corner(&indexed));
    }
    #[test]
    fn offline_icon() {
        let app = Path::new("/Applications/Roblox.app");
        if app.is_dir() {
            let tmp = tempfile::tempdir().unwrap();
            assert!(fs::read(icon(app, tmp.path()).unwrap())
                .unwrap()
                .starts_with(b"\x89PNG"))
        }
    }
}
