use super::{
    online::{cached_imdb_id, save_srt},
    scanner::{language, Entry},
    Result,
};
use reqwest::{Client, Url};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tempfile::NamedTempFile;

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(8))
        .user_agent("Atrium/1.1 (macOS Living Room Console)")
        .build()
        .unwrap()
});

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

fn normalize_title(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

pub fn parse_cinemeta_imdb(val: &Value, title: &str, year: Option<&str>) -> Option<String> {
    let metas = val.get("metas")?.as_array()?;
    let target_norm = normalize_title(title);
    let target_year = year.and_then(|y| y.parse::<i32>().ok());
    let mut best: Option<(i32, String)> = None;

    for m in metas {
        let Some(id) = m
            .get("imdb_id")
            .or_else(|| m.get("id"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("tt") && s.len() >= 5)
        else {
            continue;
        };
        let mut score = 0i32;
        if let Some(name) = m.get("name").and_then(|v| v.as_str()) {
            let norm = normalize_title(name);
            if norm == target_norm && !target_norm.is_empty() {
                score += 10;
            } else if !target_norm.is_empty() && norm.contains(&target_norm) {
                score += 5;
            }
        }
        if let (Some(ty), Some(raw_y)) = (
            target_year,
            m.get("releaseInfo").or_else(|| m.get("year")).and_then(|v| {
                v.as_str()
                    .and_then(|s| s.get(..4))
                    .and_then(|s| s.parse::<i32>().ok())
                    .or_else(|| v.as_i64().map(|n| n as i32))
            }),
        ) {
            if raw_y == ty {
                score += 8;
            } else if (raw_y - ty).abs() == 1 {
                score += 4;
            } else {
                score -= 2;
            }
        }
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, id.to_owned()));
        }
    }
    best.map(|(_, id)| id)
}

async fn resolve_imdb_id(entry: &Entry) -> Option<String> {
    if let Some(id) = cached_imdb_id(entry) {
        return Some(id);
    }
    let query = encode_query(&entry.title);
    let url = format!("https://v3-cinemeta.strem.io/catalog/movie/top/search={query}.json");
    let resp = CLIENT.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    parse_cinemeta_imdb(&val, &entry.title, entry.movie_meta.year.as_deref())
}

fn lang_rank(raw: &str) -> Option<(u8, &'static str)> {
    let l = raw.to_ascii_lowercase().replace('_', "-");
    if [
        "zh-tw",
        "zh-hant",
        "zht",
        "cht",
        "traditional",
        "chinese (traditional)",
        "chinese traditional",
        "tc",
    ]
    .iter()
    .any(|k| l == *k || l.contains(k))
    {
        return Some((0, "zh-TW"));
    }
    if [
        "zh-cn",
        "zh-hans",
        "zhs",
        "chs",
        "simplified",
        "chinese (simplified)",
        "chinese simplified",
        "zh",
        "chi",
        "zho",
        "chinese",
    ]
    .iter()
    .any(|k| l == *k || l.contains(k))
    {
        return Some((1, "zh-CN"));
    }
    if ["en", "eng", "english", "en-us", "en-gb"]
        .iter()
        .any(|k| l == *k || l.starts_with("en-"))
    {
        return Some((2, "en"));
    }
    None
}

