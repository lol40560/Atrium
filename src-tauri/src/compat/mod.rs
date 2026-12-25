pub mod engine;
pub mod external;
pub mod hardware;
pub mod prereqs;
pub mod sniffer;
pub mod verdicts;

use crate::crossover::{bottle_conf, launcher, locator};
use engine::{CompatibilityReport, EvalInput};
use hardware::HardwareProfile;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    time::Instant,
};
use tauri::{State, Url};

#[tauri::command]
pub async fn get_hardware_profile(custom: Option<String>) -> HardwareProfile {
    let custom = custom.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || hardware::detect(&custom))
        .await
        .unwrap_or_else(|_| hardware::detect(""))
}

fn effective_env(
    item: &Value,
    overrides: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if let Some(obj) = item["settings"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                env.insert(k.clone(), s.to_owned());
            }
        }
    }
    if let Some(ov) = overrides {
        for (k, v) in ov {
            env.insert(k.clone(), v.clone());
        }
    }
    env
}

fn build_report(
    item: &Value,
    hw: &HardwareProfile,
    overrides: Option<&BTreeMap<String, String>>,
    steam: Option<&external::SteamStoreMeta>,
    awacy_entries: Option<&[external::AwacyEntry]>,
    pcgw: Option<&external::PcgwMeta>,
) -> CompatibilityReport {
    let id = item["id"].as_str().unwrap_or("");
    let title = item["title"].as_str().unwrap_or("");
    let kind = item["kind"].as_str().unwrap_or("macos_native");
    let platform = item["emulatorMeta"]["platform"].as_str();
    let app_id = item["crossoverMeta"]["appId"]
        .as_str()
        .or_else(|| item["nativeMeta"]["steamAppId"].as_str());

    let sniff = match kind {
        "crossover_steam" => item["crossoverMeta"]["installDir"]
            .as_str()
            .map(Path::new)
            .map(sniffer::sniff_crossover_dir)
            .unwrap_or_default(),
        "macos_native" => {
            let app_path = item["nativeMeta"]["appPath"].as_str().map(Path::new);
            let install_dir = item["nativeMeta"]["installDir"].as_str().map(Path::new);
            sniffer::sniff_macos_app(app_path, install_dir)
        }
        _ => sniffer::SniffResult::default(),
    };

    let recipe = external::find_recipe(app_id, title);
    let awacy = awacy_entries.and_then(|list| external::match_awacy(list, title, app_id));

    let env = effective_env(item, overrides);
    let user_verdict = verdicts::get_verdict(id);
    let throttled = verdicts::last_throttled_unix(id).is_some();

    engine::evaluate(&EvalInput {
        item_id: id,
        title,
        kind,
        platform,
        hardware: hw,
        sniff: &sniff,
        recipe,
        steam,
        awacy: awacy.as_ref(),
        pcgw,
        current_env: &env,
        user_verdict: user_verdict.as_ref(),
        throttled_recently: throttled,
    })
}

