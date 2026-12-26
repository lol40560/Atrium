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
        &entry.movie_meta.media_type,
    )
}
fn cache_paths(title: &str, year: &str, media_type: &str) -> (PathBuf, PathBuf) {
    let root = home().join("Library/Caches/com.atrium.mac");
    let id = hash(&format!("{title}|{year}|{media_type}"));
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
fn normalize_tv(mut data: Value) -> Value {
    if data["title"].as_str().is_none_or(|v| v.trim().is_empty()) {
        if let Some(name) = data["name"].as_str() {
            data["title"] = json!(name);
        }
    }
    if data["release_date"].as_str().is_none_or(|v| v.trim().is_empty()) {
        if let Some(date) = data["first_air_date"].as_str() {
            data["release_date"] = json!(date);
        }
    }
    if data["runtime"].is_null() {
        if let Some(rt) = data["episode_run_time"].as_array().and_then(|a| a.first()) {
            data["runtime"] = rt.clone();
        }
    }
    data
}
async fn lookup_tmdb_kind(entry: &Entry, token: &str, is_tv: bool) -> Result<Value> {
    let search_ep = if is_tv { "search/tv" } else { "search/movie" };
    let year_key = if is_tv { "first_air_date_year" } else { "year" };
    let mut id = None;
    for lang in ["zh-TW", "en-US"] {
        let mut req = tmdb(search_ep, token, lang).query(&[("query", &entry.title)]);
        if let Some(year) = &entry.movie_meta.year {
            req = req.query(&[(year_key, year)])
        }
        let search = request(req, TMDB).await?;
        id = search["results"][0]["id"].as_u64();
        if id.is_some() {
            break;
        }
    }
    let Some(id) = id else { return Ok(Value::Null) };
    let endpoint = format!("{}/{id}", if is_tv { "tv" } else { "movie" });
    let zh = match request(tmdb(&endpoint, token, "zh-TW"), TMDB).await {
        Ok(data) => data,
        Err(e) if e.contains("404") => {
            let en = request(tmdb(&endpoint, token, "en-US"), TMDB).await?;
            return Ok(if is_tv { normalize_tv(en) } else { en });
        }
        Err(e) => return Err(e),
    };
    let zh = if is_tv { normalize_tv(zh) } else { zh };
    if ["overview", "poster_path", "backdrop_path", "title"]
        .iter()
        .any(|k| zh[k].as_str().is_none_or(|v| v.trim().is_empty()))
        || zh["runtime"].is_null()
    {
        let en = request(tmdb(&endpoint, token, "en-US"), TMDB)
            .await
            .unwrap_or_default();
        let en = if is_tv { normalize_tv(en) } else { en };
        return Ok(merge(&zh, &en));
    }
    Ok(zh)
}
async fn lookup(entry: &Entry, token: &str) -> Result<Value> {
    if entry.movie_meta.media_type == "tv" {
        lookup_tmdb_kind(entry, token, true).await
    } else {
        let movie = lookup_tmdb_kind(entry, token, false).await?;
        if !movie.is_null() {
            return Ok(movie);
        }
        lookup_tmdb_kind(entry, token, true).await
    }
}
pub fn cached_imdb_id(entry: &Entry) -> Option<String> {
    let data = cached(&paths(entry).0)?;
    data["imdb_id"]
        .as_str()
        .filter(|s| s.starts_with("tt"))
        .map(String::from)
}

fn copy_image_to_cache(src: &Path, cache_dir: &Path, key_name: &str) -> Option<PathBuf> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "jpg" | "jpeg" | "png" | "webp"))?;
    let dest = cache_dir.join(format!("{key_name}.{ext}"));
    if dest.is_file() {
        return Some(dest);
    }
    let data = fs::read(src).ok()?;
    if data.is_empty() || data.len() > 20_000_000 {
        return None;
    }
    write_cache(&dest, &data).ok()?;
    Some(dest)
}

