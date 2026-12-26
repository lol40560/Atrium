mod compat;
mod control;
mod credentials;
mod crossover;
mod emulators;
mod media;
mod movies;
mod native;
mod share;
mod steam;
mod storage;
mod streaming;
mod system;
use crossover::{
    bottle_conf::{self, Error, Settings},
    launcher,
    locator::*,
};
use native::scanner;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::State;
#[derive(Default)]
struct Runtime {
    library: Mutex<Vec<Value>>,
    scan: tokio::sync::Mutex<()>,
    launches: Arc<Mutex<HashMap<String, Instant>>>,
    steam_poller: OnceLock<Arc<tokio::sync::Notify>>,
}
impl Runtime {
    fn game(&self, id: &str) -> Result<Value, String> {
        self.library
            .lock()
            .unwrap()
            .iter()
            .find(|v| v["id"] == id)
            .cloned()
            .ok_or("Rescan library".into())
    }
    fn wake_steam_poller(&self) {
        if let Some(n) = self.steam_poller.get() {
            n.notify_one();
        }
    }
}
#[tauri::command]
async fn scan(
    state: State<'_, Runtime>,
    paths: Vec<PathBuf>,
    custom: String,
    rom_folders: Option<Vec<emulators::scanner::RomFolderConfig>>,
    custom_emulators: Option<Vec<emulators::presets::CustomEmulatorPreset>>,
) -> Result<Value, String> {
    let _guard = state.scan.lock().await;
    let rom_folders = rom_folders.unwrap_or_default();
    let custom_emulators = custom_emulators.unwrap_or_default();
    let items = tauri::async_runtime::spawn_blocking(move || {
        let mounted = storage::volumes::mounted_volumes();
        let mut items = scanner::scan(paths);
        items.extend(steam::library::native(
            home().join("Library/Application Support/Steam"),
        ));
        for entry in std::fs::read_dir(root()).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Ok(b) = bottle(&name) {
                let conf = bottle_conf::read(&b.join("cxbottle.conf")).unwrap_or_default();
                for mut game in steam::library::scan(&b, &name) {
                    game["settings"] = json!(conf);
                    items.push(game)
                }
            }
        }
        storage::volumes::restore(
            &mut items,
            &storage::root().join("external-games.json"),
            None,
            &mounted,
        );
        let rom_roots: Vec<PathBuf> = rom_folders.iter().map(|f| f.path.clone()).collect();
        let mut rom_items = emulators::scanner::scan(&rom_folders, &custom_emulators);
        storage::volumes::restore(
            &mut rom_items,
            &storage::root().join("external-roms.json"),
            Some(&rom_roots),
            &mounted,
        );
        items.extend(rom_items);
        steam::library::remove_shortcuts(&mut items);
        let _ = steam::playtime_sync::sync_all_steam_playtime();
        items
    })
    .await
    .map_err(|e| e.to_string())?;
    *state.library.lock().unwrap() = items
        .iter()
        .filter(|g| g["offlineDrive"].is_null())
        .cloned()
        .collect();
    state.wake_steam_poller();
    Ok(json!({"items":items,"app":locate(&custom).ok()}))
}
#[tauri::command]
async fn pick_app() -> Result<Option<PathBuf>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_directory("/Applications")
        .add_filter("macOS Application", &["app"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    scanner::item(file.path(), true).ok_or("Select a valid macOS app bundle")?;
    Ok(Some(file.path().into()))
}
#[tauri::command]
async fn launch(
    window: tauri::WebviewWindow,
    app_handle: tauri::AppHandle,
    state: State<'_, Runtime>,
    id: String,
    custom: String,
    env: Settings,
    resolution: Option<crossover::resolution::ResolutionConfig>,
    dedicated_space: Option<bool>,
    rom_override: Option<emulators::RomLaunchOverride>,
    emulator_overrides: Option<HashMap<String, emulators::presets::EmulatorOverride>>,
    custom_emulators: Option<Vec<emulators::presets::CustomEmulatorPreset>>,
) -> Result<(), String> {
    let use_dedicated_space = dedicated_space.unwrap_or(true);
    let was_fullscreen = window.is_fullscreen().unwrap_or(false);
    let item = state.game(&id)?;
    if item["appMissing"].as_bool() == Some(true) {
        return Err("App not found on disk. Relocate or remove it from Details.".into());
    }
    if storage::volumes::location(&item)
        .is_some_and(|p| storage::volumes::drive(p).is_some() && !p.exists())
    {
        return Err("Reconnect the game drive before launching.".into());
    }
    let is_rom = item["kind"] == "emulator_rom";
    let cx = &item["crossoverMeta"];
    let args = if let Some(name) = cx["bottleName"].as_str() {
        Some((locate(&custom)?, name.to_owned(), cx["appId"].as_str().unwrap().to_owned()))
    } else {
        None
    };
    {
        let mut active = state.launches.lock().unwrap();
        active.retain(|_, t| *t > Instant::now());
        if active.contains_key(&id) {
            return Err("Launch already requested".into());
        }
        active.insert(
            id.clone(),
            Instant::now()
                + Duration::from_secs(if args.is_some() {
                    20
                } else if is_rom {
                    4
                } else {
                    3
                }),
        );
    }
    if is_rom {
        let result = emulators::launch_rom(
            &item,
            rom_override.as_ref(),
            &emulator_overrides.unwrap_or_default(),
            &custom_emulators.unwrap_or_default(),
        );
        return match result {
            Ok(launched) => {
                let title = item["title"].as_str().unwrap_or("ROM").to_owned();
                storage::playtime::track_child(
                    id,
                    title,
                    launched.emulator_id,
                    launched.emulator_name,
                    launched.child,
                    use_dedicated_space,
                    was_fullscreen,
                );
                Ok(())
            }
            Err(e) => {
                state.launches.lock().unwrap().remove(&id);
                Err(e)
            }
        };
    }
    let is_crossover = args.is_some();
    let result = if let Some((ref app, ref name, ref app_id)) = args {
        let extra_args = if let Some(ref res_cfg) = resolution {
            let install_dir = PathBuf::from(cx["installDir"].as_str().unwrap_or(""));
            let title = item["title"].as_str().unwrap_or("").to_owned();
            let b_path = bottle(name)?;
            let cfg_clone = res_cfg.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let engine = crossover::resolution::detect_game_engine(&install_dir);
                let built = crossover::resolution::resolution_launch_args(engine, &cfg_clone)?;
                if engine == crossover::resolution::GameEngine::Unreal {
                    let _ = crossover::resolution::apply_unreal_ini_override(
                        &b_path,
                        &title,
                        &install_dir,
                        &cfg_clone,
                    );
                }
                Ok::<Vec<String>, String>(built)
            })
            .await
            .map_err(|e| e.to_string())??
        } else {
            vec![]
        };
        launcher::launch(app, name, app_id, env, &extra_args).await
    } else if let Some(steam_id) = item["nativeMeta"]["steamAppId"].as_str() {
        steam::library::launch_native(steam_id).await
    } else {
        let app_path = item["nativeMeta"]["appPath"].as_str().unwrap();
        if !std::path::Path::new(app_path).exists() {
            state.launches.lock().unwrap().remove(&id);
            return Err("App not found on disk. Relocate or remove it from Details.".into());
        }
        scanner::open("-a", app_path.as_ref()).await
    };
    if result.is_err() {
        state.launches.lock().unwrap().remove(&id);
    } else {
        storage::playtime::track(&item, use_dedicated_space, was_fullscreen);
        if is_crossover {
            state.wake_steam_poller();
            if let Some((_, bottle_name, app_id)) = args {
                let title = item["title"].as_str().unwrap_or("Game").to_owned();
                let install_dir = cx["installDir"].as_str().unwrap_or("").to_owned();
                steam::guard::spawn_launch_guard(
                    app_handle,
                    state.launches.clone(),
                    id,
                    title,
                    bottle_name,
                    app_id,
                    custom,
                    install_dir,
                );
            }
        } else if item["nativeMeta"]["steamAppId"].is_string() {
            state.wake_steam_poller();
        }
    }
    result
}
#[tauri::command]
async fn open_steam_client(
    state: State<'_, Runtime>,
    bottle_name: Option<String>,
    custom: String,
) -> Result<(), String> {
    if let Some(name) = bottle_name {
        launcher::open_steam(&locate(&custom)?, &name).await?;
    } else if !tokio::process::Command::new("/usr/bin/open")
        .args(["-b", "com.valvesoftware.steam"])
        .status()
        .await
        .map_err(|e| e.to_string())?
        .success()
    {
        return Err("Could not open Steam for macOS.".into());
    }
    state.wake_steam_poller();
    Ok(())
}
#[tauri::command]
async fn reveal(state: State<'_, Runtime>, id: String) -> Result<(), String> {
    let v = state.game(&id)?;
    let p = v["emulatorMeta"]["romPath"]
        .as_str()
        .or(v["nativeMeta"]["appPath"].as_str())
        .or(v["nativeMeta"]["installDir"].as_str())
        .or(v["crossoverMeta"]["installDir"].as_str())
        .ok_or("Missing path")?;
    scanner::open("-R", p.as_ref()).await
}
#[tauri::command]
async fn open_crossover(custom: String) -> Result<(), String> {
    scanner::open("-a", &locate(&custom)?).await
}
#[tauri::command]
async fn kill_bottle(name: String, custom: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || launcher::stop(&locate(&custom)?, &bottle(&name)?))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn get_retina_mode(name: String) -> Result<bool, String> {
    let b = bottle(&name)?;
    tauri::async_runtime::spawn_blocking(move || crossover::resolution::read_retina_mode(&b))
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn set_retina_mode(
    state: State<'_, Runtime>,
    name: String,
    custom: String,
    enabled: bool,
) -> Result<(), String> {
    let b = bottle(&name)?;
    let app = locate(&custom)?;
    let pending = state.launches.clone();
    let prefix = format!("cx:{name}:");
    tauri::async_runtime::spawn_blocking(move || {
        let launches = pending.lock().unwrap();
        let busy = launches
            .iter()
            .any(|(id, t)| id.starts_with(&prefix) && *t > Instant::now());
        if busy || launcher::running(&app, &b).unwrap_or(false) {
            return Err("Stop the bottle before changing High Resolution (Retina) mode.".into());
        }
        crossover::resolution::set_retina_mode(&app, &name, enabled)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn bottle_status(name: String, custom: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        launcher::running(&locate(&custom)?, &bottle(&name)?).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_settings(
    state: State<'_, Runtime>,
    name: String,
    custom: String,
    patch: Settings,
) -> Result<(), Error> {
    let invalid = |message: String| Error {
        code: "UNAVAILABLE",
        message,
    };
    let b = bottle(&name).map_err(invalid)?;
    let app = locate(&custom).map_err(invalid)?;
    let pending = state.launches.clone();
    let prefix = format!("cx:{name}:");
    tauri::async_runtime::spawn_blocking(move || {
        // Serialize configuration changes with launch reservations, including the cold-start window.
        let launches = pending.lock().unwrap();
        let busy = launches
            .iter()
            .any(|(id, t)| id.starts_with(&prefix) && *t > Instant::now());
        bottle_conf::write(&b.join("cxbottle.conf"), patch, || {
            if busy {
                Ok(true)
            } else {
                launcher::running(&app, &b)
            }
        })
    })
    .await
    .map_err(|e| invalid(e.to_string()))?
}
fn main() {
    tauri::Builder::default()
        .manage(Runtime::default())
        .manage(movies::Catalog::default())
        .manage(share::ShareState::default())
        .setup(|app| {
            use tauri::Manager;
            storage::playtime::init(app.handle().clone());
            system::overlay::init(app.handle().clone());
            let notify = steam::state::start_poller(app.handle().clone());
            let _ = app.state::<Runtime>().steam_poller.set(notify);
            tauri::async_runtime::spawn_blocking(|| {
                let _ = compat::hardware::detect("");
                let _ = steam::playtime_sync::sync_all_steam_playtime();
            });
            Ok(())
        })
        .menu(streaming::menu)
        .on_menu_event(streaming::handle_menu)
        .invoke_handler({
            let local: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                control::audio_outputs,
                control::controllers,
                control::ambient_allowed,
                control::console_mode,
                control::high_pressure,
                compat::get_hardware_profile,
                compat::get_compatibility_report,
                compat::scan_compatibility_summaries,
                compat::apply_recommended_setup,
                compat::set_compat_verdict,
                compat::open_compat_link,
                compat::check_prerequisites,
                compat::run_prerequisite,
                storage::volumes::mounted_volumes,
                storage::playtime::playtime,
                storage::playtime::active_game,
                storage::playtime::active_sessions,
                storage::playtime::focus_active_game,
                storage::playtime::stop_active_game,
                media::spotify::get_spotify_state,
                media::spotify::request_spotify_access,
                media::spotify::spotify_control,
                native::artwork::grid_key,
                native::artwork::album_cover,
                native::artwork::native_artwork,
                native::artwork::rom_artwork,
                native::artwork::pick_artwork,
                native::artwork::search_steamgriddb_candidates,
                native::artwork::apply_steamgriddb_artwork,
                native::artwork::clear_artwork_cache,
                emulators::emulator_presets,
                emulators::pick_rom_folder,
                emulators::pick_emulator_binary,
                emulators::open_emulator_app,
                system::workspace::list_running_user_apps,
                system::workspace::restore_work_apps,
                system::network::network_online,
                system::optimize::low_power_mode,
                system::optimize::display_info,
                system::optimize::storage_summary,
                system::optimize::clear_caches,
                system::overlay::set_overlay_hotkey,
                system::overlay::get_overlay_state,
                system::overlay::toggle_game_overlay,
                system::overlay::hide_overlay,
                system::overlay::overlay_return_to_atrium,
                system::overlay::get_system_volume,
                system::overlay::set_system_volume,
                system::overlay::take_game_screenshot,
                system::uninstall::uninstall_game,
                system::updater::check_for_updates,
                system::updater::open_release_url,
                system::diagnostics::environment_check,
                system::diagnostics::diagnostic_report,
                streaming::open_youtube_tv,
                streaming::youtube_tv_open,
                movies::online::preview_art,
                movies::pick_movie_folders,
                movies::movie_settings,
                movies::scan_movies,
                movies::movie_metadata,
                movies::probe_movie,
                movies::play_movie,
                movies::ipc::media_overlay_resume,
                movies::ipc::media_overlay_set_subtitle,
                movies::ipc::media_overlay_quit_to_atrium,
                movies::find_subtitles,
                movies::import_subtitle,
                movies::local_captions::local_caption_status,
                movies::local_captions::generate_local_captions,
                movies::local_captions::cancel_local_captions,
                share::share_capabilities,
                share::share_start,
                share::share_status,
                share::share_update_options,
                share::share_toggle_tunnel,
                share::share_install_cloudflared,
                share::share_kick_peer,
                share::share_launch_host_iina,
                share::share_open_in_browser,
                share::share_stop,
                streaming::safari_apps,
                streaming::launch_stream,
                scan,
                pick_app,
                launch,
                open_steam_client,
                reveal,
                open_crossover,
                bottle_status,
                kill_bottle,
                save_settings,
                get_retina_mode,
                set_retina_mode,
                steam::artwork::cached_scenes,
                steam::artwork::artwork
            ];
            // Never route app commands from the remote TV window.
            move |request| {
                matches!(request.message.webview().label(), "main" | "overlay") && local(request)
            }
        })
        .build(tauri::generate_context!())
        .expect("Atrium failed to start")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                share::shutdown_all();
                system::overlay::shutdown();
                control::exit();
                storage::playtime::flush()
            }
        })
}
