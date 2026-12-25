use std::{io::Write, path::PathBuf, sync::LazyLock, time::Duration};
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
});
static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(5);
#[tauri::command]
pub async fn artwork(id: u32, kind: String) -> Option<PathBuf> {
    let names: &[&str] = match kind.as_str() {
        "poster" => &[
            "library_600x900_2x.jpg",
            "library_600x900.jpg",
            "header.jpg",
        ],
        "hero" => &["library_hero.jpg"],
        "logo" => &["logo.png"],
        "tile" => &["header.jpg"],
        _ => return None,
    };
    let dir = crate::crossover::locator::home().join("Library/Caches/com.atrium.mac/artwork");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(format!(
        "{id}-{kind}.{}",
        if kind == "logo" { "png" } else { "jpg" }
    ));
    if out.is_file() {
        return Some(out);
    }
    let local = crate::crossover::locator::home()
        .join("Library/Application Support/Steam/appcache/librarycache")
        .join(id.to_string());
    for name in names
        .iter()
        .copied()
        .chain((kind == "tile").then_some("library_header.jpg"))
    {
        let path = local.join(name);
        if path.is_symlink()
            || !path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 24_000_000)
        {
            continue;
        }
        if let Ok(bytes) = std::fs::read(path) {
            if bytes.starts_with(b"\xff\xd8\xff") || bytes.starts_with(b"\x89PNG") {
                let mut tmp = tempfile::NamedTempFile::new_in(&dir).ok()?;
                tmp.write_all(&bytes).ok()?;
                tmp.persist(&out).ok()?;
                return Some(out);
            }
        }
    }
    let _permit = LIMIT.acquire().await.ok()?;
    for name in names {
        let url = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/{name}"
        );
        let Ok(response) = CLIENT.get(url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(bytes) = response.bytes().await else {
            continue;
        };
        if !bytes.starts_with(b"\xff\xd8\xff") && !bytes.starts_with(b"\x89PNG") {
            continue;
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).ok()?;
        tmp.write_all(&bytes).ok()?;
        tmp.persist(&out).ok()?;
        return Some(out);
    }
    None
}

#[tauri::command]
pub async fn cached_scenes() -> std::collections::HashMap<String, PathBuf> {
    let dir = crate::crossover::locator::home().join("Library/Caches/com.atrium.mac/artwork");
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let filename = f.file_name();
            let id = filename
                .to_str()?
                .strip_suffix("-hero.jpg")?
                .parse::<u32>()
                .ok()?;
            f.file_type()
                .ok()?
                .is_file()
                .then(|| (id.to_string(), f.path()))
        })
        .collect()
}