#[tauri::command]
pub async fn get_compatibility_report(
    state: State<'_, crate::Runtime>,
    item_id: String,
    custom: Option<String>,
    env_overrides: Option<BTreeMap<String, String>>,
    enrich: Option<bool>,
) -> Result<CompatibilityReport, String> {
    let item = state.game(&item_id)?;
    let custom = custom.unwrap_or_default();
    let enrich = enrich.unwrap_or(false);
    let app_id = item["crossoverMeta"]["appId"]
        .as_str()
        .or_else(|| item["nativeMeta"]["steamAppId"].as_str())
        .map(String::from);

    let steam = match &app_id {
        Some(aid) => external::fetch_steam_store(aid, enrich).await,
        None => None,
    };
    let awacy = external::fetch_awacy(enrich).await;
    let pcgw = match &app_id {
        Some(aid) => external::fetch_pcgw(aid, enrich).await,
        None => None,
    };

    tauri::async_runtime::spawn_blocking(move || {
        let hw = hardware::detect(&custom);
        build_report(
            &item,
            &hw,
            env_overrides.as_ref(),
            steam.as_ref(),
            awacy.as_deref(),
            pcgw.as_ref(),
        )
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn scan_compatibility_summaries(
    state: State<'_, crate::Runtime>,
    custom: Option<String>,
    overrides_map: Option<HashMap<String, BTreeMap<String, String>>>,
) -> Result<HashMap<String, CompatibilityReport>, String> {
    let items: Vec<Value> = state.library.lock().unwrap().clone();
    let custom = custom.unwrap_or_default();
    let overrides_map = overrides_map.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let hw = hardware::detect(&custom);
        let awacy = external::cached_awacy();
        let mut out = HashMap::new();
        for item in &items {
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            let app_id = item["crossoverMeta"]["appId"]
                .as_str()
                .or_else(|| item["nativeMeta"]["steamAppId"].as_str());
            let steam = app_id.and_then(external::cached_steam_store);
            let pcgw = app_id.and_then(external::cached_pcgw);
            let report = build_report(
                item,
                &hw,
                overrides_map.get(id),
                steam.as_ref(),
                awacy.as_deref(),
                pcgw.as_ref(),
            );
            out.insert(id.to_owned(), report);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_recommended_setup(
    state: State<'_, crate::Runtime>,
    item_id: String,
    scope: String,
    custom: Option<String>,
    env_overrides: Option<BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, String> {
    let item = state.game(&item_id)?;
    let custom = custom.unwrap_or_default();
    let bottle_name = item["crossoverMeta"]["bottleName"]
        .as_str()
        .ok_or("Smart Setup is only available for CrossOver games.")?
        .to_owned();

    let patch = {
        let item_clone = item.clone();
        let custom_clone = custom.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let hw = hardware::detect(&custom_clone);
            let app_id = item_clone["crossoverMeta"]["appId"].as_str();
            let steam = app_id.and_then(external::cached_steam_store);
            let awacy = external::cached_awacy();
            let pcgw = app_id.and_then(external::cached_pcgw);
            let report = build_report(
                &item_clone,
                &hw,
                env_overrides.as_ref(),
                steam.as_ref(),
                awacy.as_deref(),
                pcgw.as_ref(),
            );
            report
                .recommended_cross_over
                .map(|r| r.env_patch)
                .ok_or_else(|| "No CrossOver recommendation available for this game.".to_owned())
        })
        .await
        .map_err(|e| e.to_string())??
    };

    if scope == "per_game" {
        return Ok(patch);
    }
    if scope != "bottle" {
        return Err("Invalid scope. Expected 'per_game' or 'bottle'.".into());
    }

    let b = locator::bottle(&bottle_name)?;
    let app = locator::locate(&custom)?;
    let pending = state.launches.clone();
    let prefix = format!("cx:{bottle_name}:");
    let patch_clone = patch.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let launches = pending.lock().unwrap();
        let busy = launches
            .iter()
            .any(|(id, t)| id.starts_with(&prefix) && *t > Instant::now());
        bottle_conf::write(&b.join("cxbottle.conf"), patch_clone, || {
            if busy {
                Ok(true)
            } else {
                launcher::running(&app, &b)
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.message)?;

    Ok(patch)
}

#[tauri::command]
pub async fn set_compat_verdict(
    item_id: String,
    rating: String,
    note: Option<String>,
    verified_setup_summary: Option<String>,
) -> Result<verdicts::UserVerdict, String> {
    tauri::async_runtime::spawn_blocking(move || {
        verdicts::set_verdict(item_id, rating, note, verified_setup_summary)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_compat_link(url: String) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|_| "Invalid link.")?;
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if parsed.scheme() != "https"
        || !(host == "www.codeweavers.com"
            || host == "codeweavers.com"
            || host == "macgamingdb.app"
            || host.ends_with(".macgamingdb.app"))
    {
        return Err("Unsupported compatibility link.".into());
    }
    if tokio::process::Command::new("/usr/bin/open")
        .arg(parsed.as_str())
        .status()
        .await
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("macOS could not open the browser.".into())
    }
}

#[tauri::command]
pub async fn check_prerequisites(
    state: State<'_, crate::Runtime>,
    item_id: String,
) -> Result<Vec<prereqs::PrereqItem>, String> {
    let item = state.game(&item_id)?;
    let bottle_path = item["crossoverMeta"]["bottleName"]
        .as_str()
        .and_then(|name| locator::bottle(name).ok());
    tauri::async_runtime::spawn_blocking(move || {
        prereqs::detect_prerequisites(&item, bottle_path.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_prerequisite(
    state: State<'_, crate::Runtime>,
    item_id: String,
    prereq_id: String,
    custom: String,
) -> Result<String, String> {
    let item = state.game(&item_id)?;
    let bottle_name = item["crossoverMeta"]["bottleName"].as_str().map(String::from);
    let bottle_path = bottle_name
        .as_deref()
        .and_then(|name| locator::bottle(name).ok());
    let install_dir = item["crossoverMeta"]["installDir"]
        .as_str()
        .map(std::path::PathBuf::from);
    let list = tauri::async_runtime::spawn_blocking({
        let item = item.clone();
        let bp = bottle_path.clone();
        move || prereqs::detect_prerequisites(&item, bp.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?;
    let target = list
        .into_iter()
        .find(|p| p.id == prereq_id)
        .ok_or("Prerequisite is no longer listed for this item.")?;

    match target.action_kind.as_str() {
        "run_bundled" => {
            let b_name = bottle_name.ok_or("Missing CrossOver bottle name.")?;
            let inst_root = install_dir
                .ok_or("Missing game install directory.")?
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let inst_path = std::path::PathBuf::from(
                target
                    .installer_path
                    .ok_or("Missing bundled installer path.")?,
            )
            .canonicalize()
            .map_err(|e| e.to_string())?;
            if !inst_path.starts_with(&inst_root) || !inst_path.is_file() {
                return Err("Refusing to run installer outside the game folder.".into());
            }
            let cx = locator::locate(&custom)?;
            let flags = prereqs::silent_flags_for_installer(&inst_path);
            let mut cmd = tokio::process::Command::new(locator::bin(&cx).join("wine"));
            cmd.args(["--bottle", &b_name])
                .arg(&inst_path)
                .args(&flags)
                .env(
                    "WINEDLLOVERRIDES",
                    launcher::merge_winemenubuilder_disable(None),
                )
                .env("CX_SKIP_MENUS", "1")
                .stdin(std::process::Stdio::null());
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                let _ = tauri::async_runtime::spawn_blocking(|| {
                    crate::system::game_space::focus_game_window(None, None, true)
                })
                .await;
                let _ = child.wait().await;
            });
            Ok(format!("Started {}.", target.name))
        }
        "open_crossover" => {
            let cx = locator::locate(&custom)?;
            crate::native::scanner::open("-a", &cx).await?;
            Ok("Opened CrossOver — install the runtime into your bottle.".into())
        }
        "install_rosetta" => {
            let status = tokio::process::Command::new("/usr/sbin/softwareupdate")
                .args(["--install-rosetta", "--agree-to-license"])
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if status.success() {
                Ok("Rosetta 2 installed.".into())
            } else {
                Err("Rosetta 2 installation was cancelled or failed.".into())
            }
        }
        "open_download" => {
            let url = target.download_url.ok_or("Missing download URL.")?;
            if !prereqs::is_allowed_download_url(&url) {
                return Err("Unsupported download host.".into());
            }
            let status = tokio::process::Command::new("/usr/bin/open")
                .arg(&url)
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if status.success() {
                Ok(format!("Opened {} download page.", target.name))
            } else {
                Err("Could not open browser.".into())
            }
        }
        _ => Err("Unsupported prerequisite action.".into()),
    }
}
