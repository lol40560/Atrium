use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::LazyLock,
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Movie {
    pub file_path: PathBuf,
    pub year: Option<String>,
    pub resolution: Option<String>,
    pub codec: Option<String>,
    pub subtitle_paths: Vec<PathBuf>,
    pub languages: Vec<String>,
    pub added: u64,
    #[serde(default)]
    pub downloading: bool,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: Option<String>,
    pub media_type: String,
    pub root_folder: Option<String>,
    pub relative_folders: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub movie_meta: Movie,
}
#[derive(Serialize)]
pub struct Scan {
    pub movies: Vec<Entry>,
    pub warnings: Vec<String>,
}
pub fn hash(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}
static YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:19[0-9]{2}|20[0-9]{2})\b").unwrap());
static RES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(2160p?|1080[pi]?|720p?|480p?|576p?|4320p?|4k|8k|uhd)\b").unwrap()
});
static CODEC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(x26[45]|h[ .-]?26[45]|hevc|avc|av1|xvid|divx|vp9|prores)\b").unwrap()
});
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(web[ .-]?(dl|rip)|bluray|blu[ .-]ray|remux|b[dr]rip|bdrip|dvdrip|hdtv|hdr10\+?|hdr|dv|dolby[ .-]vision|dts|aac|ddp|atmos|proper|repack|extended|unrated|imax|director.s cut)\b").unwrap()
});
static GROUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\[[^\]]+\][ ._-]*)+").unwrap());
static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:S(\d{1,2})[ ._-]*E(\d{1,3})|(\d{1,2})x(\d{1,3}))\b").unwrap()
});
static TECH_PAREN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\(\[](?:[^)\]]*\b(?:2160p?|1080[pi]?|720p?|480p?|576p?|4320p?|4k|8k|uhd|x26[45]|h[ .-]?26[45]|hevc|avc|av1|web[ .-]?(?:dl|rip)|bluray|blu[ .-]ray|remux|b[dr]rip|dvdrip|hdtv|hdr10\+?|hdr|aac|ddp|dts|atmos|10bit|8bit|amzn|nf|dsnp|atvp|hmax)\b[^)\]]*)[\)\]]").unwrap()
});
#[derive(Debug, PartialEq, Eq)]
struct ParsedName {
    title: String,
    year: Option<String>,
    resolution: Option<String>,
    codec: Option<String>,
    season: Option<u32>,
    episode: Option<u32>,
    episode_title: Option<String>,
    media_type: String,
}
fn parse(stem: &str) -> ParsedName {
    let clean = GROUP.replace(stem, "").replace(['.', '_'], " ");
    let res = RES.find(&clean);
    let codec = CODEC.find(&clean);
    let trim = |c: char| c.is_whitespace() || "()[]{}-".contains(c);
    let resolution = res.map(|m| match m.as_str().to_ascii_lowercase().as_str() {
        "uhd" | "4k" | "2160" | "2160p" => "4K".into(),
        "4320" | "4320p" | "8k" => "8K".into(),
        s => format!("{}p", s.trim_end_matches(['p', 'i'])),
    });
    let codec_str = codec.map(|m| {
        match m
            .as_str()
            .replace([' ', '.', '-'], "")
            .to_ascii_uppercase()
            .as_str()
        {
            "X265" | "H265" | "HEVC" => "HEVC".into(),
            "X264" | "H264" | "AVC" => "H.264".into(),
            s => s.into(),
        }
    });

    if let Some(caps) = EPISODE.captures(&clean) {
        let ep_match = caps.get(0).unwrap();
        let season = caps
            .get(1)
            .or_else(|| caps.get(3))
            .and_then(|m| m.as_str().parse::<u32>().ok());
        let episode = caps
            .get(2)
            .or_else(|| caps.get(4))
            .and_then(|m| m.as_str().parse::<u32>().ok());
        let before = &clean[..ep_match.start()];
        let year = YEAR
            .find_iter(before)
            .filter(|m| !before[..m.start()].trim_matches(trim).is_empty())
            .last();
        let raw_title = before[..year.map_or(before.len(), |m| m.start())]
            .trim_matches(trim)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let after = &clean[ep_match.end()..];
        let end_after = [
            RES.find(after).map(|m| m.start()),
            CODEC.find(after).map(|m| m.start()),
            TAG.find(after).map(|m| m.start()),
            TECH_PAREN.find(after).map(|m| m.start()),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(after.len());
        let ep_title = after[..end_after]
            .trim_matches(trim)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        return ParsedName {
            title: if raw_title.is_empty() {
                stem.to_string()
            } else {
                raw_title
            },
            year: year.map(|m| m.as_str().to_string()),
            resolution,
            codec: codec_str,
            season,
            episode,
            episode_title: (!ep_title.is_empty()).then_some(ep_title),
            media_type: "tv".into(),
        };
    }

    let end = [res, codec, TAG.find(&clean)]
        .into_iter()
        .flatten()
        .filter(|m| m.start() > 0)
        .map(|m| m.start())
        .min()
        .unwrap_or(clean.len());
    let year = YEAR
        .find_iter(&clean[..end])
        .filter(|m| !clean[..m.start()].trim_matches(trim).is_empty())
        .last();
    let title = clean[..year.map_or(end, |m| m.start())]
        .trim_matches(trim)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    ParsedName {
        title: if title.is_empty() {
            stem.to_string()
        } else {
            title
        },
        year: year.map(|m| m.as_str().to_string()),
        resolution,
        codec: codec_str,
        season: None,
        episode: None,
        episode_title: None,
        media_type: "movie".into(),
    }
}
pub fn language(suffix: &str) -> String {
    let lang = suffix.to_lowercase().replace('_', "-");
    let terms = lang
        .split(['.', ' ', '[', ']', '(', ')'])
        .collect::<Vec<_>>();
    for (label, aliases) in [
        (
            "zh-TW",
            &[
                "zh-tw", "zh-hant", "zht", "cht", "big5", "繁體", "繁中", "繁体", "tc",
            ][..],
        ),
        (
            "zh-CN",
            &[
                "zh-cn", "zh-hans", "zhs", "chs", "簡體", "简体", "简中", "sc",
            ],
        ),
        ("en", &["en", "english", "eng", "en-us", "en-gb"]),
        ("zh", &["zh", "chi", "zho", "chinese"]),
        ("ja", &["ja", "jpn", "japanese"]),
        ("ko", &["ko", "kor", "korean"]),
        ("fr", &["fr", "fre", "fra"]),
        ("es", &["es", "spa"]),
        ("de", &["de", "ger", "deu"]),
    ] {
        if terms.iter().any(|term| aliases.contains(term)) {
            return label.into();
        }
    }
    terms
        .iter()
        .find(|t| (2..=3).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or(&"und")
        .to_string()
}
fn sidecars(stem: &str, files: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let base = stem.to_lowercase();
    let mut subs = files
        .iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_lowercase();
            let suffix = name.strip_prefix(&base)?;
            if !suffix.is_empty() && !suffix.starts_with(['.', ' ', '_', '-', '[', '(']) {
                return None;
            }
            let suffix = suffix.trim_start_matches(['.', ' ', '_', '-']);
            if YEAR.is_match(suffix)
                || suffix
                    .split(['.', ' '])
                    .next()
                    .is_some_and(|s| !s.is_empty() && s.parse::<u16>().is_ok())
            {
                return None;
            }
            Some((path.clone(), language(suffix)))
        })
        .collect::<Vec<_>>();
    subs.sort_by_key(|(path, lang)| {
        (
            ["zh-TW", "zh-CN", "en"]
                .iter()
                .position(|k| k == lang)
                .unwrap_or(3),
            path.clone(),
        )
    });
    subs.into_iter().unzip()
}
pub fn scan(roots: Vec<PathBuf>) -> Scan {
    let mut out = Scan {
        movies: vec![],
        warnings: vec![],
    };
    let mut videos: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut partials: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut subs: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut visited = HashSet::new();
    for root in roots {
        if !root.is_absolute() || !root.is_dir() {
            out.warnings
                .push(format!("Folder offline: {}", root.display()));
            continue;
        }
        let root = root.canonicalize().unwrap_or(root);
        for result in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.') {
                    return false;
                }
                !e.file_type().is_dir() || visited.insert(e.path().to_owned())
            })
        {
            let file = match result {
                Ok(v) => v,
                Err(e) => {
                    if out.warnings.len() < 10 {
                        out.warnings.push(e.to_string())
                    }
                    continue;
                }
            };
            if !file.file_type().is_file() || file.path().to_str().is_none() {
                continue;
            }
            let path = file.into_path();
            match path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "mkv" | "mp4" | "avi" | "mov" => {
                    videos.entry(path).or_insert_with(|| root.clone());
                }
                "part" | "crdownload" | "aria2" | "download" | "tmp" => {
                    if let (Some(parent), Some(name)) = (
                        path.parent(),
                        path.file_name().and_then(|n| n.to_str()),
                    ) {
                        partials
                            .entry(parent.to_owned())
                            .or_default()
                            .insert(name.to_ascii_lowercase());
                    }
                }
                "srt" | "ass" | "vtt" => subs
                    .entry(path.parent().unwrap().to_owned())
                    .or_default()
                    .push(path),
                _ => {}
            }
        }
    }
    const PARTIAL_EXTS: &[&str] = &["part", "crdownload", "aria2", "download", "tmp"];
    let mut pending_growth: Vec<(PathBuf, u64)> = Vec::new();
    let mut flagged_paths: HashSet<PathBuf> = HashSet::new();
    for path in videos.keys() {
        let parent = path.parent().unwrap();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let stem = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let has_sibling_partial = partials.get(parent).is_some_and(|set| {
            PARTIAL_EXTS.iter().any(|ext| {
                set.contains(&format!("{file_name}.{ext}"))
                    || set.contains(&format!("{stem}.{ext}"))
            })
        });
        if has_sibling_partial {
            flagged_paths.insert(path.clone());
            continue;
        }
        if let Ok(meta) = fs::metadata(path) {
            let recently_modified = meta
                .modified()
                .ok()
                .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age <= std::time::Duration::from_secs(10));
            if recently_modified {
                pending_growth.push((path.clone(), meta.len()));
            }
        }
    }
    if !pending_growth.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(150));
        for (path, size_before) in pending_growth {
            if fs::metadata(&path)
                .map(|m| m.len())
                .is_ok_and(|size_after| size_after != size_before)
            {
                flagged_paths.insert(path);
            }
        }
    }
    for (path, root) in videos {
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let parsed = parse(stem);
        let (subtitle_paths, languages) = sidecars(
            stem,
            subs.get(path.parent().unwrap())
                .map_or(&[], |v| v.as_slice()),
        );
        let added = fs::metadata(&path)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let downloading = flagged_paths.contains(&path);
        let relative_folders = path
            .parent()
            .and_then(|p| p.strip_prefix(&root).ok())
            .map(|rel| {
                rel.components()
                    .filter_map(|c| match c {
                        std::path::Component::Normal(s) => s.to_str().map(String::from),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let root_folder = Some(root.to_string_lossy().into_owned());
        out.movies.push(Entry {
            id: format!("movie:{}", hash(path.to_str().unwrap())),
            title: parsed.title,
            movie_meta: Movie {
                file_path: path,
                year: parsed.year,
                resolution: parsed.resolution,
                codec: parsed.codec,
                subtitle_paths,
                languages,
                added,
                downloading,
                season: parsed.season,
                episode: parsed.episode,
                episode_title: parsed.episode_title,
                media_type: parsed.media_type,
                root_folder,
                relative_folders,
            },
        })
    }
    out.movies.sort_by(|a, b| {
        b.movie_meta
            .added
            .cmp(&a.movie_meta.added)
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_names() {
        let br = parse("[Group] Blade.Runner.2049.2017.2160p.UHD.BluRay.x265-GRP");
        assert_eq!(br.title, "Blade Runner 2049");
        assert_eq!(br.year.as_deref(), Some("2017"));
        assert_eq!(br.resolution.as_deref(), Some("4K"));
        assert_eq!(br.codec.as_deref(), Some("HEVC"));
        assert_eq!(br.media_type, "movie");
        assert_eq!(br.season, None);
        assert_eq!(br.episode, None);

        let w = parse("1917 (2019) [1080p] WEB-DL H.264");
        assert_eq!(w.title, "1917");
        assert_eq!(w.year.as_deref(), Some("2019"));
        assert_eq!(w.resolution.as_deref(), Some("1080p"));
        assert_eq!(w.codec.as_deref(), Some("H.264"));
        assert_eq!(w.media_type, "movie");

        assert_eq!(parse("天空之城_1986_BluRay").title, "天空之城");
        assert_eq!(parse("2001.A.Space.Odyssey").title, "2001 A Space Odyssey");
    }
    #[test]
    fn tv_episode_names_and_relative_folders() {
        let man = parse(
            "The Man in the High Castle (2015) - S01E01 - The New World (1080p AMZN WEB-DL x265 MONOLITH)",
        );
        assert_eq!(man.title, "The Man in the High Castle");
        assert_eq!(man.year.as_deref(), Some("2015"));
        assert_eq!(man.season, Some(1));
        assert_eq!(man.episode, Some(1));
        assert_eq!(man.episode_title.as_deref(), Some("The New World"));
        assert_eq!(man.media_type, "tv");
        assert_eq!(man.resolution.as_deref(), Some("1080p"));
        assert_eq!(man.codec.as_deref(), Some("HEVC"));

        let hp = parse("Harry.Potter.S01E01.The.Boy.Who.Lived.1080p.WEBRip.10Bit.DDP5.1.x265-NeoNoir");
        assert_eq!(hp.title, "Harry Potter");
        assert_eq!(hp.season, Some(1));
        assert_eq!(hp.episode, Some(1));
        assert_eq!(hp.episode_title.as_deref(), Some("The Boy Who Lived"));
        assert_eq!(hp.media_type, "tv");

        let alt = parse("My.Show.2x05.Night.Shift.720p");
        assert_eq!(alt.title, "My Show");
        assert_eq!(alt.season, Some(2));
        assert_eq!(alt.episode, Some(5));
        assert_eq!(alt.episode_title.as_deref(), Some("Night Shift"));
        assert_eq!(alt.media_type, "tv");

        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Movies");
        let ep_dir = root.join("The Man in the High Castle/Season 1");
        fs::create_dir_all(&ep_dir).unwrap();
        fs::write(ep_dir.join("The Man in the High Castle (2015) - S01E01 - The New World.mkv"), "").unwrap();
        let out = scan(vec![root]);
        assert_eq!(out.movies.len(), 1);
        assert_eq!(
            out.movies[0].movie_meta.relative_folders,
            vec!["The Man in the High Castle", "Season 1"]
        );
        assert!(out.movies[0].movie_meta.root_folder.is_some());
    }
    #[test]
    fn filters_partial_movie_downloads() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Downloads");
        fs::create_dir_all(&dir).unwrap();
        for f in [
            "Complete.mkv",
            "InProgressPart.mkv",
            "InProgressPart.mkv.part",
            "InProgressAria.mp4",
            "InProgressAria.mp4.aria2",
            "Incomplete.mkv.crdownload",
            "Incomplete2.mp4.download",
            "Incomplete3.mov.tmp",
            "Standalone.part",
        ] {
            fs::write(dir.join(f), "data").unwrap();
        }
        let out = scan(vec![dir]);
        // Standalone incomplete extensions must never appear as movies.
        assert_eq!(out.movies.len(), 3);
        let find = |title: &str| out.movies.iter().find(|m| m.title == title).unwrap();
        assert!(!find("Complete").movie_meta.downloading);
        assert!(find("InProgressPart").movie_meta.downloading);
        assert!(find("InProgressAria").movie_meta.downloading);
    }
    #[test]
    fn recursive_multi_root_and_subtitles() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("SSD/Disc 1");
        fs::create_dir_all(&dir).unwrap();
        for f in [
            "Movie.MKV",
            "Movie.zh_TW.SRT",
            "Movie.en.ass",
            "Movie.vtt",
            "Movie2.srt",
            "Movie.2023.en.srt",
            "Movie2.Mp4",
            "Film.MOV",
            "Film.avi",
            "junk.txt",
        ] {
            fs::write(dir.join(f), "").unwrap()
        }
        std::os::unix::fs::symlink(t.path(), dir.join("loop")).unwrap();
        let out = scan(vec![dir, t.path().into(), t.path().join("Missing")]);
        assert_eq!(out.movies.len(), 4);
        assert_eq!(out.warnings.len(), 1);
        let m = out.movies.iter().find(|m| m.title == "Movie").unwrap();
        assert_eq!(m.movie_meta.languages, ["zh-TW", "en", "und"]);
    }
}
