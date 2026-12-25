use crate::crossover::locator::home;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime},
};
use tauri::Url;

/// Configure your GitHub `owner/repo` slug here (or pass `ATRIUM_GITHUB_REPO` at build time).
/// Leaving this empty keeps update checking cleanly disabled with zero network requests.
pub const DEFAULT_GITHUB_REPO: &str = "lol40560/Atrium";

const CHECK_TTL: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: Option<String>,
    pub update_available: bool,
    pub configured: bool,
}

fn cache_path() -> PathBuf {
    home().join("Library/Caches/com.atrium.mac/update_check.json")
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    match (parse_semver(current), parse_semver(latest_tag)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

pub fn valid_repo_slug(slug: &str) -> Option<String> {
    let trimmed = slug.trim().trim_matches('/');
    let (owner, repo) = trimmed.split_once('/')?;
    if owner.is_empty()
        || repo.is_empty()
        || repo.contains('/')
        || !owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || !repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

pub fn parse_github_release(payload: &Value, current: &str) -> UpdateCheckResult {
    let tag = payload
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(String::from);
    let url = payload
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| is_safe_github_url(u))
        .map(String::from);
    let update_available = tag
        .as_deref()
        .is_some_and(|t| is_newer_version(current, t));
    UpdateCheckResult {
        current_version: current.into(),
        latest_version: tag,
        release_url: url,
        update_available,
        configured: true,
    }
}

pub fn is_safe_github_url(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| h.eq_ignore_ascii_case("github.com"))
    })
}

fn read_cached() -> Option<UpdateCheckResult> {
    let path = cache_path();
    let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    if SystemTime::now().duration_since(mtime).ok()? > CHECK_TTL {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[tauri::command]
pub async fn check_for_updates(repo: Option<String>) -> UpdateCheckResult {
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let configured_slug = repo
        .as_deref()
        .and_then(valid_repo_slug)
        .or_else(|| option_env!("ATRIUM_GITHUB_REPO").and_then(valid_repo_slug))
        .or_else(|| valid_repo_slug(DEFAULT_GITHUB_REPO));

    let Some(slug) = configured_slug else {
        return UpdateCheckResult {
            current_version: current,
            latest_version: None,
            release_url: None,
            update_available: false,
            configured: false,
        };
    };

    if let Some(cached) = read_cached() {
        if cached.current_version == current {
            return cached;
        }
    }

    let api_url = format!("https://api.github.com/repos/{slug}/releases/latest");
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent(format!("Atrium/{current} (macOS)"))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return UpdateCheckResult {
                current_version: current,
                latest_version: None,
                release_url: None,
                update_available: false,
                configured: true,
            };
        }
    };

    let Ok(resp) = client
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    else {
        return UpdateCheckResult {
            current_version: current,
            latest_version: None,
            release_url: None,
            update_available: false,
            configured: true,
        };
    };
    if !resp.status().is_success() {
        return UpdateCheckResult {
            current_version: current,
            latest_version: None,
            release_url: None,
            update_available: false,
            configured: true,
        };
    }
    let Ok(json) = resp.json::<Value>().await else {
        return UpdateCheckResult {
            current_version: current,
            latest_version: None,
            release_url: None,
            update_available: false,
            configured: true,
        };
    };

    let result = parse_github_release(&json, &current);
    let _ = crate::storage::write(&cache_path(), &result);
    result
}

#[tauri::command]
pub async fn open_release_url(url: String) -> Result<(), String> {
    if !is_safe_github_url(&url) {
        return Err("Only HTTPS GitHub release links are allowed.".into());
    }
    if tokio::process::Command::new("/usr/bin/open")
        .arg(&url)
        .status()
        .await
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("macOS could not open the release page.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("1.0.0", "v1.0.1"));
        assert!(is_newer_version("1.0.0", "v1.2.0"));
        assert!(is_newer_version("1.0.0", "2.0.0"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("1.0.0", "v1.0.0-rc1"));
        assert!(!is_newer_version("1.0.0", "not-a-tag"));
    }

    #[test]
    fn validates_repo_slug_and_github_url() {
        assert_eq!(valid_repo_slug("alice/atrium").as_deref(), Some("alice/atrium"));
        assert!(valid_repo_slug("").is_none());
        assert!(valid_repo_slug("alice/atrium/extra").is_none());
        assert!(valid_repo_slug("bad slug/repo").is_none());

        assert!(is_safe_github_url("https://github.com/alice/atrium/releases/tag/v1.1.0"));
        assert!(!is_safe_github_url("http://github.com/alice/atrium"));
        assert!(!is_safe_github_url("https://evil.example.com/release"));
    }

    #[test]
    fn parses_github_release_payload() {
        let payload = json!({
            "tag_name": "v1.1.0",
            "html_url": "https://github.com/alice/atrium/releases/tag/v1.1.0"
        });
        let r = parse_github_release(&payload, "1.0.0");
        assert!(r.update_available);
        assert_eq!(r.latest_version.as_deref(), Some("v1.1.0"));
    }
}