pub fn find_local_sidecars(
    movie_path: &Path,
    root_folder: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let Some(dir) = movie_path.parent() else {
        return (None, None);
    };
    let stem = movie_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    let exts = ["jpg", "jpeg", "png", "webp"];
    let find_first = |target_dir: &Path, names: &[String]| -> Option<PathBuf> {
        for base in names {
            for ext in exts {
                let candidate = target_dir.join(format!("{base}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    };
    let poster_names = vec![
        format!("{stem}-poster"),
        stem.clone(),
        "poster".into(),
        "folder".into(),
        "cover".into(),
    ];
    let hero_names = vec![
        format!("{stem}-fanart"),
        format!("{stem}-backdrop"),
        "fanart".into(),
        "backdrop".into(),
    ];
    let mut poster = find_first(dir, &poster_names);
    let mut hero = find_first(dir, &hero_names);

    if poster.is_none() || hero.is_none() {
        let folder_poster_names: Vec<String> =
            vec!["poster".into(), "folder".into(), "cover".into()];
        let folder_hero_names: Vec<String> = vec!["fanart".into(), "backdrop".into()];
        let mut cursor = dir.parent();
        for _ in 0..4 {
            let Some(parent) = cursor else { break };
            if let Some(root) = root_folder {
                if !parent.starts_with(root) {
                    break;
                }
            }
            if poster.is_none() {
                poster = find_first(parent, &folder_poster_names);
            }
            if hero.is_none() {
                hero = find_first(parent, &folder_hero_names);
            }
            if poster.is_some() && hero.is_some() {
                break;
            }
            cursor = parent.parent();
        }
    }
    (poster, hero)
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_tvmaze_show(val: &Value) -> Option<Value> {
    let id = val.get("id")?.as_u64()?;
    let title = val.get("name")?.as_str()?;
    let image_url = val["image"]["original"]
        .as_str()
        .or_else(|| val["image"]["medium"].as_str())?;
    if !image_url.starts_with("https://") {
        return None;
    }
    let overview = val["summary"].as_str().map(strip_html_tags);
    let runtime = val["averageRuntime"]
        .as_u64()
        .or_else(|| val["runtime"].as_u64());
    let rating = val["rating"]["average"].as_f64();
    Some(json!({
        "tvmazeId": id,
        "title": title,
        "overview": overview,
        "release_date": val["premiered"],
        "runtime": runtime,
        "vote_average": rating,
        "tvmaze_artwork": image_url,
    }))
}

async fn lookup_tvmaze(entry: &Entry, cache_dir: &Path) -> Option<(Value, Option<PathBuf>)> {
    let resp = CLIENT
        .get("https://api.tvmaze.com/singlesearch/shows")
        .query(&[("q", entry.title.as_str())])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let hit = parse_tvmaze_show(&val)?;
    let art_url = hit["tvmaze_artwork"].as_str()?;
    let tid = hit["tvmazeId"].as_u64().unwrap_or(0);
    let art_path = cache_dir.join(format!("tvmaze-{tid}.jpg"));
    let poster = if art_path.is_file() {
        Some(art_path)
    } else if let Ok(img_bytes) = bytes(CLIENT.get(art_url), "TVMaze", 8_000_000).await {
        if img_bytes.starts_with(b"\xff\xd8\xff") || img_bytes.starts_with(b"\x89PNG") {
            let _ = write_cache(&art_path, &img_bytes);
            Some(art_path)
        } else {
            None
        }
    } else {
        None
    };
    Some((hit, poster))
}

pub fn parse_itunes_movie(val: &Value, title: &str, year: Option<&str>) -> Option<Value> {
    let results = val.get("results")?.as_array()?;
    let norm = |s: &str| {
        s.to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
    };
    let target = norm(title);
    let target_year = year.and_then(|y| y.parse::<i32>().ok());
    let mut best: Option<(i32, &Value)> = None;
    for r in results {
        let name = r
            .get("trackName")
            .or_else(|| r.get("collectionName"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let mut score = 0i32;
        let n = norm(name);
        if n == target && !target.is_empty() {
            score += 10;
        } else if !target.is_empty() && n.contains(&target) {
            score += 5;
        }
        if let (Some(ty), Some(ry)) = (
            target_year,
            r.get("releaseDate")
                .and_then(|v| v.as_str())
                .and_then(|s| s.get(..4))
                .and_then(|s| s.parse::<i32>().ok()),
        ) {
            if ry == ty {
                score += 8;
            } else if (ry - ty).abs() == 1 {
                score += 3;
            }
        }
        if r.get("artworkUrl100").and_then(|v| v.as_str()).is_some() {
            score += 2;
        }
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, r));
        }
    }
    let hit = best?.1;
    let artwork = hit
        .get("artworkUrl100")
        .and_then(|v| v.as_str())
        .map(|u| u.replace("100x100bb", "600x900bb"))?;
    let runtime = hit
        .get("trackTimeMillis")
        .and_then(|v| v.as_u64())
        .map(|ms| (ms as f64 / 60000.0).round() as u64);
    let hit_title = hit["trackName"]
        .as_str()
        .or_else(|| hit["collectionName"].as_str());
    Some(json!({
        "itunesId": hit["trackId"].as_u64().or_else(|| hit["collectionId"].as_u64()),
        "title": hit_title,
        "overview": hit["longDescription"].as_str().or_else(|| hit["shortDescription"].as_str()),
        "release_date": hit["releaseDate"],
        "runtime": runtime,
        "itunes_artwork": artwork,
    }))
}

async fn lookup_itunes(entry: &Entry, cache_dir: &Path) -> Option<(Value, Option<PathBuf>)> {
    let is_tv = entry.movie_meta.media_type == "tv";
    let (media, entity) = if is_tv {
        ("tvShow", "tvSeason")
    } else {
        ("movie", "movie")
    };
    for country in ["tw", "us"] {
        let resp = CLIENT
            .get("https://itunes.apple.com/search")
            .query(&[
                ("media", media),
                ("entity", entity),
                ("country", country),
                ("term", entry.title.as_str()),
                ("limit", "5"),
            ])
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            continue;
        }
        let val: Value = resp.json().await.ok()?;
        let Some(hit) = parse_itunes_movie(&val, &entry.title, entry.movie_meta.year.as_deref())
        else {
            continue;
        };
        let art_url = hit["itunes_artwork"].as_str()?;
        let tid = hit["itunesId"].as_u64().unwrap_or(0);
        let art_path = cache_dir.join(format!("itunes-{tid}.jpg"));
        let poster = if art_path.is_file() {
            Some(art_path)
        } else if let Ok(img_bytes) = bytes(CLIENT.get(art_url), "iTunes", 8_000_000).await {
            if img_bytes.starts_with(b"\xff\xd8\xff") || img_bytes.starts_with(b"\x89PNG") {
                let _ = write_cache(&art_path, &img_bytes);
                Some(art_path)
            } else {
                None
            }
        } else {
            None
        };
        return Some((hit, poster));
    }
    None
}

async fn ffmpeg_thumbnail(movie_path: &Path, cache_dir: &Path, key_hash: &str) -> Option<PathBuf> {
    if !movie_path.is_file() {
        return None;
    }
    let bin = ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .into_iter()
        .find(|p| Path::new(p).is_file())?;
    let dest = cache_dir.join(format!("ff-{key_hash}.jpg"));
    if dest.is_file() {
        return Some(dest);
    }
    let tmp = tempfile::tempdir().ok()?;
    let out_file = tmp.path().join("thumb.jpg");
    for seek in ["120", "2"] {
        let status = tokio::time::timeout(
            Duration::from_secs(6),
            tokio::process::Command::new(bin)
                .args(["-y", "-ss", seek, "-i"])
                .arg(movie_path)
                .args(["-frames:v", "1", "-vf", "scale=960:-1", "-q:v", "3"])
                .arg(&out_file)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status(),
        )
        .await;
        if let Ok(Ok(st)) = status {
            if st.success() {
                if let Ok(data) = fs::read(&out_file) {
                    if data.starts_with(b"\xff\xd8\xff") {
                        write_cache(&dest, &data).ok()?;
                        return Some(dest);
                    }
                }
            }
        }
    }
    None
}

async fn quicklook_thumbnail(movie_path: &Path, cache_dir: &Path, key_hash: &str) -> Option<PathBuf> {
    if !movie_path.is_file() {
        return None;
    }
    let dest = cache_dir.join(format!("ql-{key_hash}.png"));
    if dest.is_file() {
        return Some(dest);
    }
    let tmp = tempfile::tempdir().ok()?;
    let tmp_dir = tmp.path().to_owned();
    let movie = movie_path.to_owned();
    let status = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("/usr/bin/qlmanage")
            .args(["-t", "-s", "960", "-o"])
            .arg(&tmp_dir)
            .arg(&movie)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status(),
    )
    .await
    .ok()?
    .ok()?;
    if !status.success() {
        return None;
    }
    let generated = fs::read_dir(&tmp_dir)
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "png"))?
        .path();
    let data = fs::read(&generated).ok()?;
    if !data.starts_with(b"\x89PNG") {
        return None;
    }
    write_cache(&dest, &data).ok()?;
    Some(dest)
}

pub async fn metadata(entry: &Entry) -> Result<Value> {
    let _permit = LIMIT.acquire().await.unwrap();
    let (path, dir) = paths(entry);
    let key_hash = hash(&entry.id);

    // Layer 0: Local sidecar artwork beside the movie file or inherited from parent folders
    let root_ref = entry.movie_meta.root_folder.as_deref().map(Path::new);
    let (local_poster_src, local_hero_src) =
        find_local_sidecars(&entry.movie_meta.file_path, root_ref);
    let local_poster = local_poster_src
        .as_deref()
        .and_then(|p| copy_image_to_cache(p, &dir, &format!("local-poster-{key_hash}")));
    let local_hero = local_hero_src
        .as_deref()
        .and_then(|p| copy_image_to_cache(p, &dir, &format!("local-hero-{key_hash}")));

    let existing = cached(&path);
    let fresh = path
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|d| d.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(86400 * 14));

    // Layer 1: TMDB (when key is configured)
    let token = key(TMDB).unwrap_or_default();
    let is_third_party = |v: &Value| v.get("itunesId").is_some() || v.get("tvmazeId").is_some();
    let mut data = if fresh
        && existing.is_some()
        && existing.as_ref().is_some_and(|v| !is_third_party(v))
    {
        existing.unwrap_or_default()
    } else if !token.is_empty() {
        match lookup(entry, &token).await {
            Ok(v) => {
                if !v.is_null() {
                    let _ = write_cache(&path, &serde_json::to_vec(&v).unwrap());
                }
                v
            }
            Err(_) => existing.unwrap_or_default(),
        }
    } else {
        existing.unwrap_or_default()
    };

    let mut poster = local_poster;
    let mut hero = local_hero;

    if !data.is_null() && !is_third_party(&data) {
        if poster.is_none() {
            poster = image(&dir, &data["poster_path"], "w500").await;
        }
        if hero.is_none() {
            hero = image(&dir, &data["backdrop_path"], "w1280").await;
        }
    }

    // Layer 2a: Zero-key TVMaze lookup for TV episodes
    if poster.is_none() && entry.movie_meta.media_type == "tv" {
        if let Some((tvmaze_data, tvmaze_poster)) = lookup_tvmaze(entry, &dir).await {
            if data.is_null() {
                let _ = write_cache(&path, &serde_json::to_vec(&tvmaze_data).unwrap());
                data = tvmaze_data;
            }
            poster = tvmaze_poster;
            if hero.is_none() {
                hero = poster.clone();
            }
        }
    }

    // Layer 2b: Zero-key Apple iTunes Movie / TV Season Search fallback
    if poster.is_none() {
        if let Some((itunes_data, itunes_poster)) = lookup_itunes(entry, &dir).await {
            if data.is_null() {
                let _ = write_cache(&path, &serde_json::to_vec(&itunes_data).unwrap());
                data = itunes_data;
            }
            poster = itunes_poster;
            if hero.is_none() {
                hero = poster.clone();
            }
        }
    }

    // Layer 3: Offline macOS QuickLook or ffmpeg frame thumbnail fallback (covers .mkv)
    if poster.is_none() && hero.is_none() {
        if let Some(ql) = quicklook_thumbnail(&entry.movie_meta.file_path, &dir, &key_hash).await {
            poster = Some(ql.clone());
            hero = Some(ql);
        } else if let Some(ff) = ffmpeg_thumbnail(&entry.movie_meta.file_path, &dir, &key_hash).await
        {
            poster = Some(ff.clone());
            hero = Some(ff);
        }
    }

    if data.is_null() {
        if poster.is_none() && hero.is_none() {
            return Ok(Value::Null);
        }
        return Ok(json!({
            "title": entry.title,
            "year": entry.movie_meta.year,
            "hero": hero,
            "poster": poster,
        }));
    }
    Ok(view(&data, hero, poster))
}
pub(crate) fn cached_artwork_path(entry: &Entry) -> Option<PathBuf> {
    let (file, dir) = paths(entry);
    let data = cached(&file)?;
    for (key, size) in [("backdrop_path", "w1280"), ("poster_path", "w500")] {
        if let Some(name) = data[key].as_str().and_then(|s| s.strip_prefix('/')) {
            if !name.contains('/') {
                let p = dir.join(format!("tmdb-{size}-{name}"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn offline_metadata(row: &Value) -> Value {
    let media_type = row["movieMeta"]["mediaType"].as_str().unwrap_or("movie");
    let (file, dir) = cache_paths(
        row["title"].as_str().unwrap_or_default(),
        row["movieMeta"]["year"].as_str().unwrap_or_default(),
        media_type,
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
pub(crate) fn save_srt(movie: &Path, lang: &str, body: &[u8]) -> Result<PathBuf> {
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
    #[test]
    fn parses_itunes_movie_and_sidecars() {
        let payload = json!({
            "results": [
                {
                    "trackId": 12345,
                    "trackName": "Arrival",
                    "releaseDate": "2016-11-11T08:00:00Z",
                    "trackTimeMillis": 6960000,
                    "longDescription": "Linguist communicates with aliens.",
                    "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/100x100bb.jpg"
                }
            ]
        });
        let hit = parse_itunes_movie(&payload, "Arrival", Some("2016")).unwrap();
        assert_eq!(hit["title"], "Arrival");
        assert_eq!(hit["runtime"], 116);
        assert!(hit["itunes_artwork"].as_str().unwrap().contains("600x900bb"));

        let tmp = tempfile::tempdir().unwrap();
        let movie = tmp.path().join("MyFilm.mkv");
        let poster = tmp.path().join("poster.jpg");
        let fanart = tmp.path().join("MyFilm-fanart.png");
        fs::write(&movie, b"").unwrap();
        fs::write(&poster, b"jpg").unwrap();
        fs::write(&fanart, b"png").unwrap();
        let (p, h) = find_local_sidecars(&movie, None);
        assert_eq!(p, Some(poster));
        assert_eq!(h, Some(fanart));
    }
    #[test]
    fn inherits_parent_folder_sidecars_within_root_and_parses_tvmaze() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Movies");
        let show = root.join("The Man in the High Castle");
        let season = show.join("Season 1");
        fs::create_dir_all(&season).unwrap();
        let movie = season.join("S01E01.mkv");
        let show_poster = show.join("poster.jpg");
        let show_hero = show.join("backdrop.png");
        fs::write(&movie, b"").unwrap();
        fs::write(&show_poster, b"jpg").unwrap();
        fs::write(&show_hero, b"png").unwrap();

        let (p, h) = find_local_sidecars(&movie, Some(&root));
        assert_eq!(p, Some(show_poster));
        assert_eq!(h, Some(show_hero));

        // Do not walk above root_folder
        let outside_poster = tmp.path().join("poster.jpg");
        fs::write(&outside_poster, b"outside").unwrap();
        let standalone = root.join("Film.mkv");
        fs::write(&standalone, b"").unwrap();
        let (sp, _) = find_local_sidecars(&standalone, Some(&root));
        assert_eq!(sp, None);

        let tv_payload = json!({
            "id": 2331,
            "name": "The Man in the High Castle",
            "premiered": "2015-01-15",
            "averageRuntime": 60,
            "rating": { "average": 7.7 },
            "summary": "<p>In an alternate history, <b>Axis powers</b> won WWII.</p>",
            "image": {
                "medium": "https://static.tvmaze.com/uploads/images/medium_portrait/1/1.jpg",
                "original": "https://static.tvmaze.com/uploads/images/original_untouched/1/1.jpg"
            }
        });
        let hit = parse_tvmaze_show(&tv_payload).unwrap();
        assert_eq!(hit["tvmazeId"], 2331);
        assert_eq!(hit["title"], "The Man in the High Castle");
        assert_eq!(hit["runtime"], 60);
        assert_eq!(hit["overview"], "In an alternate history, Axis powers won WWII.");
        assert!(hit["tvmaze_artwork"].as_str().unwrap().contains("original_untouched"));
    }
}
