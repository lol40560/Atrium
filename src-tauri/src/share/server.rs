use super::{
    media::{self, HlsManager, PlaybackMode, StreamQuality, SEG_SECS},
    subtitles::{self, ShareSubtitleTrack},
    sync::{self, SyncHub},
};
use crate::movies::{self, scanner::Entry};
use axum::{
    extract::{Path as AxumPath, Query, State, WebSocketUpgrade},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

const PLAYER_HTML: &str = include_str!("web/player.html");
const PLAYER_CSS: &str = include_str!("web/player.css");
const PLAYER_JS: &str = include_str!("web/player.js");
const HLS_JS: &[u8] = include_bytes!("web/hls.light.min.js");

pub fn format_episode_label(
    season: Option<u32>,
    episode: Option<u32>,
    episode_title: Option<&str>,
) -> Option<String> {
    let (s, e) = (season?, episode?);
    let code = format!("S{s:02}E{e:02}");
    match episode_title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(format!("{code} · {t}")),
        None => Some(code),
    }
}

pub struct ActiveMediaTarget {
    pub movie_id: String,
    pub title: String,
    pub episode_label: Option<String>,
    pub year: Option<String>,
    pub movie_path: PathBuf,
    pub poster_path: Option<PathBuf>,
    pub duration_secs: f64,
    pub probe: media::MediaProbe,
    pub quality: StreamQuality,
    pub generation: u64,
    pub mode: PlaybackMode,
    pub engine_label: String,
    pub display_label: String,
    pub subtitles: Vec<ShareSubtitleTrack>,
    pub default_subtitle_id: Option<String>,
    pub skipped_bitmap_subs: usize,
    pub hls: Option<Arc<HlsManager>>,
}

#[derive(Clone)]
pub struct RoomServerState {
    pub token: String,
    pub ffmpeg_bin: Option<PathBuf>,
    pub temp_root: PathBuf,
    pub target: Arc<RwLock<Arc<ActiveMediaTarget>>>,
    pub catalog_entries: Arc<Vec<Entry>>,
    pub hub: Arc<SyncHub>,
    pub on_media_switched: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Deserialize, Default)]
struct PinQuery {
    pin: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectBody {
    movie_id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PrewarmBody {
    start_secs: Option<f64>,
    segments: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QualityBody {
    quality: StreamQuality,
}

fn check_token(state: &RoomServerState, token: &str) -> bool {
    token == state.token
}

fn check_pin(state: &RoomServerState, headers: &HeaderMap, query: &PinQuery) -> bool {
    let header_pin = headers.get("x-room-pin").and_then(|v| v.to_str().ok());
    let candidate = header_pin.or(query.pin.as_deref());
    state.hub.pin_matches(candidate)
}

fn build_info_json(state: &RoomServerState, target: &ActiveMediaTarget) -> Value {
    let (sync_state, opts, peers, _) = state.hub.snapshot_all();
    let default_sub = target.default_subtitle_id.as_deref();
    let subs: Vec<_> = target
        .subtitles
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "label": s.label,
                "lang": s.lang,
                "sourceKind": s.source_kind,
                "isDefault": default_sub == Some(s.id.as_str()),
            })
        })
        .collect();
    json!({
        "sessionMode": opts.session_mode,
        "movieId": target.movie_id,
        "title": target.title,
        "episodeLabel": target.episode_label,
        "year": target.year,
        "durationSecs": target.duration_secs,
        "mode": target.mode,
        "quality": target.quality,
        "generation": target.generation,
        "engineLabel": target.engine_label,
        "displayLabel": target.display_label,
        "requiresPin": opts.pin.as_ref().is_some_and(|p| !p.is_empty()),
        "hostOnlyControl": opts.session_mode != "personal" && opts.host_only_control,
        "waitForBuffer": opts.session_mode != "personal" && opts.wait_for_buffer,
        "peersCount": peers.len(),
        "state": sync_state,
        "subtitles": subs,
        "defaultSubtitleId": target.default_subtitle_id,
        "skippedBitmapSubs": target.skipped_bitmap_subs,
        "hasPoster": target.poster_path.as_ref().is_some_and(|p| p.is_file()),
    })
}

