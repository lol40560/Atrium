use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{broadcast, oneshot};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerSnapshot {
    pub id: String,
    pub name: String,
    pub is_host: bool,
    pub rtt_ms: i64,
    pub drift_ms: i64,
    pub buffering: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub playing: bool,
    pub anchor_pos: f64,
    pub anchor_server_ms: i64,
    pub playback_rate: f64,
    pub seq: u64,
    pub waiting_for_buffer: bool,
    pub buffering_peers: Vec<String>,
}

impl SyncState {
    pub fn expected_position(&self, server_now_ms: i64) -> f64 {
        if !self.playing || self.waiting_for_buffer {
            return self.anchor_pos.max(0.0);
        }
        let elapsed = (server_now_ms - self.anchor_server_ms).max(0) as f64 / 1000.0;
        (self.anchor_pos + elapsed * self.playback_rate).max(0.0)
    }
}

#[derive(Clone, Debug)]
pub enum IinaSyncEvent {
    Pause(bool, f64),
    Seek(f64, bool),
    Position(f64, bool),
    Ended,
}

#[derive(Clone, Debug)]
pub struct RoomOptions {
    pub session_mode: String, // "personal" | "party"
    pub host_only_control: bool,
    pub wait_for_buffer: bool,
    pub pin: Option<String>,
    pub sync_with_iina: bool,
}

fn peers_from_inner(g: &HubInner) -> Vec<PeerSnapshot> {
    let mut list: Vec<PeerSnapshot> = g
        .peers
        .values()
        .map(|p| PeerSnapshot {
            id: p.id.clone(),
            name: p.name.clone(),
            is_host: p.is_host,
            rtt_ms: p.rtt_ms,
            drift_ms: p.drift_ms,
            buffering: p.buffering,
        })
        .collect();
    list.sort_by(|a, b| b.is_host.cmp(&a.is_host).then_with(|| a.name.cmp(&b.name)));
    list
}

struct PeerEntry {
    id: String,
    name: String,
    is_host: bool,
    rtt_ms: i64,
    drift_ms: i64,
    buffering: bool,
    last_seen_ms: i64,
    kick_tx: Option<oneshot::Sender<()>>,
}

struct HubInner {
    movie_id: String,
    duration_secs: f64,
    options: RoomOptions,
    state: SyncState,
    peers: HashMap<String, PeerEntry>,
    pending_resume_after_buffer: bool,
    buffer_wait_started: Option<Instant>,
    iina_suppress_until: Instant,
    iina_last_pos: f64,
    iina_last_paused: bool,
    iina_active: bool,
}

pub struct SyncHub {
    inner: Mutex<HubInner>,
    tx: broadcast::Sender<Value>,
    on_change: Arc<dyn Fn() + Send + Sync>,
}

