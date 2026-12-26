pub mod media;
pub mod server;
pub mod subtitles;
pub mod sync;
pub mod tunnel;

use crate::movies::{self, Catalog};
use media::StreamQuality;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use server::{ActiveMediaTarget, RoomServerState};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, LazyLock, Mutex, RwLock},
};
use sync::{IinaSyncEvent, PeerSnapshot, RoomOptions, SyncHub, SyncState};
use tauri::Emitter;
use tempfile::TempDir;
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    sync::oneshot,
    task::JoinHandle,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareCapabilities {
    pub has_ffmpeg: bool,
    pub has_ffprobe: bool,
    pub has_cloudflared: bool,
    pub has_tailscale: bool,
    pub tailscale_host: Option<String>,
    pub lan_ip: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareSubtitleDto {
    pub id: String,
    pub label: String,
    pub lang: String,
    pub source_kind: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrCodeDto {
    pub size: u32,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareStatus {
    pub active: bool,
    pub session_mode: String, // "personal" | "party"
    pub movie_id: String,
    pub title: String,
    pub episode_label: Option<String>,
    pub year: Option<String>,
    pub token: String,
    pub port: u16,
    pub lan_url: String,
    pub lan_qr: QrCodeDto,
    pub remote_url: Option<String>,
    pub remote_qr: Option<QrCodeDto>,
    pub remote_loading: bool,
    pub remote_error: Option<String>,
    pub tailscale_url: Option<String>,
    pub tailscale_qr: Option<QrCodeDto>,
    pub mode: String,
    pub quality: StreamQuality,
    pub engine_label: String,
    pub display_label: String,
    pub host_only_control: bool,
    pub wait_for_buffer: bool,
    pub pin: Option<String>,
    pub sync_with_iina: bool,
    pub iina_active: bool,
    pub subtitles: Vec<ShareSubtitleDto>,
    pub default_subtitle_id: Option<String>,
    pub skipped_bitmap_subs: usize,
    pub peers: Vec<PeerSnapshot>,
    pub sync_state: SyncState,
    pub duration_secs: f64,
}

struct ActiveRoom {
    token: String,
    port: u16,
    lan_ip: String,
    tailscale_host: Option<String>,
    has_ffmpeg: bool,
    target: Arc<RwLock<Arc<ActiveMediaTarget>>>,
    hub: Arc<SyncHub>,
    _temp_dir: TempDir,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: JoinHandle<()>,
    bridge_task: JoinHandle<()>,
    tunnel_child: Option<Child>,
    remote_url: Option<String>,
    remote_loading: bool,
    remote_error: Option<String>,
    caffeinate_child: Option<Child>,
}

impl ActiveRoom {
    fn to_status(&self) -> ShareStatus {
        let lan_url = format!("http://{}:{}/w/{}", self.lan_ip, self.port, self.token);
        let (lq_size, lq_path) = tunnel::qr_svg_path(&lan_url);
        let remote_qr = self.remote_url.as_deref().map(|u| {
            let (s, p) = tunnel::qr_svg_path(u);
            QrCodeDto { size: s, path: p }
        });
        let tailscale_url = self
            .tailscale_host
            .as_deref()
            .map(|h| format!("http://{}:{}/w/{}", h, self.port, self.token));
        let tailscale_qr = tailscale_url.as_deref().map(|u| {
            let (s, p) = tunnel::qr_svg_path(u);
            QrCodeDto { size: s, path: p }
        });
        let target = self.target.read().unwrap().clone();
        let (sync_state, opts, peers, iina_active) = self.hub.snapshot_all();
        let mode_str = match target.mode {
            media::PlaybackMode::Direct => "direct",
            media::PlaybackMode::Hls => "hls",
        };
        let default_sub = target.default_subtitle_id.clone();
        ShareStatus {
            active: true,
            session_mode: opts.session_mode,
            movie_id: target.movie_id.clone(),
            title: target.title.clone(),
            episode_label: target.episode_label.clone(),
            year: target.year.clone(),
            token: self.token.clone(),
            port: self.port,
            lan_url,
            lan_qr: QrCodeDto {
                size: lq_size,
                path: lq_path,
            },
            remote_url: self.remote_url.clone(),
            remote_qr,
            remote_loading: self.remote_loading,
            remote_error: self.remote_error.clone(),
            tailscale_url,
            tailscale_qr,
            mode: mode_str.into(),
            quality: target.quality,
            engine_label: target.engine_label.clone(),
            display_label: target.display_label.clone(),
            host_only_control: opts.host_only_control,
            wait_for_buffer: opts.wait_for_buffer,
            pin: opts.pin,
            sync_with_iina: opts.sync_with_iina,
            iina_active,
            subtitles: target
                .subtitles
                .iter()
                .map(|s| ShareSubtitleDto {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    lang: s.lang.clone(),
                    source_kind: s.source_kind.clone(),
                    is_default: default_sub.as_deref() == Some(s.id.as_str()),
                })
                .collect(),
            default_subtitle_id: default_sub,
            skipped_bitmap_subs: target.skipped_bitmap_subs,
            peers,
            sync_state,
            duration_secs: target.duration_secs,
        }
    }
}

#[derive(Default)]
pub struct ShareState(Mutex<Option<ActiveRoom>>);

// Global reference to active room hooks so movies::ipc & local_captions can notify without Tauri State plumbing.
static GLOBAL_HUB: LazyLock<Mutex<Option<Arc<SyncHub>>>> = LazyLock::new(|| Mutex::new(None));
static GLOBAL_TARGET: LazyLock<Mutex<Option<Arc<RwLock<Arc<ActiveMediaTarget>>>>>> =
    LazyLock::new(|| Mutex::new(None));
static GLOBAL_NOTIFY: LazyLock<Mutex<Option<Arc<tokio::sync::Notify>>>> =
    LazyLock::new(|| Mutex::new(None));
static GLOBAL_CAFFEINATE_PID: LazyLock<Mutex<Option<u32>>> = LazyLock::new(|| Mutex::new(None));
static GLOBAL_TUNNEL_PID: LazyLock<Mutex<Option<u32>>> = LazyLock::new(|| Mutex::new(None));

pub fn on_iina_event(movie_id: &str, event: IinaSyncEvent) {
    let hub = GLOBAL_HUB.lock().unwrap().clone();
    if let Some(h) = hub {
        h.on_iina_event(movie_id, event);
    }
}

pub fn add_subtitle_to_active_room(movie_id: &str, path: PathBuf, lang: String) {
    let target_lock = GLOBAL_TARGET.lock().unwrap().clone();
    let hub = GLOBAL_HUB.lock().unwrap().clone();
    let notify = GLOBAL_NOTIFY.lock().unwrap().clone();
    let Some(lock) = target_lock else { return };
    let cur = lock.read().unwrap().clone();
    if cur.movie_id != movie_id {
        return;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Subtitle");
    let label = if lang.is_empty() || lang == "und" {
        file_name.to_owned()
    } else {
        format!("{lang} · {file_name}")
    };
    let mut subs = cur.subtitles.clone();
    let next_idx = subs.len();
    let new_id = format!("sidecar-{next_idx}");
    let already = subs.iter().any(|s| {
        matches!(&s.source, Some(subtitles::SubtitleSource::Sidecar { path: p }) if p == &path)
    });
    if already {
        return;
    }
    subs.push(subtitles::ShareSubtitleTrack {
        id: new_id.clone(),
        label,
        lang,
        source: Some(subtitles::SubtitleSource::Sidecar { path }),
        source_kind: "sidecar".into(),
        is_default: cur.default_subtitle_id.is_none(),
    });
    let default_sub = cur.default_subtitle_id.clone().or(Some(new_id));
    let next = Arc::new(ActiveMediaTarget {
        movie_id: cur.movie_id.clone(),
        title: cur.title.clone(),
        episode_label: cur.episode_label.clone(),
        year: cur.year.clone(),
        movie_path: cur.movie_path.clone(),
        poster_path: cur.poster_path.clone(),
        duration_secs: cur.duration_secs,
        probe: cur.probe.clone(),
        quality: cur.quality,
        generation: cur.generation,
        mode: cur.mode.clone(),
        engine_label: cur.engine_label.clone(),
        display_label: cur.display_label.clone(),
        subtitles: subs,
        default_subtitle_id: default_sub,
        skipped_bitmap_subs: cur.skipped_bitmap_subs,
        hls: cur.hls.clone(),
    });
    *lock.write().unwrap() = next;
    if let Some(h) = hub {
        h.reset_for_new_media(cur.movie_id.clone(), cur.duration_secs, h.state_snapshot().playing);
    }
    if let Some(n) = notify {
        n.notify_one();
    }
}

pub fn shutdown_all() {
    *GLOBAL_HUB.lock().unwrap() = None;
    *GLOBAL_TARGET.lock().unwrap() = None;
    *GLOBAL_NOTIFY.lock().unwrap() = None;
    if let Some(pid) = GLOBAL_CAFFEINATE_PID.lock().unwrap().take() {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
    if let Some(pid) = GLOBAL_TUNNEL_PID.lock().unwrap().take() {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
}

fn emit_status(app: &tauri::AppHandle, status: Option<ShareStatus>) {
    let _ = app.emit("share-status-changed", status);
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn spawn_caffeinate() -> Option<Child> {
    let child = Command::new("/usr/bin/caffeinate")
        .args(["-i", "-d"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    *GLOBAL_CAFFEINATE_PID.lock().unwrap() = child.id();
    Some(child)
}

async fn tear_down_room(room: Option<ActiveRoom>) {
    *GLOBAL_HUB.lock().unwrap() = None;
    *GLOBAL_TARGET.lock().unwrap() = None;
    *GLOBAL_NOTIFY.lock().unwrap() = None;
    let Some(mut r) = room else { return };
    if let Some(tx) = r.shutdown_tx.take() {
        let _ = tx.send(());
    }
    r.bridge_task.abort();
    let hls = r.target.read().unwrap().hls.clone();
    if let Some(h) = hls {
        h.stop_all().await;
    }
    if let Some(mut tc) = r.tunnel_child.take() {
        let _ = tc.kill().await;
        let _ = tc.wait().await;
    }
    *GLOBAL_TUNNEL_PID.lock().unwrap() = None;
    if let Some(mut cc) = r.caffeinate_child.take() {
        let _ = cc.kill().await;
        let _ = cc.wait().await;
    }
    *GLOBAL_CAFFEINATE_PID.lock().unwrap() = None;
    r.server_task.abort();
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartShareArgs {
    pub movie_id: String,
    pub session_mode: Option<String>,
    pub quality: Option<StreamQuality>,
    pub host_only_control: Option<bool>,
    pub wait_for_buffer: Option<bool>,
    pub pin: Option<String>,
    pub sync_with_iina: Option<bool>,
    pub preferred_subtitle: Option<String>,
    pub preferred_sid: Option<u32>,
    pub poster_path: Option<String>,
}

fn normalize_mode(raw: Option<String>) -> String {
    match raw.as_deref() {
        Some("party") => "party".into(),
        _ => "personal".into(),
    }
}

#[tauri::command]
pub async fn share_capabilities() -> ShareCapabilities {
    tauri::async_runtime::spawn_blocking(|| {
        let ts = tunnel::detect_tailscale_host();
        ShareCapabilities {
            has_ffmpeg: media::find_binary("ffmpeg").is_some(),
            has_ffprobe: media::find_binary("ffprobe").is_some(),
            has_cloudflared: tunnel::find_cloudflared().is_some(),
            has_tailscale: ts.is_some(),
            tailscale_host: ts,
            lan_ip: tunnel::detect_lan_ip(),
        }
    })
    .await
    .unwrap_or(ShareCapabilities {
        has_ffmpeg: false,
        has_ffprobe: false,
        has_cloudflared: false,
        has_tailscale: false,
        tailscale_host: None,
        lan_ip: None,
    })
}

#[tauri::command]
pub async fn share_status(state: tauri::State<'_, ShareState>) -> Result<Option<ShareStatus>, String> {
    Ok(state.0.lock().unwrap().as_ref().map(ActiveRoom::to_status))
}

#[tauri::command]
pub async fn share_start(
    app: tauri::AppHandle,
    share_state: tauri::State<'_, ShareState>,
    catalog: tauri::State<'_, Catalog>,
    args: StartShareArgs,
) -> Result<ShareStatus, String> {
    // Reuse existing room if already sharing the same movie
    if let Some(existing) = share_state.0.lock().unwrap().as_ref() {
        let cur_id = existing.target.read().unwrap().movie_id.clone();
        if cur_id == args.movie_id {
            return Ok(existing.to_status());
        }
    }

    let entry = catalog.get(&args.movie_id)?;
    let catalog_entries = Arc::new(catalog.list());
    let ffmpeg_bin = media::find_binary("ffmpeg");
    let has_ffmpeg = ffmpeg_bin.is_some();
    let quality = args.quality.unwrap_or(StreamQuality::Original);
    let temp_dir = TempDir::new().map_err(|e| format!("Could not create temp dir: {e}"))?;
    let preferred_sidecar = args
        .preferred_subtitle
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let explicit_poster = args.poster_path.map(PathBuf::from);

    let initial_target = server::build_media_target(
        &entry,
        quality,
        1,
        ffmpeg_bin.as_ref(),
        temp_dir.path(),
        preferred_sidecar.as_deref(),
        args.preferred_sid,
        explicit_poster,
    )
    .await?;

    let old_room = share_state.0.lock().unwrap().take();
    tear_down_room(old_room).await;

    let initial_pos = crate::movies::ipc::active_playback_snapshot()
        .filter(|(id, _, _)| id == &args.movie_id)
        .map(|(_, pos, _)| pos)
        .unwrap_or(0.0);

    let clean_pin = args
        .pin
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let opts = RoomOptions {
        session_mode: normalize_mode(args.session_mode),
        host_only_control: args.host_only_control.unwrap_or(false),
        wait_for_buffer: args.wait_for_buffer.unwrap_or(true),
        pin: clean_pin,
        sync_with_iina: args.sync_with_iina.unwrap_or(true),
    };

    let notify_tx = Arc::new(tokio::sync::Notify::new());
    let notify_cb = notify_tx.clone();
    let on_change: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        notify_cb.notify_one();
    });

    let hub = SyncHub::new(
        entry.id.clone(),
        initial_target.duration_secs,
        opts,
        initial_pos,
        on_change.clone(),
    );

    *GLOBAL_HUB.lock().unwrap() = Some(hub.clone());

    let target_lock = Arc::new(RwLock::new(initial_target));
    *GLOBAL_TARGET.lock().unwrap() = Some(target_lock.clone());
    *GLOBAL_NOTIFY.lock().unwrap() = Some(notify_tx.clone());
    let token = random_token();
    let listener = TcpListener::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("Could not bind local server port: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let lan_ip = tunnel::detect_lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    let tailscale_host = tunnel::detect_tailscale_host();

    let router_state = RoomServerState {
        token: token.clone(),
        ffmpeg_bin,
        temp_root: temp_dir.path().to_owned(),
        target: target_lock.clone(),
        catalog_entries,
        hub: hub.clone(),
        on_media_switched: on_change,
    };

    let router = server::build_router(router_state);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    let bridge_task = sync::spawn_iina_bridge(hub.clone());
    let caffeinate_child = spawn_caffeinate();

    // Forward hub updates cleanly to the Atrium desktop UI (debounced).
    let app_for_change = app.clone();
    let hub_weak = Arc::downgrade(&hub);
    tokio::spawn(async move {
        use tauri::Manager;
        loop {
            notify_tx.notified().await;
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            if hub_weak.upgrade().is_none() {
                break;
            }
            let st = app_for_change
                .state::<ShareState>()
                .0
                .lock()
                .unwrap()
                .as_ref()
                .map(ActiveRoom::to_status);
            emit_status(&app_for_change, st);
        }
    });

    let room = ActiveRoom {
        token,
        port,
        lan_ip,
        tailscale_host,
        has_ffmpeg,
        target: target_lock,
        hub,
        _temp_dir: temp_dir,
        shutdown_tx: Some(shutdown_tx),
        server_task,
        bridge_task,
        tunnel_child: None,
        remote_url: None,
        remote_loading: false,
        remote_error: None,
        caffeinate_child,
    };

    let status = room.to_status();
    *share_state.0.lock().unwrap() = Some(room);
    emit_status(&app, Some(status.clone()));
    Ok(status)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateShareOptionsArgs {
    pub session_mode: Option<String>,
    pub quality: Option<StreamQuality>,
    pub host_only_control: Option<bool>,
    pub wait_for_buffer: Option<bool>,
    pub pin: Option<String>,
    pub clear_pin: Option<bool>,
    pub sync_with_iina: Option<bool>,
    pub default_subtitle_id: Option<String>,
}

pub(crate) fn replace_target_quality(
    target_lock: &Arc<RwLock<Arc<ActiveMediaTarget>>>,
    has_ffmpeg: bool,
    new_q: StreamQuality,
) -> Option<(Option<Arc<media::HlsManager>>, String, u64)> {
    let cur = target_lock.read().unwrap().clone();
    if cur.quality == new_q {
        return None;
    }
    let (new_mode, new_engine) =
        media::select_playback_mode(&cur.movie_path, &cur.probe, new_q, has_ffmpeg);
    let new_display = media::display_label_for(&new_mode, new_q);
    let next_gen = cur.generation + 1;
    let mode_str = match new_mode {
        media::PlaybackMode::Direct => "direct",
        media::PlaybackMode::Hls => "hls",
    };
    let next = Arc::new(ActiveMediaTarget {
        movie_id: cur.movie_id.clone(),
        title: cur.title.clone(),
        episode_label: cur.episode_label.clone(),
        year: cur.year.clone(),
        movie_path: cur.movie_path.clone(),
        poster_path: cur.poster_path.clone(),
        duration_secs: cur.duration_secs,
        probe: cur.probe.clone(),
        quality: new_q,
        generation: next_gen,
        mode: new_mode,
        engine_label: new_engine,
        display_label: new_display,
        subtitles: cur.subtitles.clone(),
        default_subtitle_id: cur.default_subtitle_id.clone(),
        skipped_bitmap_subs: cur.skipped_bitmap_subs,
        hls: cur.hls.clone(),
    });
    *target_lock.write().unwrap() = next;
    Some((cur.hls.clone(), mode_str.into(), next_gen))
}

#[tauri::command]
pub async fn share_update_options(
    app: tauri::AppHandle,
    share_state: tauri::State<'_, ShareState>,
    args: UpdateShareOptionsArgs,
) -> Result<ShareStatus, String> {
    let quality_change = {
        let guard = share_state.0.lock().unwrap();
        let room = guard.as_ref().ok_or("No active watch room.")?;

        if let Some(sub_id) = args.default_subtitle_id {
            let cur = room.target.read().unwrap().clone();
            let next_sub = if sub_id.is_empty() { None } else { Some(sub_id) };
            let next = Arc::new(ActiveMediaTarget {
                movie_id: cur.movie_id.clone(),
                title: cur.title.clone(),
                episode_label: cur.episode_label.clone(),
                year: cur.year.clone(),
                movie_path: cur.movie_path.clone(),
                poster_path: cur.poster_path.clone(),
                duration_secs: cur.duration_secs,
                probe: cur.probe.clone(),
                quality: cur.quality,
                generation: cur.generation,
                mode: cur.mode.clone(),
                engine_label: cur.engine_label.clone(),
                display_label: cur.display_label.clone(),
                subtitles: cur.subtitles.clone(),
                default_subtitle_id: next_sub,
                skipped_bitmap_subs: cur.skipped_bitmap_subs,
                hls: cur.hls.clone(),
            });
            *room.target.write().unwrap() = next;
        }

        let mut opts = room.hub.options_snapshot();
        if let Some(m) = args.session_mode {
            opts.session_mode = normalize_mode(Some(m));
        }
        if let Some(v) = args.host_only_control {
            opts.host_only_control = v;
        }
        if let Some(v) = args.wait_for_buffer {
            opts.wait_for_buffer = v;
        }
        if let Some(v) = args.sync_with_iina {
            opts.sync_with_iina = v;
        }
        if args.clear_pin == Some(true) {
            opts.pin = None;
        } else if let Some(p) = args.pin {
            let trimmed = p.trim();
            opts.pin = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        room.hub.update_options(opts);

        args.quality.and_then(|new_q| {
            replace_target_quality(&room.target, room.has_ffmpeg, new_q)
                .map(|(hls, mode_str, gen)| (hls, room.hub.clone(), mode_str, new_q, gen))
        })
    };

    if let Some((hls, hub, mode_str, q, gen)) = quality_change {
        if let Some(h) = hls {
            h.stop_all().await;
        }
        hub.broadcast_quality_changed(&mode_str, q.as_str(), gen);
    }

    let status = share_state
        .0
        .lock()
        .unwrap()
        .as_ref()
        .map(ActiveRoom::to_status)
        .ok_or("No active watch room.")?;
    emit_status(&app, Some(status.clone()));
    Ok(status)
}

#[tauri::command]
pub async fn share_toggle_tunnel(
    app: tauri::AppHandle,
    share_state: tauri::State<'_, ShareState>,
    enable: bool,
) -> Result<ShareStatus, String> {
    if !enable {
        let child = {
            let mut guard = share_state.0.lock().unwrap();
            let room = guard.as_mut().ok_or("No active watch room.")?;
            room.remote_url = None;
            room.remote_loading = false;
            room.remote_error = None;
            room.tunnel_child.take()
        };
        if let Some(mut c) = child {
            let _ = c.kill().await;
            let _ = c.wait().await;
        }
        *GLOBAL_TUNNEL_PID.lock().unwrap() = None;
        let st = share_state
            .0
            .lock()
            .unwrap()
            .as_ref()
            .map(ActiveRoom::to_status)
            .ok_or("No active watch room.")?;
        emit_status(&app, Some(st.clone()));
        return Ok(st);
    }

    let (port, token, auto_quality_change) = {
        let mut guard = share_state.0.lock().unwrap();
        let room = guard.as_mut().ok_or("No active watch room.")?;
        if room.remote_url.is_some() {
            return Ok(room.to_status());
        }
        room.remote_loading = true;
        room.remote_error = None;
        // Atomically drop Original -> 720p Smooth (2.2 Mbps) for remote cellular/tunnel stability.
        let qc = if room.has_ffmpeg && room.target.read().unwrap().quality == StreamQuality::Original {
            replace_target_quality(&room.target, room.has_ffmpeg, StreamQuality::P720)
                .map(|(hls, mode_str, gen)| (hls, room.hub.clone(), mode_str, gen))
        } else {
            None
        };
        (room.port, room.token.clone(), qc)
    };
    if let Some((hls, hub, mode_str, gen)) = auto_quality_change {
        if let Some(h) = hls {
            h.stop_all().await;
        }
        hub.broadcast_quality_changed(&mode_str, StreamQuality::P720.as_str(), gen);
    }

    let loading_st = share_state.0.lock().unwrap().as_ref().map(ActiveRoom::to_status);
    emit_status(&app, loading_st);

    match tunnel::start_quick_tunnel(port).await {
        Ok((child, base_url)) => {
            *GLOBAL_TUNNEL_PID.lock().unwrap() = child.id();
            let full_url = format!("{base_url}/w/{token}");
            let mut leftover = None;
            let st = {
                let mut guard = share_state.0.lock().unwrap();
                if let Some(room) = guard.as_mut() {
                    if room.token == token {
                        room.tunnel_child = Some(child);
                        room.remote_url = Some(full_url);
                        room.remote_loading = false;
                        room.remote_error = None;
                        Some(room.to_status())
                    } else {
                        leftover = Some(child);
                        None
                    }
                } else {
                    leftover = Some(child);
                    None
                }
            };
            if let Some(mut c) = leftover {
                let _ = c.kill().await;
            }
            emit_status(&app, st.clone());
            st.ok_or_else(|| "Watch room closed while starting tunnel.".into())
        }
        Err(err) => {
            let st = {
                let mut guard = share_state.0.lock().unwrap();
                guard.as_mut().map(|room| {
                    room.remote_loading = false;
                    room.remote_error = Some(err.clone());
                    room.to_status()
                })
            };
            emit_status(&app, st);
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn share_install_cloudflared() -> Result<String, String> {
    let path = tunnel::install_cloudflared().await?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn share_kick_peer(
    share_state: tauri::State<'_, ShareState>,
    peer_id: String,
) -> Result<bool, String> {
    let hub = share_state
        .0
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| r.hub.clone())
        .ok_or("No active watch room.")?;
    Ok(hub.kick_peer(&peer_id))
}

#[tauri::command]
pub async fn share_launch_host_iina(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    share_state: tauri::State<'_, ShareState>,
    catalog: tauri::State<'_, Catalog>,
    custom_iina: String,
    config: Option<String>,
    subtitle: Option<PathBuf>,
    embedded_sid: Option<u32>,
) -> Result<(), String> {
    let (movie_id, hub) = {
        let guard = share_state.0.lock().unwrap();
        let room = guard.as_ref().ok_or("No active watch room.")?;
        let mid = room.target.read().unwrap().movie_id.clone();
        (mid, room.hub.clone())
    };
    let mut opts = hub.options_snapshot();
    opts.sync_with_iina = true;
    hub.update_options(opts);

    movies::play_movie(
        app,
        window,
        catalog,
        movie_id,
        custom_iina,
        subtitle,
        embedded_sid,
        config,
    )
    .await
}

#[tauri::command]
pub async fn share_open_in_browser(share_state: tauri::State<'_, ShareState>) -> Result<(), String> {
    let url = {
        let guard = share_state.0.lock().unwrap();
        let room = guard.as_ref().ok_or("No active watch room.")?;
        format!("http://127.0.0.1:{}/w/{}?host=1", room.port, room.token)
    };
    let status = Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Could not open browser.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn share_stop(
    app: tauri::AppHandle,
    share_state: tauri::State<'_, ShareState>,
) -> Result<(), String> {
    let room = share_state.0.lock().unwrap().take();
    tear_down_room(room).await;
    emit_status(&app, None);
    Ok(())
}