pub async fn build_media_target(
    entry: &Entry,
    quality: StreamQuality,
    generation: u64,
    ffmpeg_bin: Option<&PathBuf>,
    temp_root: &std::path::Path,
    preferred_sidecar: Option<&std::path::Path>,
    preferred_sid: Option<u32>,
    explicit_poster: Option<PathBuf>,
) -> Result<Arc<ActiveMediaTarget>, String> {
    let movie_path = entry.movie_meta.file_path.clone();
    if !movie_path.is_file() {
        return Err("Movie file is offline. Reconnect the drive first.".into());
    }
    if entry.movie_meta.downloading {
        return Err("This movie is still downloading.".into());
    }

    let has_ffmpeg = ffmpeg_bin.is_some();
    let probe = media::probe_media(&movie_path).await;
    let duration_secs = if probe.duration_secs > 1.0 {
        probe.duration_secs
    } else {
        crate::media::iina_progress::duration(&movie_path)
            .map(|m| m as f64 * 60.0)
            .unwrap_or(0.0)
    };
    let (mode, engine_label) =
        media::select_playback_mode(&movie_path, &probe, quality, has_ffmpeg);
    let display_label = media::display_label_for(&mode, quality);

    let (subtitles, skipped_bitmap_subs) = subtitles::build_track_list(
        &entry.movie_meta.subtitle_paths,
        &entry.movie_meta.languages,
        &probe.embedded_subtitles,
        preferred_sidecar,
        preferred_sid,
    );
    let default_subtitle_id = subtitles
        .iter()
        .find(|t| t.is_default)
        .map(|t| t.id.clone());

    let poster_path = explicit_poster
        .filter(|p| p.is_file())
        .or_else(|| movies::online::cached_artwork_path(entry));

    let episode_label = format_episode_label(
        entry.movie_meta.season,
        entry.movie_meta.episode,
        entry.movie_meta.episode_title.as_deref(),
    );

    let hls = ffmpeg_bin
        .map(|ff| HlsManager::new(movie_path.clone(), ff.clone(), temp_root.to_owned()));

    Ok(Arc::new(ActiveMediaTarget {
        movie_id: entry.id.clone(),
        title: entry.title.clone(),
        episode_label,
        year: entry.movie_meta.year.clone(),
        movie_path,
        poster_path,
        duration_secs,
        probe,
        quality,
        generation,
        mode,
        engine_label,
        display_label,
        subtitles,
        default_subtitle_id,
        skipped_bitmap_subs,
        hls,
    }))
}

async fn player_page(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(PLAYER_HTML)).into_response()
}

async fn asset_css() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        PLAYER_CSS,
    )
        .into_response()
}

async fn asset_js() -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        PLAYER_JS,
    )
        .into_response()
}

async fn asset_hls_js() -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        HLS_JS,
    )
        .into_response()
}

async fn room_info(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    let target = state.target.read().unwrap().clone();
    Json(build_info_json(&state, &target)).into_response()
}

