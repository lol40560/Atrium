use super::{
    home, key,
    scanner::{hash, Entry},
    Result, SUBS, TMDB,
};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tempfile::NamedTempFile;
static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(16))
        .user_agent("Atrium v0.1.0")
        .build()
        .unwrap()
});
static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
async fn bytes(req: RequestBuilder, service: &str, limit: usize) -> Result<Vec<u8>> {
    let mut response = req
        .send()
        .await
        .map_err(|_| format!("{service} is unreachable. Check your connection."))?;
    if !response.status().is_success() {
        let hint = match response.status().as_u16() {
            401 | 403 => "Check your API key in Settings.",
            406 | 429 => "Download quota or rate limit reached. Try again later.",
            _ => "Try again later.",
        };
        return Err(format!(
            "{service} returned {}. {hint}",
            response.status().as_u16()
        ));
    }
    let mut out = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| format!("{service} download interrupted."))?
    {
        if out.len() + chunk.len() > limit {
            return Err(format!("{service} response too large."));
        }
        out.extend_from_slice(&chunk)
    }
    Ok(out)
}
async fn request(req: RequestBuilder, service: &str) -> Result<Value> {
    let data = bytes(req.header("Accept", "application/json"), service, 4_000_000).await?;
    serde_json::from_slice(&data).map_err(|_| format!("Invalid {service} response."))
}
fn tmdb(endpoint: &str, token: &str, language: &str) -> RequestBuilder {
    let req = CLIENT
        .get(format!("https://api.themoviedb.org/3/{endpoint}"))
        .query(&[("language", language)]);
    if token.contains('.') {
        req.bearer_auth(token)
    } else {
        req.query(&[("api_key", token)])
    }
}
fn paths(entry: &Entry) -> (PathBuf, PathBuf) {
    cache_paths(
        &entry.title,
        entry.movie_meta.year.as_deref().unwrap_or_default(),
    )
}
fn cache_paths(title: &str, year: &str) -> (PathBuf, PathBuf) {
    let root = home().join("Library/Caches/com.atrium.mac");
    let id = hash(&format!("{}|{}", title, year));
    (root.join(format!("movies/{id}.json")), root.join("artwork"))
}
fn cached(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
fn write_cache(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}
async fn image(dir: &Path, name: &Value, size: &str) -> Option<PathBuf> {
    let name = name.as_str()?.strip_prefix('/')?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return None;
    }
    let path = dir.join(format!("tmdb-{size}-{name}"));
    if path.is_file() {
        return Some(path);
    }
    let data = bytes(
        CLIENT.get(format!("https://image.tmdb.org/t/p/{size}/{name}")),
        TMDB,
        16_000_000,
    )
    .await
    .ok()?;
    if !(data.starts_with(b"\xff\xd8\xff") || data.starts_with(b"\x89PNG")) {
        return None;
    }
    write_cache(&path, &data).ok()?;
    Some(path)
}
fn merge(zh: &Value, en: &Value) -> Value {
    let mut data = zh.clone();
    for k in [
        "overview",
        "title",
        "runtime",
        "vote_average",
        "poster_path",
        "backdrop_path",
        "release_date",
    ] {
        if data[k].is_null() || data[k].as_str().is_some_and(|v| v.trim().is_empty()) {
            data[k] = en[k].clone()
        }
    }
    data
}
async fn lookup(entry: &Entry, token: &str) -> Result<Value> {
    let mut id = None;
    for lang in ["zh-TW", "en-US"] {
        let mut req = tmdb("search/movie", token, lang).query(&[("query", &entry.title)]);
        if let Some(year) = &entry.movie_meta.year {
            req = req.query(&[("year", year)])
        }
        let search = request(req, TMDB).await?;
        id = search["results"][0]["id"].as_u64();
        if id.is_some() {
            break;
        }
    }
    let Some(id) = id else { return Ok(Value::Null) };
    let endpoint = format!("movie/{id}");
    let zh = match request(tmdb(&endpoint, token, "zh-TW"), TMDB).await {
        Ok(data) => data,
        Err(e) if e.contains("404") => return request(tmdb(&endpoint, token, "en-US"), TMDB).await,
        Err(e) => return Err(e),
    };
    if ["overview", "poster_path", "backdrop_path", "title"]
        .iter()
        .any(|k| zh[k].as_str().is_none_or(|v| v.trim().is_empty()))
        || zh["runtime"].is_null()
    {
        let en = request(tmdb(&endpoint, token, "en-US"), TMDB)
            .await
            .unwrap_or_default();
        return Ok(merge(&zh, &en));
    }
    Ok(zh)
}
pub async fn metadata(entry: &Entry) -> Result<Value> {
    let _permit = LIMIT.acquire().await.unwrap();
    let (path, dir) = paths(entry);
    let existing = cached(&path);
    let fresh = path
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|d| d.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(86400 * 14));
    let data = if fresh && existing.is_some() {
        existing.unwrap_or_default()
    } else {
        let token = key(TMDB)?;
        if token.is_empty() {
            existing.unwrap_or_default()
        } else {
            match lookup(entry, &token).await {
                Ok(v) => {
                    if !v.is_null() {
                        write_cache(&path, &serde_json::to_vec(&v).unwrap())
                            .map_err(|_| "Movie cache is not writable.")?
                    }
                    v
                }
                Err(e) => existing.ok_or(e)?,
            }
        }
    };
    if data.is_null() {
        return Ok(data);
    }
    let poster = image(&dir, &data["poster_path"], "w500").await;
    let hero = image(&dir, &data["backdrop_path"], "w1280").await;
    Ok(view(&data, hero, poster))
}
pub fn offline_metadata(row: &Value) -> Value {
    let (file, dir) = cache_paths(
        row["title"].as_str().unwrap_or_default(),
        row["movieMeta"]["year"].as_str().unwrap_or_default(),
    );
    let Some(data) = cached(&file) else {
        return Value::Null;
    };
    let asset = |key: &str, size: &str| {
        let name = data[key].as_str()?.strip_prefix('/')?;
        if name.contains('/') {
            return None;
        }
        let path = dir.join(format!("tmdb-{size}-{name}"));
        path.is_file().then_some(path)
    };
    view(
        &data,
        asset("backdrop_path", "w1280"),
        asset("poster_path", "w500"),
    )
}
fn view(data: &Value, hero: Option<PathBuf>, poster: Option<PathBuf>) -> Value {
    json!({"title":data["title"],"tmdbId":data["id"],"overview":data["overview"],"year":data["release_date"].as_str().and_then(|s|s.get(..4)),"runtimeMinutes":data["runtime"],"rating":data["vote_average"],"hero":hero,"poster":poster})
}