impl SyncHub {
    pub fn new(
        movie_id: String,
        duration_secs: f64,
        options: RoomOptions,
        initial_pos: f64,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        let (tx, _) = broadcast::channel(128);
        let state = SyncState {
            playing: false,
            anchor_pos: initial_pos.max(0.0),
            anchor_server_ms: now_ms(),
            playback_rate: 1.0,
            seq: 1,
            waiting_for_buffer: false,
            buffering_peers: vec![],
        };
        Arc::new(Self {
            inner: Mutex::new(HubInner {
                movie_id,
                duration_secs,
                options,
                state,
                peers: HashMap::new(),
                pending_resume_after_buffer: false,
                buffer_wait_started: None,
                iina_suppress_until: Instant::now(),
                iina_last_pos: initial_pos.max(0.0),
                iina_last_paused: true,
                iina_active: false,
            }),
            tx,
            on_change,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.tx.subscribe()
    }

    pub fn state_snapshot(&self) -> SyncState {
        self.inner.lock().unwrap().state.clone()
    }

    pub fn options_snapshot(&self) -> RoomOptions {
        self.inner.lock().unwrap().options.clone()
    }

    pub fn peer_snapshots(&self) -> Vec<PeerSnapshot> {
        let guard = self.inner.lock().unwrap();
        peers_from_inner(&guard)
    }

    pub fn snapshot_all(&self) -> (SyncState, RoomOptions, Vec<PeerSnapshot>, bool) {
        let g = self.inner.lock().unwrap();
        (g.state.clone(), g.options.clone(), peers_from_inner(&g), g.iina_active)
    }

    pub fn reset_for_new_media(&self, movie_id: String, duration_secs: f64, auto_play: bool) {
        let now = now_ms();
        let payload = {
            let mut g = self.inner.lock().unwrap();
            g.movie_id = movie_id.clone();
            g.duration_secs = duration_secs;
            g.state.playing = auto_play;
            g.state.anchor_pos = 0.0;
            g.state.anchor_server_ms = now;
            g.state.playback_rate = 1.0;
            g.state.waiting_for_buffer = false;
            g.state.buffering_peers.clear();
            g.state.seq += 1;
            g.pending_resume_after_buffer = false;
            g.buffer_wait_started = None;
            g.iina_last_pos = 0.0;
            g.iina_last_paused = !auto_play;
            g.iina_active = false;
            for p in g.peers.values_mut() {
                p.buffering = false;
                p.drift_ms = 0;
            }
            json!({
                "type": "mediaChanged",
                "movieId": movie_id,
                "state": g.state,
                "serverNowMs": now,
            })
        };
        let _ = self.tx.send(payload);
        (self.on_change)();
    }

    pub fn iina_synced(&self) -> bool {
        let g = self.inner.lock().unwrap();
        g.options.sync_with_iina && g.iina_active
    }

    pub fn pin_matches(&self, candidate: Option<&str>) -> bool {
        let g = self.inner.lock().unwrap();
        match &g.options.pin {
            None => true,
            Some(expected) if expected.is_empty() => true,
            Some(expected) => candidate == Some(expected.as_str()),
        }
    }

    pub fn update_options(&self, next: RoomOptions) {
        let payload = {
            let mut g = self.inner.lock().unwrap();
            g.options = next.clone();
            if !next.wait_for_buffer && g.state.waiting_for_buffer {
                g.state.waiting_for_buffer = false;
                g.state.buffering_peers.clear();
                g.state.anchor_server_ms = now_ms();
                g.state.seq += 1;
                if g.pending_resume_after_buffer {
                    g.state.playing = true;
                    g.pending_resume_after_buffer = false;
                }
            }
            json!({
                "type": "options",
                "sessionMode": g.options.session_mode,
                "hostOnlyControl": g.options.host_only_control,
                "waitForBuffer": g.options.wait_for_buffer,
                "requiresPin": g.options.pin.as_ref().is_some_and(|p| !p.is_empty()),
                "state": g.state,
                "serverNowMs": now_ms(),
            })
        };
        let _ = self.tx.send(payload);
        (self.on_change)();
    }

    pub fn kick_peer(&self, peer_id: &str) -> bool {
        let tx = {
            let mut g = self.inner.lock().unwrap();
            g.peers.get_mut(peer_id).and_then(|p| p.kick_tx.take())
        };
        if let Some(kick) = tx {
            let _ = kick.send(());
            true
        } else {
            false
        }
    }

    pub fn broadcast_quality_changed(&self, mode: &str, quality: &str, generation: u64) {
        let _ = self.tx.send(json!({
            "type": "streamChanged",
            "mode": mode,
            "quality": quality,
            "generation": generation,
            "state": self.state_snapshot(),
            "serverNowMs": now_ms(),
        }));
    }

    fn broadcast_state(&self, actor: &str, reason: &str, from_iina: bool) {
        let msg = {
            let g = self.inner.lock().unwrap();
            json!({
                "type": "state",
                "state": g.state,
                "serverNowMs": now_ms(),
                "actor": actor,
                "reason": reason,
                "fromIina": from_iina,
            })
        };
        let _ = self.tx.send(msg);
        (self.on_change)();
    }

    fn broadcast_peers(&self) {
        let peers = self.peer_snapshots();
        let _ = self.tx.send(json!({ "type": "peers", "peers": peers }));
        (self.on_change)();
    }

    pub fn apply_control(
        &self,
        is_host: bool,
        actor: &str,
        action: &str,
        pos_opt: Option<f64>,
        from_iina: bool,
    ) -> Result<(), &'static str> {
        let now = now_ms();
        let changed = {
            let mut g = self.inner.lock().unwrap();
            let effective_host_only = g.options.session_mode != "personal" && g.options.host_only_control;
            if effective_host_only && !is_host {
                return Err("HOST_ONLY");
            }
            let max_dur = if g.duration_secs > 1.0 {
                g.duration_secs
            } else {
                f64::MAX
            };
            let current = g.state.expected_position(now);
            let next_pos = pos_opt
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, max_dur))
                .unwrap_or(current);

            if !from_iina {
                // Suppress IINA echo when server drives IINA
                g.iina_suppress_until = Instant::now() + Duration::from_millis(900);
            }

            match action {
                "play" => {
                    g.state.anchor_pos = next_pos;
                    g.state.anchor_server_ms = now;
                    g.state.playing = true;
                    g.state.waiting_for_buffer = false;
                    g.state.buffering_peers.clear();
                    g.pending_resume_after_buffer = false;
                    g.buffer_wait_started = None;
                    g.state.seq += 1;
                    true
                }
                "pause" => {
                    g.state.anchor_pos = next_pos;
                    g.state.anchor_server_ms = now;
                    g.state.playing = false;
                    g.state.waiting_for_buffer = false;
                    g.pending_resume_after_buffer = false;
                    g.buffer_wait_started = None;
                    g.state.seq += 1;
                    true
                }
                "seek" => {
                    g.state.anchor_pos = next_pos;
                    g.state.anchor_server_ms = now;
                    g.state.seq += 1;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.broadcast_state(actor, action, from_iina);
        }
        Ok(())
    }

    pub fn set_peer_buffering(&self, peer_id: &str, buffering: bool) {
        let now = now_ms();
        let should_broadcast = {
            let mut g = self.inner.lock().unwrap();
            if let Some(p) = g.peers.get_mut(peer_id) {
                if p.buffering == buffering {
                    return;
                }
                p.buffering = buffering;
                p.last_seen_ms = now;
            } else {
                return;
            }
            let effective_wait = g.options.session_mode != "personal" && g.options.wait_for_buffer;
            if !effective_wait {
                false
            } else {
                let buffering_names: Vec<String> = g
                    .peers
                    .values()
                    .filter(|p| p.buffering)
                    .map(|p| p.name.clone())
                    .collect();
                if !buffering_names.is_empty() && (g.state.playing || g.state.waiting_for_buffer) {
                    if !g.state.waiting_for_buffer {
                        g.state.anchor_pos = g.state.expected_position(now);
                        g.state.anchor_server_ms = now;
                        g.pending_resume_after_buffer = g.state.playing;
                        g.buffer_wait_started = Some(Instant::now());
                    }
                    g.state.waiting_for_buffer = true;
                    g.state.buffering_peers = buffering_names;
                    g.state.seq += 1;
                    true
                } else if buffering_names.is_empty() && g.state.waiting_for_buffer {
                    g.state.waiting_for_buffer = false;
                    g.state.buffering_peers.clear();
                    g.state.anchor_server_ms = now;
                    g.buffer_wait_started = None;
                    if g.pending_resume_after_buffer {
                        g.state.playing = true;
                        g.pending_resume_after_buffer = false;
                    }
                    g.state.seq += 1;
                    true
                } else {
                    false
                }
            }
        };
        if should_broadcast {
            self.broadcast_state("System", "buffer", false);
        }
        self.broadcast_peers();
    }

    pub fn release_expired_buffer_wait(&self) {
        let now = now_ms();
        let released = {
            let mut g = self.inner.lock().unwrap();
            if g.state.waiting_for_buffer
                && g.buffer_wait_started
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(6))
            {
                g.state.waiting_for_buffer = false;
                g.state.buffering_peers.clear();
                for p in g.peers.values_mut() {
                    p.buffering = false;
                }
                g.state.anchor_server_ms = now;
                g.buffer_wait_started = None;
                if g.pending_resume_after_buffer {
                    g.state.playing = true;
                    g.pending_resume_after_buffer = false;
                }
                g.state.seq += 1;
                true
            } else {
                false
            }
        };
        if released {
            self.broadcast_state("System", "buffer-timeout", false);
        }
    }