async fn room_poster(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    let poster_path = state.target.read().unwrap().poster_path.clone();
    let Some(path) = poster_path else {
        return (StatusCode::NOT_FOUND, "No poster").into_response();
    };
    let Ok(bytes) = tokio::fs::read(path).await else {
        return (StatusCode::NOT_FOUND, "No poster").into_response();
    };
    let ctype = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    (
        [
            (header::CONTENT_TYPE, ctype),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

async fn room_library(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let opts = state.hub.options_snapshot();
    if opts.session_mode != "personal" {
        return (
            StatusCode::FORBIDDEN,
            "Library switching is only available in Personal Stream mode.",
        )
            .into_response();
    }
    let current_id = state.target.read().unwrap().movie_id.clone();
    let items: Vec<_> = state
        .catalog_entries
        .iter()
        .filter(|e| !e.movie_meta.downloading && e.movie_meta.file_path.is_file())
        .map(|e| {
            json!({
                "id": e.id,
                "title": e.title,
                "year": e.movie_meta.year,
                "season": e.movie_meta.season,
                "episode": e.movie_meta.episode,
                "episodeTitle": e.movie_meta.episode_title,
                "episodeLabel": format_episode_label(
                    e.movie_meta.season,
                    e.movie_meta.episode,
                    e.movie_meta.episode_title.as_deref(),
                ),
                "mediaType": e.movie_meta.media_type,
                "relativeFolders": e.movie_meta.relative_folders,
                "isCurrent": e.id == current_id,
            })
        })
        .collect();
    Json(json!({ "items": items })).into_response()
}

async fn room_select_media(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
    Json(body): Json<SelectBody>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let opts = state.hub.options_snapshot();
    if opts.session_mode != "personal" {
        return (
            StatusCode::FORBIDDEN,
            "Switching media is only available in Personal Stream mode.",
        )
            .into_response();
    }
    let Some(entry) = state.catalog_entries.iter().find(|e| e.id == body.movie_id) else {
        return (StatusCode::NOT_FOUND, "Movie not found in library.").into_response();
    };
    let (quality, next_gen, old_hls) = {
        let cur = state.target.read().unwrap().clone();
        (cur.quality, cur.generation + 1, cur.hls.clone())
    };
    if let Some(h) = old_hls {
        h.stop_all().await;
    }
    let new_target = match build_media_target(
        entry,
        quality,
        next_gen,
        state.ffmpeg_bin.as_ref(),
        &state.temp_root,
        None,
        None,
        None,
    )
    .await
    {
        Ok(t) => t,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    *state.target.write().unwrap() = new_target.clone();
    state
        .hub
        .reset_for_new_media(new_target.movie_id.clone(), new_target.duration_secs, true);
    (state.on_media_switched)();
    Json(build_info_json(&state, &new_target)).into_response()
}

async fn room_prewarm(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
    Json(body): Json<PrewarmBody>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let target = state.target.read().unwrap().clone();
    let max_check = body.segments.unwrap_or(30).clamp(1, 75);
    let pos = body
        .start_secs
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or_else(|| state.hub.state_snapshot().expected_position(sync::now_ms()));
    let start_seg = (pos / SEG_SECS as f64).floor().max(0.0) as u32;

    let (ready_segments, mode_str) = match (&target.mode, &target.hls) {
        (PlaybackMode::Direct, _) => (max_check, "direct"),
        (PlaybackMode::Hls, Some(hls)) => {
            hls.prewarm_segment(target.quality, target.generation, start_seg);
            let ready = hls.cached_ahead_segments(
                target.quality,
                target.generation,
                start_seg,
                max_check,
            );
            (ready, "hls")
        }
        (PlaybackMode::Hls, None) => (0, "hls"),
    };
    Json(json!({
        "startSeg": start_seg,
        "readySegments": ready_segments,
        "bufferedAheadSecs": ready_segments * SEG_SECS,
        "mode": mode_str,
    }))
    .into_response()
}

async fn room_set_quality(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
    Json(body): Json<QualityBody>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let opts = state.hub.options_snapshot();
    if opts.session_mode != "personal" && opts.host_only_control {
        return (
            StatusCode::FORBIDDEN,
            "Only the host can change quality in Watch Party mode.",
        )
            .into_response();
    }
    let has_ffmpeg = state.ffmpeg_bin.is_some();
    if let Some((hls, mode_str, gen)) =
        super::replace_target_quality(&state.target, has_ffmpeg, body.quality)
    {
        if let Some(h) = hls {
            h.stop_all().await;
        }
        state
            .hub
            .broadcast_quality_changed(&mode_str, body.quality.as_str(), gen);
        (state.on_media_switched)();
    }
    let updated = state.target.read().unwrap().clone();
    Json(build_info_json(&state, &updated)).into_response()
}

async fn room_download(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let opts = state.hub.options_snapshot();
    if opts.session_mode != "personal" {
        return (
            StatusCode::FORBIDDEN,
            "Download is only available in Personal Stream mode.",
        )
            .into_response();
    }
    let target = state.target.read().unwrap().clone();
    let dl_name = match &target.episode_label {
        Some(ep) => format!("{} - {}", target.title, ep),
        None => target.title.clone(),
    };
    media::stream_download_mp4(
        &target.movie_path,
        &target.probe,
        state.ffmpeg_bin.as_deref(),
        &dl_name,
    )
    .await
}

async fn stream_direct(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let movie_path = state.target.read().unwrap().movie_path.clone();
    media::serve_direct_file(&movie_path, &headers).await
}

async fn hls_playlist(
    State(state): State<RoomServerState>,
    AxumPath((token, gen)): AxumPath<(String, u64)>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let target = state.target.read().unwrap().clone();
    let opts = state.hub.options_snapshot();
    if let Some(ref hls) = target.hls {
        let pos = state.hub.state_snapshot().expected_position(sync::now_ms());
        let start_seg = ((pos / SEG_SECS as f64).floor().max(0.0)) as u32;
        hls.prewarm_segment(target.quality, gen, start_seg);
    }
    let body = media::generate_vod_playlist(target.duration_secs, opts.pin.as_deref());
    (
        [
            (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn hls_segment(
    State(state): State<RoomServerState>,
    AxumPath((token, gen, segment)): AxumPath<(String, u64, String)>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let Some(num_str) = segment.strip_prefix("seg_").and_then(|s| s.strip_suffix(".ts")) else {
        return (StatusCode::BAD_REQUEST, "Invalid segment name").into_response();
    };
    if num_str.len() != 5 || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return (StatusCode::BAD_REQUEST, "Invalid segment index").into_response();
    }
    let Ok(seg_idx) = num_str.parse::<u32>() else {
        return (StatusCode::BAD_REQUEST, "Invalid segment index").into_response();
    };
    let target = state.target.read().unwrap().clone();
    let Some(ref hls) = target.hls else {
        return (StatusCode::NOT_FOUND, "HLS unavailable").into_response();
    };
    match hls.get_segment(target.quality, gen, seg_idx).await {
        Ok(path) => match tokio::fs::read(&path).await {
            Ok(bytes) => (
                [
                    (header::CONTENT_TYPE, "video/mp2t"),
                    (header::CACHE_CONTROL, "public, max-age=3600"),
                ],
                bytes,
            )
                .into_response(),
            Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed reading segment").into_response(),
        },
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, e).into_response(),
    }
}

async fn subtitle_vtt(
    State(state): State<RoomServerState>,
    AxumPath((token, sub_file)): AxumPath<(String, String)>,
    headers: HeaderMap,
    Query(query): Query<PinQuery>,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    if !check_pin(&state, &headers, &query) {
        return (StatusCode::UNAUTHORIZED, "Invalid PIN").into_response();
    }
    let Some(sub_id) = sub_file.strip_suffix(".vtt") else {
        return (StatusCode::BAD_REQUEST, "Invalid subtitle path").into_response();
    };
    let target = state.target.read().unwrap().clone();
    let Some(track) = target.subtitles.iter().find(|t| t.id == sub_id) else {
        return (StatusCode::NOT_FOUND, "Subtitle track not found").into_response();
    };
    let cache_dir = state.temp_root.join(format!("subs-g{}", target.generation));
    match subtitles::ensure_vtt(
        track,
        &target.movie_path,
        state.ffmpeg_bin.as_deref(),
        &cache_dir,
    )
    .await
    {
        Ok(vtt) => (
            [
                (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            vtt,
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn ws_handler(
    State(state): State<RoomServerState>,
    AxumPath(token): AxumPath<String>,
    ws: WebSocketUpgrade,
) -> Response {
    if !check_token(&state, &token) {
        return (StatusCode::NOT_FOUND, "Room not found").into_response();
    }
    let hub = state.hub.clone();
    ws.on_upgrade(move |socket| sync::handle_socket(socket, hub))
}

pub fn build_router(state: RoomServerState) -> Router {
    Router::new()
        .route("/w/{token}", get(player_page))
        .route("/assets/player.css", get(asset_css))
        .route("/assets/player.js", get(asset_js))
        .route("/assets/hls.light.min.js", get(asset_hls_js))
        .route("/api/{token}/info", get(room_info))
        .route("/api/{token}/poster", get(room_poster))
        .route("/api/{token}/library", get(room_library))
        .route("/api/{token}/select", post(room_select_media))
        .route("/api/{token}/prewarm", post(room_prewarm))
        .route("/api/{token}/quality", post(room_set_quality))
        .route("/api/{token}/download", get(room_download))
        .route("/api/{token}/stream/direct", get(stream_direct))
        .route("/api/{token}/hls/{gen}/index.m3u8", get(hls_playlist))
        .route("/api/{token}/hls/{gen}/{segment}", get(hls_segment))
        .route("/api/{token}/subtitles/{sub_file}", get(subtitle_vtt))
        .route("/ws/{token}", get(ws_handler))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movies::scanner::Movie;
    use crate::share::subtitles::SubtitleSource;
    use crate::share::sync::RoomOptions;
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::{connect_async, tungstenite::Message as WsMsg};

    async fn raw_http_req(
        port: u16,
        method: &str,
        path: &str,
        range: Option<&str>,
        body: Option<&str>,
    ) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
        if let Some(r) = range {
            req.push_str(&format!("Range: {r}\r\n"));
        }
        if let Some(b) = body {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
            req.push_str("\r\n");
            req.push_str(b);
        } else {
            req.push_str("\r\n");
        }
        s.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf).into_owned()
    }

    async fn spawn_test_server(
        session_mode: &str,
        pin: Option<&str>,
    ) -> (u16, tempfile::TempDir, tokio::task::JoinHandle<()>) {
        let tmp = tempfile::tempdir().unwrap();
        let movie = tmp.path().join("demo.mp4");
        let movie2 = tmp.path().join("ep2.mp4");
        tokio::fs::write(&movie, b"0123456789ABCDEF").await.unwrap();
        tokio::fs::write(&movie2, b"FEDCBA9876543210").await.unwrap();
        let srt = tmp.path().join("demo.zh-TW.srt");
        tokio::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,000\n你好\n")
            .await
            .unwrap();

        let track = ShareSubtitleTrack {
            id: "sidecar-0".into(),
            label: "zh-TW".into(),
            lang: "zh-TW".into(),
            source: Some(SubtitleSource::Sidecar { path: srt }),
            source_kind: "sidecar".into(),
            is_default: true,
        };
        let hub = SyncHub::new(
            "movie:1".into(),
            120.0,
            RoomOptions {
                session_mode: session_mode.into(),
                host_only_control: false,
                wait_for_buffer: false,
                pin: pin.map(String::from),
                sync_with_iina: false,
            },
            0.0,
            Arc::new(|| {}),
        );
        let entry1 = Entry {
            id: "movie:1".into(),
            title: "My Show".into(),
            movie_meta: Movie {
                file_path: movie.clone(),
                year: Some("2026".into()),
                resolution: Some("1080p".into()),
                codec: Some("H.264".into()),
                subtitle_paths: vec![],
                languages: vec![],
                added: 1,
                downloading: false,
                season: Some(1),
                episode: Some(1),
                episode_title: Some("Pilot".into()),
                media_type: "tv".into(),
                root_folder: None,
                relative_folders: vec!["My Show".into()],
            },
        };
        let entry2 = Entry {
            id: "movie:2".into(),
            title: "My Show".into(),
            movie_meta: Movie {
                file_path: movie2,
                episode: Some(2),
                episode_title: Some("Next".into()),
                ..entry1.movie_meta.clone()
            },
        };
        let target = Arc::new(ActiveMediaTarget {
            movie_id: "movie:1".into(),
            title: "My Show".into(),
            episode_label: Some("S01E01 · Pilot".into()),
            year: Some("2026".into()),
            movie_path: movie,
            poster_path: None,
            duration_secs: 120.0,
            probe: media::MediaProbe::default(),
            quality: StreamQuality::Original,
            generation: 1,
            mode: PlaybackMode::Direct,
            engine_label: "Direct Play".into(),
            display_label: "Direct Play".into(),
            subtitles: vec![track],
            default_subtitle_id: Some("sidecar-0".into()),
            skipped_bitmap_subs: 0,
            hls: None,
        });
        let state = RoomServerState {
            token: "tok123".into(),
            ffmpeg_bin: None,
            temp_root: tmp.path().to_owned(),
            target: Arc::new(RwLock::new(target)),
            catalog_entries: Arc::new(vec![entry1, entry2]),
            hub,
            on_media_switched: Arc::new(|| {}),
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = build_router(state);
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (port, tmp, handle)
    }

    #[tokio::test]
    async fn serves_range_vtt_pin_and_hls_playlist_with_pin() {
        let (port, _tmp, handle) = spawn_test_server("party", Some("4321")).await;

        let bad = raw_http_req(port, "GET", "/w/wrong", None, None).await;
        assert!(bad.starts_with("HTTP/1.1 404"), "got {bad}");

        let unauth = raw_http_req(port, "GET", "/api/tok123/stream/direct", Some("bytes=0-3"), None).await;
        assert!(unauth.starts_with("HTTP/1.1 401"), "got {unauth}");

        let ok_range = raw_http_req(
            port,
            "GET",
            "/api/tok123/stream/direct?pin=4321",
            Some("bytes=4-7"),
            None,
        )
        .await;
        assert!(ok_range.starts_with("HTTP/1.1 206"), "got {ok_range}");
        assert!(ok_range.to_ascii_lowercase().contains("content-range: bytes 4-7/16"));
        assert!(ok_range.ends_with("4567"));

        let vtt = raw_http_req(port, "GET", "/api/tok123/subtitles/sidecar-0.vtt?pin=4321", None, None).await;
        assert!(vtt.starts_with("HTTP/1.1 200"), "got {vtt}");
        assert!(vtt.contains("WEBVTT"));
        assert!(vtt.contains("00:00:01.000 --> 00:00:03.000\n你好"));

        let m3u8 = raw_http_req(port, "GET", "/api/tok123/hls/1/index.m3u8?pin=4321", None, None).await;
        assert!(m3u8.starts_with("HTTP/1.1 200"), "got {m3u8}");
        assert!(m3u8.contains("seg_00000.ts?pin=4321"));

        let lib_forbidden = raw_http_req(port, "GET", "/api/tok123/library?pin=4321", None, None).await;
        assert!(lib_forbidden.starts_with("HTTP/1.1 403"), "got {lib_forbidden}");

        handle.abort();
    }

    #[tokio::test]
    async fn websocket_join_does_not_deadlock_and_serves_concurrent_info() {
        let (port, _tmp, handle) = spawn_test_server("personal", None).await;
        let ws_url = format!("ws://127.0.0.1:{port}/ws/tok123");
        let (mut ws, _) = connect_async(&ws_url).await.expect("ws connect");

        ws.send(WsMsg::Text(
            json!({ "type": "join", "name": "iPhone", "isHost": false })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();

        let welcome = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while let Some(Ok(msg)) = ws.next().await {
                if let WsMsg::Text(t) = msg {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v["type"] == "welcome" {
                        return v;
                    }
                }
            }
            panic!("ws closed before welcome");
        })
        .await
        .expect("timed out waiting for welcome (deadlock!)");
        assert_eq!(welcome["peers"].as_array().unwrap().len(), 1);
        assert_eq!(welcome["sessionMode"], "personal");

        // Concurrent HTTP /info must respond immediately without blocking.
        let info = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            raw_http_req(port, "GET", "/api/tok123/info", None, None),
        )
        .await
        .expect("info request blocked after ws join");
        assert!(info.starts_with("HTTP/1.1 200"), "got {info}");
        assert!(info.contains("\"peersCount\":1"));

        // Ping -> pong
        ws.send(WsMsg::Text(
            json!({ "type": "ping", "clientSendMs": 12345 })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        let pong = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while let Some(Ok(msg)) = ws.next().await {
                if let WsMsg::Text(t) = msg {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v["type"] == "pong" {
                        return v;
                    }
                }
            }
            panic!("ws closed before pong");
        })
        .await
        .expect("pong timeout");
        assert_eq!(pong["clientSendMs"], 12345);

        // Personal library returns items without file paths and allows switching episodes.
        let lib = raw_http_req(port, "GET", "/api/tok123/library", None, None).await;
        assert!(lib.starts_with("HTTP/1.1 200"), "got {lib}");
        assert!(lib.contains("S01E02 · Next"));
        assert!(!lib.contains("filePath"));

        let sel = raw_http_req(
            port,
            "POST",
            "/api/tok123/select",
            None,
            Some(r#"{"movieId":"movie:2"}"#),
        )
        .await;
        assert!(sel.starts_with("HTTP/1.1 200"), "got {sel}");
        assert!(sel.contains("S01E02 · Next"));

        let prewarm = raw_http_req(
            port,
            "POST",
            "/api/tok123/prewarm",
            None,
            Some(r#"{"startSecs":0,"segments":15}"#),
        )
        .await;
        assert!(prewarm.starts_with("HTTP/1.1 200"), "got {prewarm}");
        assert!(prewarm.contains("\"bufferedAheadSecs\""));

        let qual = raw_http_req(
            port,
            "POST",
            "/api/tok123/quality",
            None,
            Some(r#"{"quality":"480p"}"#),
        )
        .await;
        assert!(qual.starts_with("HTTP/1.1 200"), "got {qual}");
        assert!(qual.contains("\"quality\":\"480p\""));

        handle.abort();
    }
}