fn candidate(data: &Value) -> Option<(u64, &'static str)> {
    let rows = data["data"].as_array()?;
    for (wanted, tag) in [("zh-tw", "zh-TW"), ("zh-cn", "zh-CN"), ("en", "en")] {
        for row in rows {
            let a = &row["attributes"];
            if a["language"]
                .as_str()
                .is_none_or(|s| !s.eq_ignore_ascii_case(wanted))
                || a["ai_translated"] == true
                || a["machine_translated"] == true
            {
                continue;
            }
            if let Some(id) = a["files"][0]["file_id"].as_u64() {
                return Some((id, tag));
            }
        }
    }
    None
}
fn save_srt(movie: &Path, lang: &str, body: &[u8]) -> Result<PathBuf> {
    if !movie.is_file() || movie.is_symlink() {
        return Err("Movie unavailable.".into());
    }
    if body.contains(&0)
        || !body.split(|b| *b == b'\n').any(|line| {
            line.windows(5).any(|b| b == b" --> ")
                && line.iter().filter(|c| **c == b':').count() >= 4
        })
    {
        return Err("OpenSubtitles did not return a valid SRT file.".into());
    }
    let mut tmp = NamedTempFile::new_in(movie.parent().unwrap())
        .map_err(|_| "Cannot write beside the movie. Check folder permissions.")?;
    tmp.write_all(body)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "Could not save subtitle.")?;
    for index in 0..100 {
        let ext = if index == 0 {
            format!("{lang}.srt")
        } else {
            format!("{lang}.{index}.srt")
        };
        let dest = movie.with_extension(ext);
        match tmp.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                if !dest.is_symlink()
                    && dest.metadata().is_ok_and(|m| m.len() == body.len() as u64)
                    && fs::read(&dest).is_ok_and(|v| v == body)
                {
                    return Ok(dest);
                }
                tmp = e.file;
            }
            Err(_) => return Err("Cannot create the subtitle in this folder.".into()),
        }
    }
    Err("Too many matching subtitles.".into())
}
pub async fn subtitles(entry: &Entry) -> Result<(PathBuf, String)> {
    let token = key(SUBS)?;
    if token.is_empty() {
        return Err("Add your OpenSubtitles API key in Settings.".into());
    }
    let base = "https://api.opensubtitles.com/api/v1";
    let mut search = CLIENT
        .get(format!("{base}/subtitles"))
        .header("Api-Key", &token)
        .query(&[
            ("type", "movie"),
            ("order_by", "download_count"),
            ("order_direction", "desc"),
        ]);
    let meta = cached(&paths(entry).0).unwrap_or_default();
    if let Some(id) = meta["id"].as_u64() {
        search = search.query(&[("tmdb_id", id)])
    } else {
        search = search.query(&[("query", &entry.title)]);
        if let Some(year) = &entry.movie_meta.year {
            search = search.query(&[("year", year)])
        }
    }
    // A popularity-sorted English page can hide every Chinese release.
    let mut choice = None;
    for language in ["zh-tw", "zh-cn", "en"] {
        let query = search
            .try_clone()
            .ok_or("Could not prepare subtitle search.")?
            .query(&[("languages", language)]);
        let rows = request(query, SUBS).await?;
        if let Some(result) = candidate(&rows) {
            choice = Some(result);
            break;
        }
    }
    let (file, lang) = choice
        .ok_or("No matching Traditional Chinese, Simplified Chinese or English subtitles.")?;
    let data = request(
        CLIENT
            .post(format!("{base}/download"))
            .header("Api-Key", &token)
            .json(&json!({"file_id":file,"sub_format":"srt"})),
        SUBS,
    )
    .await?;
    let link = Url::parse(data["link"].as_str().unwrap_or(""))
        .map_err(|_| "No subtitle link returned.")?;
    if link.scheme() != "https"
        || !link.host_str().is_some_and(|h| {
            h == "opensubtitles.com"
                || h.ends_with(".opensubtitles.com")
                || h.ends_with(".opensubtitles.org")
        })
    {
        return Err("Unexpected subtitle download host.".into());
    }
    let body = bytes(CLIENT.get(link), SUBS, 5_000_000).await?;
    Ok((
        save_srt(&entry.movie_meta.file_path, lang, &body)?,
        lang.into(),
    ))
}
#[tauri::command]
pub async fn preview_art(name: String, poster: bool) -> Option<PathBuf> {
    if name.len() != 27 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let _permit = LIMIT.acquire().await.ok()?;
    image(
        &home().join("Library/Caches/com.atrium.mac/artwork"),
        &Value::String(format!("/{name}.jpg")),
        if poster { "w500" } else { "w1280" },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferred_language_before_popularity() {
        let row = |language: &str, id: u64| json!({"attributes":{"language":language,"files":[{"file_id":id}]}});
        let mut data = json!({"data":[row("en",1),row("zh-CN",2),row("zh-tw",3)]});
        assert_eq!(candidate(&data), Some((3, "zh-TW")));
        data["data"].as_array_mut().unwrap().pop();
        assert_eq!(candidate(&data), Some((2, "zh-CN")));
    }
    #[test]
    fn never_overwrite_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("Test.2020.mkv");
        fs::write(&movie, []).unwrap();
        let old = movie.with_extension("en.srt");
        fs::write(&old, "keep").unwrap();
        let srt = b"1\n00:00:01,000 --> 00:00:03,000\nTest\n";
        let new = save_srt(&movie, "en", srt).unwrap();
        assert_eq!(new, movie.with_extension("en.1.srt"));
        assert_eq!(fs::read_to_string(old).unwrap(), "keep");
        assert_eq!(save_srt(&movie, "en", srt).unwrap(), new);
        assert!(save_srt(&movie, "en", b"<html>").is_err())
    }
    #[test]
    fn fallback_per_field() {
        let v = merge(
            &json!({"title":"異星入境","overview":"","runtime":null}),
            &json!({"overview":"Description","runtime":116,"title":"Arrival"}),
        );
        assert_eq!(v["title"], "異星入境");
        assert_eq!(v["overview"], "Description");
        assert_eq!(v["runtime"], 116)
    }
}
