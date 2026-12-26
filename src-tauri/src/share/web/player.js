(() => {
  const pathParts = location.pathname.split("/").filter(Boolean);
  const token = pathParts[1] || "";
  const urlParams = new URLSearchParams(location.search);
  const isHostParam = urlParams.get("host") === "1";

  const el = (id) => document.getElementById(id);
  const video = el("video");
  const stage = el("stage");
  const joinGate = el("joinGate");
  const brandMark = el("brandMark");
  const joinTitle = el("joinTitle");
  const joinEpisode = el("joinEpisode");
  const joinMeta = el("joinMeta");
  const joinBtn = el("joinBtn");
  const preloadGateBtn = el("preloadGateBtn");
  const preloadGateStatus = el("preloadGateStatus");
  const joinError = el("joinError");
  const joinHint = el("joinHint");
  const nameField = el("nameField");
  const nameInput = el("nameInput");
  const pinField = el("pinField");
  const pinInput = el("pinInput");
  const backdrop = el("backdrop");
  const captionOverlay = el("captionOverlay");
  const captionText = el("captionText");
  const syncPill = el("syncPill");
  const syncDot = el("syncDot");
  const syncText = el("syncText");
  const viewersBtn = el("viewersBtn");
  const viewerCount = el("viewerCount");
  const emojiQuick = el("emojiQuick");
  const preloadBtn = el("preloadBtn");
  const preloadLabel = el("preloadLabel");
  const nextEpBtn = el("nextEpBtn");
  const libraryBtn = el("libraryBtn");
  const librarySheet = el("librarySheet");
  const downloadMp4Link = el("downloadMp4Link");
  const librarySearch = el("librarySearch");
  const seriesSection = el("seriesSection");
  const seriesLabel = el("seriesLabel");
  const seriesList = el("seriesList");
  const allLibraryList = el("allLibraryList");
  const qualityBtn = el("qualityBtn");
  const qualitySheet = el("qualitySheet");
  const qualityList = el("qualityList");
  const waitOverlay = el("waitOverlay");
  const waitLabel = el("waitLabel");
  const toastEl = el("toast");
  const seekBar = el("seekBar");
  const scrubBuffered = el("scrubBuffered");
  const curTime = el("curTime");
  const durTime = el("durTime");
  const playBtn = el("playBtn");
  const muteBtn = el("muteBtn");
  const ccSheet = el("ccSheet");
  const viewersSheet = el("viewersSheet");
  const trackList = el("trackList");
  const viewersList = el("viewersList");
  const offReset = el("offReset");
  const ccNotice = el("ccNotice");

  let info = null;
  let sessionMode = "personal";
  let libraryItems = [];
  let nextEpisodeItem = null;
  let pin = "";
  let ws = null;
  let hls = null;
  let myPeerId = "";
  let isHost = isHostParam;
  let hostOnlyControl = false;
  let waitForBuffer = false;
  let roomState = {
    playing: false,
    anchorPos: 0,
    anchorServerMs: Date.now(),
    playbackRate: 1,
    waitingForBuffer: false,
    bufferingPeers: [],
  };
  let clockOffsetMs = 0;
  let bestRtt = Infinity;
  let currentRtt = 0;
  let lastHardSeekAt = 0;
  let lastControlSentAt = 0;
  let isScrubbing = false;
  let hideTimer = 0;
  let toastTimer = 0;
  let inIosNativeFs = false;
  let preloadAbort = null;
  let bufferedAheadSecs = 0;

  // Subtitle state
  const storageKey = `atrium-cc-${token}`;
  let selectedSubId = "";
  let subOffsetSecs = 0;
  let subSize = "m";
  let cueCache = new Map();
  let nativeTracks = new Map();

  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) || "{}");
    if (saved.name) nameInput.value = saved.name;
    if (saved.size) subSize = saved.size;
    if (typeof saved.offset === "number") subOffsetSecs = saved.offset;
  } catch {}
  if (isHostParam && !nameInput.value) nameInput.value = "Host";

  function fmt(secs) {
    if (!Number.isFinite(secs) || secs < 0) secs = 0;
    const s = Math.floor(secs);
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const r = s % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
    return `${m}:${String(r).padStart(2, "0")}`;
  }

  function showToast(msg, ms = 2400) {
    toastEl.textContent = msg;
    toastEl.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.add("hidden"), ms);
  }

  function serverNow() {
    return Date.now() + clockOffsetMs;
  }

  function expectedPos() {
    if (!roomState.playing || roomState.waitingForBuffer) {
      return Math.max(0, roomState.anchorPos || 0);
    }
    const elapsed = Math.max(0, serverNow() - roomState.anchorServerMs) / 1000;
    return Math.max(0, (roomState.anchorPos || 0) + elapsed * (roomState.playbackRate || 1));
  }

  function pinSuffix() {
    return pin ? `?pin=${encodeURIComponent(pin)}` : "";
  }

  function isPersonal() {
    return sessionMode === "personal";
  }

  function updateDownloadLink() {
    if (!isPersonal()) {
      downloadMp4Link.classList.add("hidden");
      return;
    }
    downloadMp4Link.href = `/api/${token}/download${pinSuffix()}`;
    downloadMp4Link.classList.remove("hidden");
  }

  function updatePlayerSub() {
    const parts = [];
    if (info?.episodeLabel) parts.push(info.episodeLabel);
    parts.push(info?.displayLabel || info?.engineLabel || "");
    if (bufferedAheadSecs >= 4) {
      parts.push(`+${fmt(bufferedAheadSecs)} buffered`);
    }
    el("playerSub").textContent = parts.filter(Boolean).join(" · ");
  }

  function updateBufferBar() {
    const dur = video.duration || info?.durationSecs || 0;
    const t = video.currentTime || 0;
    let ahead = 0;
    let maxEnd = 0;
    if (video.buffered && video.buffered.length > 0) {
      for (let i = 0; i < video.buffered.length; i++) {
        const s = video.buffered.start(i);
        const e = video.buffered.end(i);
        if (e > maxEnd) maxEnd = e;
        if (t >= s - 1 && t <= e + 0.5) {
          ahead = Math.max(ahead, e - t);
        }
      }
    }
    bufferedAheadSecs = ahead;
    if (dur > 0) {
      scrubBuffered.style.width = `${Math.min(100, (maxEnd / dur) * 100)}%`;
    }
    updatePlayerSub();
  }

  function setControlsVisible() {
    stage.classList.remove("controlsHidden");
    clearTimeout(hideTimer);
    if (
      !video.paused &&
      ccSheet.classList.contains("hidden") &&
      viewersSheet.classList.contains("hidden") &&
      librarySheet.classList.contains("hidden") &&
      qualitySheet.classList.contains("hidden")
    ) {
      hideTimer = setTimeout(() => stage.classList.add("controlsHidden"), 3200);
    }
  }

  function applySessionModeUi() {
    const personal = isPersonal();
    brandMark.textContent = personal ? "ATRIUM · STREAM" : "ATRIUM · WATCH PARTY";
    nameField.classList.toggle("hidden", personal);
    syncPill.classList.toggle("hidden", personal);
    viewersBtn.classList.toggle("hidden", personal);
    emojiQuick.classList.toggle("hidden", personal);
    libraryBtn.classList.toggle("hidden", !personal);
    preloadBtn.classList.toggle("hidden", !personal || info?.mode !== "hls");
    preloadGateBtn.classList.toggle("hidden", !personal || info?.mode !== "hls");
    if (!personal) {
      nextEpBtn.classList.add("hidden");
      librarySheet.classList.add("hidden");
    }
    updateDownloadLink();
    joinBtn.textContent = personal ? "▶ Play Now" : "Join Watch Party";
  }

  function renderQualityList() {
    const options = [
      { id: "480p", label: "480p Smooth · 1.2 Mbps (best for cellular)" },
      { id: "720p", label: "720p Smooth · 2.2 Mbps (remote default)" },
      { id: "1080p", label: "1080p · 4.0 Mbps (strong Wi-Fi)" },
      { id: "original", label: "Original (LAN / fast fiber)" },
    ];
    qualityBtn.textContent = info?.quality === "original" ? "ORIG" : info?.quality || "720p";
    qualityList.innerHTML = "";
    for (const opt of options) {
      const btn = document.createElement("button");
      btn.className = `trackItem${info?.quality === opt.id ? " active" : ""}`;
      btn.textContent = opt.label;
      btn.onclick = () => void switchQuality(opt.id);
      qualityList.appendChild(btn);
    }
  }

  async function switchQuality(q) {
    qualitySheet.classList.add("hidden");
    if (!info || info.quality === q) return;
    showToast(`Switching to ${q}…`, 2500);
    try {
      const res = await fetch(`/api/${token}/quality${pinSuffix()}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ quality: q }),
      });
      if (!res.ok) {
        showToast("Only the host can change quality");
        return;
      }
      const next = await res.json();
      const pos = video.currentTime || 0;
      applyInfoMeta(next);
      attachMedia(next.mode, next.generation || 1, pos);
      if (isPersonal()) {
        video.addEventListener("loadedmetadata", () => {
          video.currentTime = pos;
          video.play().catch(() => {});
        }, { once: true });
      }
    } catch {
      showToast("Failed switching quality");
    }
  }

  async function preloadAhead(isGate = false) {
    if (!info || info.mode !== "hls") {
      showToast("Direct Play streams instantly");
      return;
    }
    if (preloadAbort) {
      preloadAbort.abort();
      preloadAbort = null;
      preloadLabel.textContent = "⬇ Preload";
      preloadGateBtn.textContent = "⬇ Preload 2 min";
      return;
    }
    pin = pinInput.value.trim() || pin;
    const ctrl = new AbortController();
    preloadAbort = ctrl;
    const targetSegs = 30; // 30 * 4s = 120s (2 min)
    const curSec = isGate ? 0 : video.currentTime || 0;
    const startSeg = Math.max(0, Math.floor(curSec / 4));
    const gen = info.generation || 1;
    const q = pinSuffix();

    const setStatus = (txt) => {
      preloadLabel.textContent = txt;
      if (isGate) {
        preloadGateStatus.textContent = txt;
        preloadGateStatus.classList.remove("hidden");
        preloadGateBtn.textContent = "Cancel Preload";
      }
    };

    try {
      setStatus("Preloading 0s / 2:00…");
      await fetch(`/api/${token}/prewarm${q}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ startSecs: startSeg * 4, segments: targetSegs }),
        signal: ctrl.signal,
      });

      let done = 0;
      const batch = 3;
      for (let i = 0; i < targetSegs; i += batch) {
        if (ctrl.signal.aborted) break;
        const tasks = [];
        for (let k = i; k < Math.min(targetSegs, i + batch); k++) {
          const segName = `seg_${String(startSeg + k).padStart(5, "0")}.ts`;
          tasks.push(
            fetch(`/api/${token}/hls/${gen}/${segName}${q}`, { signal: ctrl.signal })
              .then((r) => (r.ok ? r.arrayBuffer() : null))
              .then(() => {
                done += 1;
                const secs = done * 4;
                setStatus(`Preloading ${fmt(secs)} / 2:00…`);
              }),
          );
        }
        await Promise.all(tasks);
      }
      if (!ctrl.signal.aborted) {
        setStatus(`✓ ${fmt(done * 4)} Ready`);
        if (isGate) preloadGateBtn.textContent = "✓ 2 min Preloaded";
        showToast(`Preloaded ${fmt(done * 4)} ahead!`);
      }
    } catch (e) {
      if (e?.name !== "AbortError") {
        setStatus("Preload interrupted");
      }
    } finally {
      preloadAbort = null;
    }
  }

  function applyInfoMeta(data) {
    info = data;
    sessionMode = data.sessionMode || "personal";
    hostOnlyControl = !!data.hostOnlyControl;
    waitForBuffer = !!data.waitForBuffer;
    if (data.state) roomState = data.state;

    document.title = `${data.title}${data.episodeLabel ? " · " + data.episodeLabel : ""} · Atrium`;
    joinTitle.textContent = data.title;
    if (data.episodeLabel) {
      joinEpisode.textContent = data.episodeLabel;
      joinEpisode.classList.remove("hidden");
    } else {
      joinEpisode.classList.add("hidden");
    }
    el("playerTitle").textContent = data.title;
    updatePlayerSub();

    const metaParts = [];
    if (data.year) metaParts.push(data.year);
    if (data.durationSecs > 0) metaParts.push(fmt(data.durationSecs));
    if (data.displayLabel) metaParts.push(data.displayLabel);
    joinMeta.textContent = metaParts.join(" · ");

    if (data.hasPoster) {
      backdrop.style.backgroundImage = `url(/api/${token}/poster?t=${data.generation || 1})`;
    }
    pinField.classList.toggle("hidden", !data.requiresPin);
    if (data.skippedBitmapSubs > 0) {
      ccNotice.textContent = `${data.skippedBitmapSubs} image-based subtitle track(s) (PGS/DVD) cannot render in browsers. Add an .srt/.ass sidecar or generate offline AI captions in Atrium.`;
      ccNotice.classList.remove("hidden");
    } else {
      ccNotice.classList.add("hidden");
    }
    if (isPersonal()) {
      joinHint.textContent = data.subtitles?.length
        ? `${data.subtitles.length} caption track(s) ready · Preload 2 min for smooth cellular playback.`
        : "No subtitles yet · You can generate offline AI captions in Atrium.";
    } else {
      const count = data.peersCount || 0;
      joinHint.textContent = count > 0
        ? `${count} watching now · Syncs automatically.`
        : "Start watching together · Syncs automatically across devices.";
    }
    applySessionModeUi();
    renderQualityList();
    renderTrackList();
  }

  function parseVttTime(str) {
    const clean = str.trim().replace(",", ".");
    const parts = clean.split(":").map(Number);
    if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
    if (parts.length === 2) return parts[0] * 60 + parts[1];
    return NaN;
  }

  function parseVtt(text) {
    const cues = [];
    const blocks = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split(/\n\n+/);
    for (const block of blocks) {
      const lines = block.split("\n").filter((l) => l.trim() !== "");
      const idx = lines.findIndex((l) => l.includes("-->"));
      if (idx === -1) continue;
      const [sRaw, eRaw] = lines[idx].split("-->");
      const start = parseVttTime(sRaw.split(/\s+/)[0]);
      const end = parseVttTime(eRaw.trim().split(/\s+/)[0]);
      if (!Number.isFinite(start) || !Number.isFinite(end)) continue;
      const rawText = lines
        .slice(idx + 1)
        .join("\n")
        .replace(/<[^>]+>/g, "")
        .trim();
      if (rawText) cues.push({ start, end, text: rawText });
    }
    return cues;
  }

  function saveCcPrefs() {
    try {
      localStorage.setItem(
        storageKey,
        JSON.stringify({ name: nameInput.value.trim(), size: subSize, offset: subOffsetSecs }),
      );
    } catch {}
  }

  function applySubSize() {
    captionOverlay.className = `captionOverlay size-${subSize}`;
    for (const btn of el("sizeRow").querySelectorAll("button")) {
      btn.classList.toggle("active", btn.dataset.size === subSize);
    }
    saveCcPrefs();
  }

  function updateOffsetUi() {
    const sign = subOffsetSecs > 0 ? "+" : "";
    offReset.textContent = `${sign}${subOffsetSecs.toFixed(1)}s`;
    saveCcPrefs();
  }

  function syncNativeTrackModes() {
    for (const [id, tr] of nativeTracks.entries()) {
      if (!tr.track) continue;
      tr.track.mode = inIosNativeFs && id === selectedSubId ? "showing" : "disabled";
    }
  }

  async function selectSubtitle(subId) {
    selectedSubId = subId || "";
    captionText.textContent = "";
    renderTrackList();
    syncNativeTrackModes();
    if (!selectedSubId) return;
    if (!cueCache.has(selectedSubId)) {
      try {
        const res = await fetch(`/api/${token}/subtitles/${encodeURIComponent(selectedSubId)}.vtt${pinSuffix()}`);
        if (res.ok) {
          const text = await res.text();
          cueCache.set(selectedSubId, parseVtt(text));
        } else {
          showToast("Subtitle unavailable");
        }
      } catch {
        showToast("Failed loading subtitle");
      }
    }
  }

  function renderTrackList() {
    trackList.innerHTML = "";
    const offBtn = document.createElement("button");
    offBtn.className = `trackItem${selectedSubId === "" ? " active" : ""}`;
    offBtn.textContent = "Off";
    offBtn.onclick = () => selectSubtitle("");
    trackList.appendChild(offBtn);

    for (const s of info?.subtitles || []) {
      const btn = document.createElement("button");
      btn.className = `trackItem${selectedSubId === s.id ? " active" : ""}`;
      btn.textContent = s.label;
      btn.onclick = () => selectSubtitle(s.id);
      trackList.appendChild(btn);
    }
  }

  function setupNativeTracks() {
    for (const tr of nativeTracks.values()) tr.remove();
    nativeTracks.clear();
    for (const s of info?.subtitles || []) {
      const tr = document.createElement("track");
      tr.kind = "subtitles";
      tr.label = s.label;
      tr.srclang = s.lang || "und";
      tr.src = `/api/${token}/subtitles/${encodeURIComponent(s.id)}.vtt${pinSuffix()}`;
      if (s.isDefault) tr.default = true;
      video.appendChild(tr);
      nativeTracks.set(s.id, tr);
    }
    syncNativeTrackModes();
  }

  function updateCaptionFrame() {
    if (inIosNativeFs || !selectedSubId) {
      captionText.textContent = "";
      return;
    }
    const cues = cueCache.get(selectedSubId);
    if (!cues || !cues.length) {
      captionText.textContent = "";
      return;
    }
    const t = video.currentTime - subOffsetSecs;
    const active = [];
    for (let i = 0; i < cues.length; i++) {
      const c = cues[i];
      if (t >= c.start && t <= c.end) active.push(c.text);
      else if (c.start > t + 1) break;
    }
    const next = active.join("\n");
    if (captionText.textContent !== next) captionText.textContent = next;
  }

  function attachMedia(mode, generation, startPos = 0) {
    if (hls) {
      hls.destroy();
      hls = null;
    }
    cueCache.clear();
    const q = pinSuffix();
    if (mode === "direct") {
      video.src = `/api/${token}/stream/direct${q}`;
    } else {
      const m3u8 = `/api/${token}/hls/${generation}/index.m3u8${q}`;
      // Required for iOS 17.1+ ManagedMediaSource support inside Safari.
      if (window.ManagedMediaSource && !window.MediaSource) {
        video.disableRemotePlayback = true;
      }
      if (window.Hls && window.Hls.isSupported()) {
        hls = new window.Hls({
          lowLatencyMode: false,
          maxBufferLength: 120,
          maxMaxBufferLength: 300,
          backBufferLength: 30,
          startFragPrefetch: true,
          maxBufferSize: 120 * 1000 * 1000,
          startPosition: startPos > 1 ? startPos : -1,
          startLevel: -1,
        });
        hls.loadSource(m3u8);
        hls.attachMedia(video);
      } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
        video.src = m3u8;
      } else {
        video.src = m3u8;
      }
    }
    setupNativeTracks();
  }

  function updateSyncBadge(driftMs, status) {
    if (isPersonal()) return;
    syncDot.className = "dot";
    if (roomState.waitingForBuffer) {
      syncText.textContent = "Buffering…";
      return;
    }
    if (status === "ok") {
      syncDot.classList.add("ok");
      syncText.textContent = `Synced · ${currentRtt}ms`;
    } else if (status === "adjust") {
      syncText.textContent = `Syncing · ${driftMs > 0 ? "+" : ""}${Math.round(driftMs)}ms`;
    } else if (status === "offline") {
      syncDot.classList.add("bad");
      syncText.textContent = "Reconnecting…";
    }
  }

  function reconcilePlayback(forceSeek = false) {
    if (video.readyState < 1) return;
    if (isPersonal()) {
      waitOverlay.classList.add("hidden");
      return;
    }
    const target = expectedPos();
    const shouldPlay = roomState.playing && !roomState.waitingForBuffer;

    if (roomState.waitingForBuffer) {
      waitOverlay.classList.remove("hidden");
      const names = (roomState.bufferingPeers || []).join(", ");
      waitLabel.textContent = names ? `Waiting for ${names}…` : "Waiting for viewers to buffer…";
    } else {
      waitOverlay.classList.add("hidden");
    }

    if (shouldPlay && video.paused) {
      video.play().catch(() => {});
    } else if (!shouldPlay && !video.paused) {
      video.pause();
    }

    const driftSecs = target - video.currentTime;
    const driftMs = driftSecs * 1000;
    const now = Date.now();

    if (forceSeek || (Math.abs(driftSecs) > 1.2 && now - lastHardSeekAt > 1500)) {
      if (Math.abs(driftSecs) > 0.25) {
        video.currentTime = Math.min(Math.max(0, target), video.duration || target);
        lastHardSeekAt = now;
      }
      video.playbackRate = 1.0;
      updateSyncBadge(0, "ok");
    } else if (shouldPlay && Math.abs(driftMs) > 80) {
      const rate = Math.max(0.94, Math.min(1.06, 1 + driftSecs * 0.14));
      video.playbackRate = rate;
      updateSyncBadge(driftMs, "adjust");
    } else {
      if (video.playbackRate !== 1.0) video.playbackRate = 1.0;
      updateSyncBadge(driftMs, "ok");
    }

    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({
        type: "report",
        rttMs: Math.round(currentRtt),
        driftMs: Math.round(driftMs),
      }));
    }
  }

  function renderPeers(peers) {
    viewerCount.textContent = String(peers.length);
    viewersList.innerHTML = "";
    for (const p of peers) {
      const row = document.createElement("div");
      row.className = "peerRow";
      const left = document.createElement("div");
      left.textContent = `${p.name}${p.isHost ? " · Host" : ""}${p.id === myPeerId ? " (You)" : ""}`;
      const right = document.createElement("div");
      right.className = "peerMeta mono";
      right.textContent = p.buffering ? "buffering" : `${p.rttMs}ms`;
      row.appendChild(left);
      row.appendChild(right);
      viewersList.appendChild(row);
    }
  }

  async function loadLibrary() {
    if (!isPersonal()) return;
    try {
      const res = await fetch(`/api/${token}/library${pinSuffix()}`);
      if (!res.ok) return;
      const data = await res.json();
      libraryItems = data.items || [];
      renderLibrary();
    } catch {}
  }

  function renderLibrary() {
    const q = (librarySearch.value || "").trim().toLowerCase();
    const currentTitle = info?.title || "";
    const curItem = libraryItems.find((x) => x.isCurrent);

    const sameSeries = curItem?.mediaType === "tv"
      ? libraryItems
          .filter((x) => x.mediaType === "tv" && x.title === currentTitle)
          .sort((a, b) => (a.season || 0) - (b.season || 0) || (a.episode || 0) - (b.episode || 0))
      : [];

    nextEpisodeItem = null;
    if (sameSeries.length > 0) {
      const idx = sameSeries.findIndex((x) => x.isCurrent);
      if (idx >= 0 && idx + 1 < sameSeries.length) {
        nextEpisodeItem = sameSeries[idx + 1];
      }
      seriesLabel.textContent = `${currentTitle} · Episodes`;
      seriesList.innerHTML = "";
      for (const ep of sameSeries) {
        const btn = document.createElement("button");
        btn.className = `trackItem${ep.isCurrent ? " active" : ""}`;
        btn.textContent = ep.episodeLabel || ep.title;
        btn.onclick = () => void selectMedia(ep.id);
        seriesList.appendChild(btn);
      }
      seriesSection.classList.remove("hidden");
    } else {
      seriesSection.classList.add("hidden");
    }
    nextEpBtn.classList.toggle("hidden", !isPersonal() || !nextEpisodeItem);

    allLibraryList.innerHTML = "";
    const filtered = libraryItems.filter((item) => {
      if (!q) return true;
      return `${item.title} ${item.episodeLabel || ""} ${item.year || ""}`
        .toLowerCase()
        .includes(q);
    });
    for (const item of filtered) {
      const btn = document.createElement("button");
      btn.className = `trackItem${item.isCurrent ? " active" : ""}`;
      btn.textContent = item.episodeLabel
        ? `${item.title} · ${item.episodeLabel}`
        : item.year
          ? `${item.title} (${item.year})`
          : item.title;
      btn.onclick = () => void selectMedia(item.id);
      allLibraryList.appendChild(btn);
    }
  }

  async function selectMedia(movieId) {
    librarySheet.classList.add("hidden");
    showToast("Switching video…", 2000);
    try {
      const res = await fetch(`/api/${token}/select${pinSuffix()}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ movieId }),
      });
      if (!res.ok) {
        showToast("Could not switch video");
        return;
      }
      const next = await res.json();
      await reloadMediaTarget(next, true);
    } catch {
      showToast("Failed switching video");
    }
  }

  async function reloadMediaTarget(nextInfo, autoPlay) {
    if (preloadAbort) {
      preloadAbort.abort();
      preloadAbort = null;
    }
    preloadLabel.textContent = "⬇ Preload";
    applyInfoMeta(nextInfo);
    attachMedia(nextInfo.mode, nextInfo.generation || 1, 0);
    if (nextInfo.defaultSubtitleId) {
      void selectSubtitle(nextInfo.defaultSubtitleId);
    } else {
      void selectSubtitle("");
    }
    if (autoPlay) {
      video.play().catch(() => {});
    }
    void loadLibrary();
    setControlsVisible();
  }

  function spawnReaction(emoji) {
    const span = document.createElement("span");
    span.className = "floatEmoji";
    span.textContent = emoji;
    span.style.left = `${16 + Math.random() * 68}%`;
    el("reactionsLayer").appendChild(span);
    setTimeout(() => span.remove(), 2500);
  }

  function sendControl(action, pos) {
    if (isPersonal()) {
      if (action === "play") video.play().catch(() => {});
      else if (action === "pause") video.pause();
      else if (action === "seek" && Number.isFinite(pos)) {
        video.currentTime = Math.max(0, Math.min(pos, video.duration || pos));
      }
      return;
    }
    if (hostOnlyControl && !isHost) {
      showToast("Only the host can control playback");
      return;
    }
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    lastControlSentAt = Date.now();
    ws.send(JSON.stringify({ type: "control", action, pos }));
  }

  function connectWs() {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    ws = new WebSocket(`${proto}//${location.host}/ws/${token}`);

    ws.onopen = () => {
      ws.send(JSON.stringify({
        type: "join",
        name: isPersonal() ? "My Device" : nameInput.value.trim(),
        pin,
        isHost: isHostParam || isPersonal(),
      }));
      sendPing();
    };

    ws.onmessage = (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; }

      if (msg.type === "error") {
        if (msg.code === "BAD_PIN") {
          joinError.textContent = "Incorrect PIN. Please try again.";
          joinError.classList.remove("hidden");
          stage.classList.add("hidden");
          joinGate.classList.remove("hidden");
        } else {
          showToast(msg.message || "Action blocked");
        }
        return;
      }

      if (msg.type === "kicked") {
        showToast("Removed from watch room by host", 5000);
        ws.close();
        return;
      }

      if (msg.type === "pong") {
        const now = Date.now();
        const rtt = Math.max(0, now - msg.clientSendMs);
        currentRtt = rtt;
        if (rtt <= bestRtt + 20) {
          bestRtt = Math.min(bestRtt, rtt);
          clockOffsetMs = msg.serverNowMs + rtt / 2 - now;
        }
        return;
      }

      if (msg.type === "welcome") {
        myPeerId = msg.peerId;
        isHost = !!msg.isHost;
        sessionMode = msg.sessionMode || sessionMode;
        hostOnlyControl = !!msg.hostOnlyControl;
        waitForBuffer = !!msg.waitForBuffer;
        roomState = msg.state;
        clockOffsetMs = msg.serverNowMs - Date.now();
        applySessionModeUi();
        renderPeers(msg.peers || []);
        joinGate.classList.add("hidden");
        stage.classList.remove("hidden");

        const startPos = isPersonal() ? 0 : expectedPos();
        attachMedia(info.mode, info.generation || 1, startPos);
        if (info.defaultSubtitleId) {
          void selectSubtitle(info.defaultSubtitleId);
        }
        if (isPersonal()) {
          void loadLibrary();
          video.play().catch(() => {});
        } else {
          if (!roomState.playing && (roomState.anchorPos || 0) < 1.0 && !hostOnlyControl) {
            sendControl("play", 0);
          } else {
            setTimeout(() => reconcilePlayback(true), 350);
          }
        }
        setControlsVisible();
        return;
      }

      if (msg.type === "state") {
        roomState = msg.state;
        if (!isPersonal()) {
          if (msg.actor && msg.reason !== "buffer" && msg.reason !== "buffer-timeout" && Date.now() - lastControlSentAt > 600) {
            const verb = msg.reason === "play" ? "resumed" : msg.reason === "pause" ? "paused" : "seeked";
            showToast(`${msg.actor} ${verb}`);
          }
          reconcilePlayback(msg.reason === "seek" || msg.reason === "play" || msg.reason === "pause");
        }
        return;
      }

      if (msg.type === "options") {
        sessionMode = msg.sessionMode || sessionMode;
        hostOnlyControl = !!msg.hostOnlyControl;
        waitForBuffer = !!msg.waitForBuffer;
        roomState = msg.state;
        applySessionModeUi();
        if (isPersonal()) void loadLibrary();
        reconcilePlayback(false);
        return;
      }

      if (msg.type === "streamChanged") {
        info.mode = msg.mode;
        info.quality = msg.quality;
        info.generation = msg.generation;
        roomState = msg.state;
        const pos = isPersonal() ? video.currentTime : expectedPos();
        showToast(`Quality switched to ${msg.quality}`);
        renderQualityList();
        attachMedia(info.mode, info.generation, pos);
        if (isPersonal()) {
          video.addEventListener("loadedmetadata", () => {
            video.currentTime = pos;
            video.play().catch(() => {});
          }, { once: true });
        } else {
          setTimeout(() => reconcilePlayback(true), 500);
        }
        return;
      }

      if (msg.type === "mediaChanged") {
        fetch(`/api/${token}/info`)
          .then((r) => (r.ok ? r.json() : null))
          .then((next) => {
            if (next) void reloadMediaTarget(next, isPersonal() || roomState.playing);
          })
          .catch(() => {});
        return;
      }

      if (msg.type === "peers") {
        renderPeers(msg.peers || []);
        return;
      }

      if (msg.type === "react" && !isPersonal()) {
        spawnReaction(msg.emoji);
      }
    };

    ws.onclose = () => {
      updateSyncBadge(0, "offline");
    };
  }

  function sendPing() {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "ping", clientSendMs: Date.now() }));
    }
  }

  // Video & UI events
  video.addEventListener("loadedmetadata", () => {
    if (!isPersonal()) {
      reconcilePlayback(true);
    }
    updateBufferBar();
  });

  video.addEventListener("progress", updateBufferBar);

  video.addEventListener("timeupdate", () => {
    const dur = video.duration || info?.durationSecs || 0;
    if (!isScrubbing && dur > 0) {
      seekBar.max = String(dur);
      seekBar.value = String(video.currentTime);
      curTime.textContent = fmt(video.currentTime);
      durTime.textContent = fmt(dur);
    }
    updateBufferBar();
    updateCaptionFrame();
  });

  video.addEventListener("play", () => {
    playBtn.textContent = "❚❚";
    setControlsVisible();
  });
  video.addEventListener("pause", () => {
    playBtn.textContent = "▶";
    setControlsVisible();
  });

  video.addEventListener("waiting", () => {
    if (!isPersonal() && ws && ws.readyState === WebSocket.OPEN && roomState.playing) {
      ws.send(JSON.stringify({ type: "buffering", buffering: true }));
    }
  });
  video.addEventListener("playing", () => {
    if (!isPersonal() && ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "buffering", buffering: false }));
    }
  });
  video.addEventListener("canplay", () => {
    if (!isPersonal() && ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "buffering", buffering: false }));
    }
  });

  // iOS Safari native fullscreen caption handoff
  video.addEventListener("webkitbeginfullscreen", () => {
    inIosNativeFs = true;
    syncNativeTrackModes();
  });
  video.addEventListener("webkitendfullscreen", () => {
    inIosNativeFs = false;
    syncNativeTrackModes();
  });

  playBtn.onclick = () => {
    if (isPersonal()) {
      if (video.paused) video.play().catch(() => {});
      else video.pause();
    } else if (roomState.playing) {
      sendControl("pause", video.currentTime);
    } else {
      sendControl("play", video.currentTime);
    }
    setControlsVisible();
  };
  el("back10Btn").onclick = () => sendControl("seek", Math.max(0, video.currentTime - 10));
  el("fwd10Btn").onclick = () => sendControl("seek", video.currentTime + 10);
  muteBtn.onclick = () => {
    video.muted = !video.muted;
    muteBtn.textContent = video.muted ? "🔇" : "🔊";
  };

  seekBar.addEventListener("input", () => {
    isScrubbing = true;
    curTime.textContent = fmt(Number(seekBar.value));
  });
  seekBar.addEventListener("change", () => {
    const t = Number(seekBar.value);
    isScrubbing = false;
    sendControl("seek", t);
  });

  el("syncPill").onclick = () => {
    sendPing();
    reconcilePlayback(true);
    showToast("Re-synced with room");
  };

  preloadBtn.onclick = () => void preloadAhead(false);
  preloadGateBtn.onclick = () => void preloadAhead(true);

  nextEpBtn.onclick = () => {
    if (nextEpisodeItem) void selectMedia(nextEpisodeItem.id);
  };
  libraryBtn.onclick = () => {
    ccSheet.classList.add("hidden");
    viewersSheet.classList.add("hidden");
    qualitySheet.classList.add("hidden");
    librarySheet.classList.toggle("hidden");
    if (!librarySheet.classList.contains("hidden")) void loadLibrary();
    setControlsVisible();
  };
  el("libraryClose").onclick = () => librarySheet.classList.add("hidden");
  librarySearch.addEventListener("input", renderLibrary);

  qualityBtn.onclick = () => {
    ccSheet.classList.add("hidden");
    viewersSheet.classList.add("hidden");
    librarySheet.classList.add("hidden");
    qualitySheet.classList.toggle("hidden");
    setControlsVisible();
  };
  el("qualityClose").onclick = () => qualitySheet.classList.add("hidden");

  el("ccBtn").onclick = () => {
    viewersSheet.classList.add("hidden");
    librarySheet.classList.add("hidden");
    qualitySheet.classList.add("hidden");
    ccSheet.classList.toggle("hidden");
    setControlsVisible();
  };
  el("ccClose").onclick = () => ccSheet.classList.add("hidden");
  viewersBtn.onclick = () => {
    ccSheet.classList.add("hidden");
    librarySheet.classList.add("hidden");
    qualitySheet.classList.add("hidden");
    viewersSheet.classList.toggle("hidden");
    setControlsVisible();
  };
  el("viewersClose").onclick = () => viewersSheet.classList.add("hidden");

  for (const btn of el("sizeRow").querySelectorAll("button")) {
    btn.onclick = () => {
      subSize = btn.dataset.size;
      applySubSize();
    };
  }
  el("offMinus5").onclick = () => { subOffsetSecs = +(subOffsetSecs - 0.5).toFixed(1); updateOffsetUi(); };
  el("offMinus1").onclick = () => { subOffsetSecs = +(subOffsetSecs - 0.1).toFixed(1); updateOffsetUi(); };
  offReset.onclick = () => { subOffsetSecs = 0; updateOffsetUi(); };
  el("offPlus1").onclick = () => { subOffsetSecs = +(subOffsetSecs + 0.1).toFixed(1); updateOffsetUi(); };
  el("offPlus5").onclick = () => { subOffsetSecs = +(subOffsetSecs + 0.5).toFixed(1); updateOffsetUi(); };

  for (const btn of el("emojiQuick").querySelectorAll("button")) {
    btn.onclick = () => {
      if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "react", emoji: btn.dataset.emoji }));
      }
    };
  }

  el("fsBtn").onclick = () => {
    if (document.fullscreenElement) {
      void document.exitFullscreen();
    } else if (stage.requestFullscreen) {
      void stage.requestFullscreen();
    } else if (video.webkitEnterFullscreen) {
      video.webkitEnterFullscreen();
    }
  };

  stage.addEventListener("pointermove", setControlsVisible);
  stage.addEventListener("click", (e) => {
    if (e.target === video) {
      if (stage.classList.contains("controlsHidden")) setControlsVisible();
      else if (isPersonal()) {
        if (video.paused) video.play().catch(() => {});
        else video.pause();
      } else if (roomState.playing) sendControl("pause", video.currentTime);
      else sendControl("play", video.currentTime);
    }
  });

  setInterval(sendPing, 12000);
  setInterval(() => {
    if (!joinGate.classList.contains("hidden") || isPersonal()) return;
    reconcilePlayback(false);
  }, 500);
  setInterval(updateCaptionFrame, 120);

  joinBtn.onclick = () => {
    pin = pinInput.value.trim();
    joinError.classList.add("hidden");
    saveCcPrefs();
    video.muted = false;
    connectWs();
  };

  // Boot: load room info
  fetch(`/api/${token}/info`)
    .then((r) => {
      if (!r.ok) throw new Error("Stream ended or link expired.");
      return r.json();
    })
    .then((data) => {
      applyInfoMeta(data);
      applySubSize();
      updateOffsetUi();
      joinBtn.disabled = false;
      preloadGateBtn.disabled = false;
    })
    .catch((err) => {
      joinTitle.textContent = "Unavailable";
      joinError.textContent = err.message;
      joinError.classList.remove("hidden");
    });
})();