    pub fn on_iina_event(&self, movie_id: &str, event: IinaSyncEvent) {
        enum Action {
            None,
            Control(&'static str, f64),
            Notify,
        }
        let action = {
            let mut g = self.inner.lock().unwrap();
            if g.movie_id != movie_id {
                return;
            }
            if !g.options.sync_with_iina {
                return;
            }
            match event {
                IinaSyncEvent::Ended => {
                    g.iina_active = false;
                    Action::Notify
                }
                IinaSyncEvent::Position(pos, paused) => {
                    g.iina_active = true;
                    g.iina_last_pos = pos;
                    g.iina_last_paused = paused;
                    Action::None
                }
                IinaSyncEvent::Pause(paused, pos) => {
                    g.iina_active = true;
                    g.iina_last_pos = pos;
                    g.iina_last_paused = paused;
                    if Instant::now() < g.iina_suppress_until {
                        Action::None
                    } else {
                        Action::Control(if paused { "pause" } else { "play" }, pos)
                    }
                }
                IinaSyncEvent::Seek(pos, paused) => {
                    g.iina_active = true;
                    g.iina_last_pos = pos;
                    g.iina_last_paused = paused;
                    if Instant::now() < g.iina_suppress_until {
                        Action::None
                    } else {
                        Action::Control("seek", pos)
                    }
                }
            }
        };
        match action {
            Action::None => {}
            Action::Notify => (self.on_change)(),
            Action::Control(act, pos) => {
                let _ = self.apply_control(true, "Host (IINA)", act, Some(pos), true);
            }
        }
    }

    pub fn mark_iina_suppressed(&self) {
        self.inner.lock().unwrap().iina_suppress_until =
            Instant::now() + Duration::from_millis(900);
    }

    pub fn movie_id(&self) -> String {
        self.inner.lock().unwrap().movie_id.clone()
    }
}

fn random_peer_id() -> String {
    let mut b = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn spawn_iina_bridge(hub: Arc<SyncHub>) -> tokio::task::JoinHandle<()> {
    let mut rx = hub.subscribe();
    tokio::spawn(async move {
        let mut last_seq = 0u64;
        let mut ticker = tokio::time::interval(Duration::from_millis(1200));
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    hub.release_expired_buffer_wait();
                    if !hub.iina_synced() {
                        continue;
                    }
                    let Some((active_id, pos, paused)) = crate::movies::ipc::active_playback_snapshot() else {
                        continue;
                    };
                    if active_id != hub.movie_id() {
                        continue;
                    }
                    let state = hub.state_snapshot();
                    let expected = state.expected_position(now_ms());
                    let should_pause = !state.playing || state.waiting_for_buffer;
                    if should_pause != paused {
                        hub.mark_iina_suppressed();
                        let _ = crate::movies::ipc::send_active_command(
                            json!({ "command": ["set_property", "pause", should_pause] })
                        ).await;
                        continue;
                    }
                    if !should_pause {
                        let drift = expected - pos; // positive => IINA is behind
                        if drift.abs() > 1.2 {
                            hub.mark_iina_suppressed();
                            let _ = crate::movies::ipc::send_active_command(
                                json!({ "command": ["set_property", "time-pos", expected] })
                            ).await;
                            let _ = crate::movies::ipc::send_active_command(
                                json!({ "command": ["set_property", "speed", 1.0] })
                            ).await;
                        } else if drift.abs() > 0.16 {
                            let speed = if drift > 0.0 { 1.04 } else { 0.96 };
                            let _ = crate::movies::ipc::send_active_command(
                                json!({ "command": ["set_property", "speed", speed] })
                            ).await;
                        } else {
                            let _ = crate::movies::ipc::send_active_command(
                                json!({ "command": ["set_property", "speed", 1.0] })
                            ).await;
                        }
                    }
                }
                msg = rx.recv() => {
                    let Ok(val) = msg else { break; };
                    if val["type"].as_str() != Some("state") || val["fromIina"].as_bool() == Some(true) {
                        continue;
                    }
                    let Some(active_id) = crate::movies::ipc::active_movie_id() else {
                        continue;
                    };
                    if active_id != hub.movie_id() || !hub.options_snapshot().sync_with_iina {
                        continue;
                    }
                    let state = hub.state_snapshot();
                    if state.seq == last_seq {
                        continue;
                    }
                    last_seq = state.seq;
                    let target = state.expected_position(now_ms());
                    let should_pause = !state.playing || state.waiting_for_buffer;
                    hub.mark_iina_suppressed();
                    let _ = crate::movies::ipc::send_active_command(
                        json!({ "command": ["set_property", "time-pos", target] })
                    ).await;
                    let _ = crate::movies::ipc::send_active_command(
                        json!({ "command": ["set_property", "pause", should_pause] })
                    ).await;
                }
            }
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ClientMsg {
    Join {
        name: Option<String>,
        pin: Option<String>,
        is_host: Option<bool>,
    },
    Ping {
        #[serde(rename = "clientSendMs")]
        client_send_ms: i64,
    },
    Control {
        action: String,
        pos: Option<f64>,
    },
    Buffering {
        buffering: bool,
    },
    Report {
        #[serde(rename = "rttMs")]
        rtt_ms: Option<i64>,
        #[serde(rename = "driftMs")]
        drift_ms: Option<i64>,
    },
    React {
        emoji: String,
    },
}

const ALLOWED_EMOJIS: &[&str] = &["❤️", "😂", "👏", "😮", "🔥", "🍿", "😢", "👍"];

pub async fn handle_socket(socket: WebSocket, hub: Arc<SyncHub>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut bcast = hub.subscribe();
    let (kick_tx, mut kick_rx) = oneshot::channel::<()>();

    let mut joined_id: Option<String> = None;
    let mut joined_name = String::from("Guest");
    let mut is_host = false;
    let mut kick_slot = Some(kick_tx);
    let mut seen_emojis: HashSet<&'static str> = HashSet::new();
    for e in ALLOWED_EMOJIS {
        seen_emojis.insert(*e);
    }

    loop {
        tokio::select! {
            _ = &mut kick_rx => {
                let _ = ws_tx.send(Message::Text(json!({ "type": "kicked" }).to_string().into())).await;
                break;
            }
            bmsg = bcast.recv() => {
                if joined_id.is_none() {
                    continue;
                }
                match bmsg {
                    Ok(val) => {
                        if ws_tx.send(Message::Text(val.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = ws_rx.next() => {
                let Some(Ok(msg)) = incoming else { break; };
                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(parsed) = serde_json::from_str::<ClientMsg>(&text) else {
                    continue;
                };
                match parsed {
                    ClientMsg::Join { name, pin, is_host: req_host } => {
                        if !hub.pin_matches(pin.as_deref()) {
                            let _ = ws_tx.send(Message::Text(json!({
                                "type": "error",
                                "code": "BAD_PIN",
                                "message": "Incorrect room PIN."
                            }).to_string().into())).await;
                            continue;
                        }
                        if joined_id.is_none() {
                            let pid = random_peer_id();
                            let clean_name = name
                                .unwrap_or_default()
                                .trim()
                                .chars()
                                .take(24)
                                .collect::<String>();
                            joined_name = if clean_name.is_empty() {
                                if req_host.unwrap_or(false) { "Host".into() } else { "Viewer".into() }
                            } else {
                                clean_name
                            };
                            is_host = req_host.unwrap_or(false);
                            let entry = PeerEntry {
                                id: pid.clone(),
                                name: joined_name.clone(),
                                is_host,
                                rtt_ms: 0,
                                drift_ms: 0,
                                buffering: false,
                                last_seen_ms: now_ms(),
                                kick_tx: kick_slot.take(),
                            };
                            hub.inner.lock().unwrap().peers.insert(pid.clone(), entry);
                            joined_id = Some(pid.clone());

                            let welcome = {
                                let g = hub.inner.lock().unwrap();
                                json!({
                                    "type": "welcome",
                                    "peerId": pid,
                                    "name": joined_name,
                                    "isHost": is_host,
                                    "sessionMode": g.options.session_mode,
                                    "hostOnlyControl": g.options.session_mode != "personal" && g.options.host_only_control,
                                    "waitForBuffer": g.options.session_mode != "personal" && g.options.wait_for_buffer,
                                    "state": g.state,
                                    "peers": peers_from_inner(&g),
                                    "serverNowMs": now_ms(),
                                })
                            };
                            let _ = ws_tx.send(Message::Text(welcome.to_string().into())).await;
                            hub.broadcast_peers();
                        }
                    }
                    ClientMsg::Ping { client_send_ms } => {
                        let _ = ws_tx.send(Message::Text(json!({
                            "type": "pong",
                            "clientSendMs": client_send_ms,
                            "serverNowMs": now_ms(),
                        }).to_string().into())).await;
                    }
                    ClientMsg::Control { action, pos } => {
                        if joined_id.is_none() { continue; }
                        if let Err(code) = hub.apply_control(is_host, &joined_name, &action, pos, false) {
                            let _ = ws_tx.send(Message::Text(json!({
                                "type": "error",
                                "code": code,
                                "message": "Only the host can control playback."
                            }).to_string().into())).await;
                        }
                    }
                    ClientMsg::Buffering { buffering } => {
                        if let Some(ref pid) = joined_id {
                            hub.set_peer_buffering(pid, buffering);
                        }
                    }
                    ClientMsg::Report { rtt_ms, drift_ms } => {
                        if let Some(ref pid) = joined_id {
                            let mut updated = false;
                            {
                                let mut g = hub.inner.lock().unwrap();
                                if let Some(p) = g.peers.get_mut(pid) {
                                    if let Some(r) = rtt_ms { p.rtt_ms = r.clamp(0, 10_000); }
                                    if let Some(d) = drift_ms { p.drift_ms = d.clamp(-60_000, 60_000); }
                                    p.last_seen_ms = now_ms();
                                    updated = true;
                                }
                            }
                            if updated {
                                hub.broadcast_peers();
                            }
                        }
                    }
                    ClientMsg::React { emoji } => {
                        if joined_id.is_none() { continue; }
                        if seen_emojis.contains(emoji.as_str()) {
                            let _ = hub.tx.send(json!({
                                "type": "react",
                                "emoji": emoji,
                                "name": joined_name,
                            }));
                        }
                    }
                }
            }
        }
    }

    if let Some(pid) = joined_id {
        let was_buffering = {
            let mut g = hub.inner.lock().unwrap();
            g.peers.remove(&pid).is_some_and(|p| p.buffering)
        };
        if was_buffering {
            hub.set_peer_buffering(&pid, false);
        }
        hub.broadcast_peers();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_expected_position_and_enforces_host_control() {
        let opts = RoomOptions {
            session_mode: "party".into(),
            host_only_control: true,
            wait_for_buffer: false,
            pin: Some("1234".into()),
            sync_with_iina: false,
        };
        let hub = SyncHub::new("movie:1".into(), 300.0, opts, 10.0, Arc::new(|| {}));
        assert!(!hub.pin_matches(Some("9999")));
        assert!(hub.pin_matches(Some("1234")));

        assert_eq!(
            hub.apply_control(false, "Guest", "play", Some(20.0), false),
            Err("HOST_ONLY")
        );
        assert!(hub.apply_control(true, "Host", "play", Some(20.0), false).is_ok());

        let s = hub.state_snapshot();
        assert!(s.playing);
        assert!((s.expected_position(s.anchor_server_ms + 2500) - 22.5).abs() < 0.01);

        assert!(hub.apply_control(true, "Host", "pause", Some(25.0), false).is_ok());
        let p = hub.state_snapshot();
        assert!(!p.playing);
        assert!((p.expected_position(p.anchor_server_ms + 10_000) - 25.0).abs() < 0.01);
    }
}
