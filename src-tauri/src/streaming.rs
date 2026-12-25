use crate::{crossover::locator::home, native::scanner};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tauri::{webview::NewWindowResponse, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const TV: &str = "https://www.youtube.com/tv";
fn https(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "Enter a valid HTTPS address.")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use an HTTPS address without credentials.".into());
    }
    Ok(url)
}
fn host(url: &Url) -> &str {
    let name = url.host_str().unwrap_or_default().trim_end_matches('.');
    name.strip_prefix("www.").unwrap_or(name)
}
fn protected(url: &Url) -> bool {
    ["netflix.com", "disneyplus.com"]
        .iter()
        .any(|d| host(url) == *d || host(url).ends_with(&format!(".{d}")))
}
fn safari_site(path: &Path) -> Option<String> {
    if path.extension()? != "app" || path.is_symlink() {
        return None;
    }
    let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
    let fields = info.as_dictionary()?;
    if !fields
        .get("CFBundleIdentifier")?
        .as_string()?
        .starts_with("com.apple.Safari.WebApp.")
    {
        return None;
    }
    let start = fields
        .get("Manifest")
        .and_then(|m| m.as_dictionary())
        .and_then(|d| d.get("start_url"))
        .and_then(|v| v.as_string());
    let manifest = fields
        .get("WKManifestURL")
        .and_then(|v| v.as_string())
        .and_then(|s| https(s).ok());
    let site = match start {
        Some(s) if s.starts_with('/') => manifest?.join(s).ok()?,
        Some(s) => https(s).ok()?,
        None => manifest?,
    };
    Some(host(&site).into())
}
fn discover(dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut sites = BTreeMap::new();
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .collect();
    files.sort();
    for path in files {
        if let Some(site) = safari_site(&path) {
            sites.entry(site).or_insert(path);
        }
    }
    sites
}
#[tauri::command]
pub async fn safari_apps() -> Result<BTreeMap<String, PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(|| discover(&home().join("Applications")))
        .await
        .map_err(|e| e.to_string())
}
#[derive(serde::Deserialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    SafariWebapp,
    ExternalUrl,
    EmbeddedWebview,
    Setup,
}
fn validate(url: &Url, mode: &Mode) -> Result<(), String> {
    match mode {
        Mode::ExternalUrl if protected(url) => Err("Use a Safari web app for this service.".into()),
        Mode::EmbeddedWebview if url.as_str() != TV => {
            Err("Only YouTube TV can open in this window.".into())
        }
        _ => Ok(()),
    }
}
fn tv_navigation(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && matches!(
            host(url),
            "youtube.com" | "accounts.google.com" | "consent.youtube.com" | "consent.google.com"
        )
}
// AppKit performClose: ignores borderless windows. Route the standard
// shortcut through Tauri while preserving the rest of the native menus.
pub fn menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    let menu = Menu::default(app)?;
    for item in menu.items()? {
        let MenuItemKind::Submenu(sub) = item else {
            continue;
        };
        if sub.text()? == "Window" {
            sub.remove_at(0)?;
            sub.insert(
                &MenuItem::with_id(app, "music", "Spotify", true, Some("CmdOrCtrl+M"))?,
                0,
            )?;
        }
        if sub.text()? == "File" {
            sub.remove_at(0)?;
            sub.insert(
                &MenuItem::with_id(
                    app,
                    "close-focused",
                    "Close Window",
                    true,
                    Some("CmdOrCtrl+W"),
                )?,
                0,
            )?;
        }
    }
    Ok(menu)
}
pub fn handle_menu(app: &tauri::AppHandle, event: tauri::menu::MenuEvent) {
    if event.id().as_ref() == "music" {
        use tauri::Emitter;
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_focus();
            let _ = main.emit("spotify-drawer", ());
        }
        return;
    }
    if event.id().as_ref() != "close-focused" {
        return;
    }
    for window in app.webview_windows().values() {
        if window.is_focused().unwrap_or(false) {
            let _ = window.close();
            if window.label() == "youtube-tv" {
                if let Some(main) = app.get_webview_window("main") {
                    let _ = main.set_focus();
                }
            }
            break;
        }
    }
}
const UA: &str = include_str!("../../src/tv-ua.txt");
#[tauri::command]
pub async fn open_youtube_tv(
    app: tauri::AppHandle,
    user_agent: Option<String>,
) -> Result<(), String> {
    let ua = user_agent
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .unwrap_or(UA);
    if ua.len() > 512 || !ua.bytes().all(|x| (32..127).contains(&x)) {
        return Err("Invalid TV user agent".into());
    }
    open_tv(&app, https(TV)?, ua).map_err(|e| e.to_string())
}
fn emit_tv_state(app: &tauri::AppHandle, open: bool) {
    use tauri::Emitter;
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit("youtube-tv-state", open);
    }
}
#[tauri::command]
pub fn youtube_tv_open(app: tauri::AppHandle) -> bool {
    app.get_webview_window("youtube-tv").is_some()
}
fn open_tv(app: &tauri::AppHandle, url: Url, ua: &str) -> tauri::Result<()> {
    if let Some(tv) = app.get_webview_window("youtube-tv") {
        tv.unminimize()?;
        tv.show()?;
        tv.set_focus()?;
        emit_tv_state(app, true);
        return Ok(());
    }
    let handle = app.clone();
    WebviewWindowBuilder::new(app, "youtube-tv", WebviewUrl::External(url))
        .title("YouTube TV")
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .user_agent(ua)
        .profile_identifier(*b"Atrium-YouTubeTV")
        .initialization_script(include_str!("youtube_tv.js"))
        .inner_size(1152., 648.)
        .center()
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .on_navigation(tv_navigation)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?
        .on_window_event(move |event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                emit_tv_state(&handle, false);
            }
        });
    emit_tv_state(app, true);
    Ok(())
}
#[tauri::command]
pub async fn launch_stream(app: tauri::AppHandle, url: String, mode: Mode) -> Result<(), String> {
    let url = https(&url)?;
    validate(&url, &mode)?;
    match mode {
        Mode::SafariWebapp => {
            let sites = safari_apps().await?;
            let path = sites.get(host(&url)).ok_or("SETUP_REQUIRED")?;
            scanner::open("-a", path).await
        }
        Mode::EmbeddedWebview => open_tv(&app, url, UA).map_err(|e| e.to_string()),
        Mode::ExternalUrl | Mode::Setup => {
            let mut cmd = tokio::process::Command::new("/usr/bin/open");
            if mode == Mode::Setup {
                cmd.args(["-b", "com.apple.Safari"]);
            }
            if cmd
                .arg(url.as_str())
                .status()
                .await
                .map_err(|e| e.to_string())?
                .success()
            {
                Ok(())
            } else {
                Err("macOS could not open this website.".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_safari_metadata_not_filename() {
        let tmp = tempfile::tempdir().unwrap();
        for (name, id, site) in [
            (
                "Films",
                "com.apple.Safari.WebApp.1",
                "https://www.netflix.com/browse",
            ),
            (
                "Disney+",
                "com.apple.Safari.WebApp.2",
                "https://disneyplus.com/",
            ),
            ("YouTube", "org.other.app", "https://www.youtube.com"),
            (
                "Netflix",
                "com.apple.Safari.WebApp.3",
                "https://netflix.com.example.org",
            ),
        ] {
            let dir = tmp.path().join(format!("{name}.app/Contents"));
            fs::create_dir_all(&dir).unwrap();
            plist::to_file_xml(
                dir.join("Info.plist"),
                &serde_json::json!({"CFBundleIdentifier":id,"Manifest":{"start_url":site}}),
            )
            .unwrap();
        }
        let map = discover(tmp.path());
        assert!(map["netflix.com"].ends_with("Films.app"));
        assert!(map["disneyplus.com"].ends_with("Disney+.app"));
        assert!(!map.contains_key("youtube.com"));
    }
    #[test]
    fn reject_unsafe_schemes_and_credentials() {
        for s in [
            "file:///Applications",
            "javascript:alert(1)",
            "http://localhost",
            "https://x:y@netflix.com",
            "bad",
        ] {
            assert!(https(s).is_err())
        }
    }
    #[test]
    fn restrict_remote_window_and_drm() {
        for s in [
            "https://www.netflix.com",
            "https://watch.disneyplus.com",
            "https://NETFLIX.COM./",
        ] {
            let url = https(s).unwrap();
            assert!(validate(&url, &Mode::ExternalUrl).is_err());
            assert!(validate(&url, &Mode::SafariWebapp).is_ok());
            assert!(validate(&url, &Mode::Setup).is_ok());
            assert!(validate(&url, &Mode::EmbeddedWebview).is_err())
        }
        assert!(validate(&https(TV).unwrap(), &Mode::EmbeddedWebview).is_ok());
        assert!(!tv_navigation(
            &https("https://youtube.com.fake.org/tv").unwrap()
        ));
        assert!(!tv_navigation(&Url::parse("tauri://localhost").unwrap()));
    }
}