pub fn pick_wyzie_candidate(val: &Value) -> Option<(String, &'static str)> {
    let rows = val.as_array()?;
    let mut best: Option<(u8, String, &'static str)> = None;
    for row in rows {
        let Some(url) = row.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        if !url.starts_with("https://") {
            continue;
        }
        let lang_str = row
            .get("language")
            .and_then(|v| v.as_str())
            .or_else(|| row.get("display").and_then(|v| v.as_str()))
            .unwrap_or("");
        let display_str = row
            .get("display")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let ranked = lang_rank(display_str).or_else(|| lang_rank(lang_str));
        let Some((rank, tag)) = ranked else {
            continue;
        };
        if best.as_ref().is_none_or(|(br, _, _)| rank < *br) {
            best = Some((rank, url.to_owned(), tag));
        }
        if rank == 0 {
            break;
        }
    }
    best.map(|(_, url, tag)| (url, tag))
}

pub fn pick_stremio_candidate(val: &Value) -> Option<(String, &'static str)> {
    let rows = val.get("subtitles")?.as_array()?;
    let mut best: Option<(u8, String, &'static str)> = None;
    for row in rows {
        let Some(url) = row.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        if !url.starts_with("https://") {
            continue;
        }
        let raw_lang = row.get("lang").and_then(|v| v.as_str()).unwrap_or("");
        let Some((rank, tag)) = lang_rank(raw_lang) else {
            continue;
        };
        if best.as_ref().is_none_or(|(br, _, _)| rank < *br) {
            best = Some((rank, url.to_owned(), tag));
        }
        if rank == 0 {
            break;
        }
    }
    best.map(|(_, url, tag)| (url, tag))
}

async fn download_srt(url_str: &str) -> Result<Vec<u8>> {
    let parsed = Url::parse(url_str).map_err(|_| "Invalid subtitle URL.")?;
    if parsed.scheme() != "https" {
        return Err("Refusing non-HTTPS subtitle URL.".into());
    }
    let mut resp = CLIENT
        .get(parsed)
        .send()
        .await
        .map_err(|_| "Subtitle download failed. Check your connection.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("Subtitle server returned {}.", resp.status().as_u16()));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "Subtitle download interrupted.".to_owned())?
    {
        if buf.len() + chunk.len() > 5_000_000 {
            return Err("Subtitle file too large.".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub async fn find_zero_key(entry: &Entry) -> Result<(PathBuf, String)> {
    let Some(imdb_id) = resolve_imdb_id(entry).await else {
        return Err("Could not match this movie on Cinemeta. Try importing an .srt file.".into());
    };

    // Source 1: Wyzie Subs (free, zero API key)
    let wyzie_url = format!("https://sub.wyzie.ru/search?id={imdb_id}&format=srt");
    if let Ok(resp) = CLIENT.get(&wyzie_url).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some((dl_url, lang)) = pick_wyzie_candidate(&json) {
                    if let Ok(body) = download_srt(&dl_url).await {
                        if let Ok(saved) = save_srt(&entry.movie_meta.file_path, lang, &body) {
                            return Ok((saved, lang.into()));
                        }
                    }
                }
            }
        }
    }

    // Source 2: Stremio OpenSubtitles v3 public addon (free, zero API key)
    let stremio_url = format!("https://opensubtitles-v3.strem.io/subtitles/movie/{imdb_id}.json");
    if let Ok(resp) = CLIENT.get(&stremio_url).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some((dl_url, lang)) = pick_stremio_candidate(&json) {
                    if let Ok(body) = download_srt(&dl_url).await {
                        if let Ok(saved) = save_srt(&entry.movie_meta.file_path, lang, &body) {
                            return Ok((saved, lang.into()));
                        }
                    }
                }
            }
        }
    }

    Err("No matching zh-TW, zh-CN, or English subtitle found online.".into())
}

pub fn copy_sidecar_subtitle(movie_path: &Path, source_path: &Path) -> Result<(PathBuf, String)> {
    if !movie_path.is_file() {
        return Err("Reconnect the movie drive before importing subtitles.".into());
    }
    if !source_path.is_file() {
        return Err("Selected subtitle file not found.".into());
    }
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "srt" | "ass" | "vtt"))
        .ok_or("Only .srt, .ass, and .vtt subtitle files are supported.")?;
    let body = fs::read(source_path).map_err(|e| e.to_string())?;
    if body.len() > 8_000_000 {
        return Err("Subtitle file is too large.".into());
    }
    let stem_hint = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let lang = language(stem_hint);
    let movie_dir = movie_path.parent().ok_or("Invalid movie folder.")?;
    let movie_stem = movie_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid movie filename.")?;

    let mut tmp = NamedTempFile::new_in(movie_dir)
        .map_err(|_| "Cannot write beside the movie. Check folder permissions.".to_owned())?;
    use std::io::Write;
    tmp.write_all(&body)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;

    for idx in 0..100 {
        let file_name = if idx == 0 {
            format!("{movie_stem}.{lang}.{ext}")
        } else {
            format!("{movie_stem}.{lang}.{idx}.{ext}")
        };
        let dest = movie_dir.join(file_name);
        match tmp.persist_noclobber(&dest) {
            Ok(_) => return Ok((dest, lang)),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(&dest).is_ok_and(|existing| existing == body) {
                    return Ok((dest, lang));
                }
                tmp = e.file;
            }
            Err(_) => return Err("Could not save imported subtitle.".into()),
        }
    }
    Err("Too many imported subtitle files for this movie.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_cinemeta_imdb_with_year_match() {
        let payload = json!({
            "metas": [
                { "id": "tt0001111", "name": "Dune", "releaseInfo": "1984" },
                { "id": "tt1160419", "name": "Dune", "releaseInfo": "2021" }
            ]
        });
        assert_eq!(
            parse_cinemeta_imdb(&payload, "Dune", Some("2021")).as_deref(),
            Some("tt1160419")
        );
        assert_eq!(
            parse_cinemeta_imdb(&payload, "Dune", Some("1984")).as_deref(),
            Some("tt0001111")
        );
    }

    #[test]
    fn ranks_wyzie_and_stremio_zh_tw_first() {
        let wyzie = json!([
            { "url": "https://sub.wyzie.ru/en.srt", "language": "en", "display": "English" },
            { "url": "https://sub.wyzie.ru/cn.srt", "language": "zh", "display": "Chinese Simplified" },
            { "url": "https://sub.wyzie.ru/tw.srt", "language": "zh-tw", "display": "Chinese Traditional" }
        ]);
        let (url, lang) = pick_wyzie_candidate(&wyzie).unwrap();
        assert_eq!(url, "https://sub.wyzie.ru/tw.srt");
        assert_eq!(lang, "zh-TW");

        let stremio = json!({
            "subtitles": [
                { "url": "https://subs.example/en.srt", "lang": "eng" },
                { "url": "https://subs.example/cn.srt", "lang": "chi" }
            ]
        });
        let (surl, slang) = pick_stremio_candidate(&stremio).unwrap();
        assert_eq!(surl, "https://subs.example/cn.srt");
        assert_eq!(slang, "zh-CN");
    }

    #[test]
    fn imports_subtitle_aligned_to_movie_stem() {
        let tmp = tempfile::tempdir().unwrap();
        let movie = tmp.path().join("Arrival.2016.mkv");
        let src = tmp.path().join("random_sub.zh-TW.srt");
        fs::write(&movie, b"video").unwrap();
        fs::write(&src, b"1\n00:00:01,000 --> 00:00:02,000\nhi\n").unwrap();
        let (dest, lang) = copy_sidecar_subtitle(&movie, &src).unwrap();
        assert_eq!(lang, "zh-TW");
        assert_eq!(dest.file_name().unwrap(), "Arrival.2016.zh-TW.srt");
        assert!(dest.is_file());
    }
}
