# Atrium v1.5.0 — Release Notes

**Atrium v1.5.0** brings on-demand **Personal Media Streaming & Watch Together**, **Phone Preload & Anti-Lag Remote Streaming**, **Offline AI Captions (`whisper.cpp`)**, and **Movie Folders / Custom Groups** to macOS Apple Silicon.

> *Your Mac, in living-room mode — and now streaming to your phone and friends with zero extra apps.*

---

## First-Time Open (Unsigned App)

1. Open the `.dmg` and drag **Atrium.app** into **`/Applications`**.
2. If macOS says *"Atrium is damaged and can't be opened"*, run:
   ```bash
   xattr -cr /Applications/Atrium.app
   ```
3. Launch Atrium normally.

---

## What's New in v1.5.0

- **Personal Media Streaming & Watch Together (On-Demand Server):**
  - **Two Clean Modes:** Switch seamlessly between **Stream to Device** (zero-friction solo phone viewing with instant **Play Now** and in-player **Episodes / Library** browsing) and **Watch Party** (synced room with NTP clock calibration, 3-zone smooth `playbackRate` catch-up, emoji reactions, viewer roster, and optional PIN protection).
  - **Bidirectional IINA Sync:** Host on your living-room TV in IINA while friends follow pauses, resumes, and seeks automatically in any browser.
  - **Free Remote HTTPS Sharing:** Built-in Cloudflare Quick Tunnel (`cloudflared`) support (with one-click free installer) plus automatic Tailscale detection and crisp inline SVG QR codes.
  - **Zero Idle Footprint:** Server, `ffmpeg`, `cloudflared`, and `caffeinate` only spin up while streaming and clean up automatically when stopped or on exit.

- **Anti-Lag Remote Bitrates, Phone Preload & Offline MP4 Download:**
  - **Tuned Cellular Presets:** Adds **`480p Smooth` (1.2 Mbps)**, tunes **`720p Smooth` (2.2 Mbps — new Remote HTTPS default)** and **`1080p` (4.0 Mbps)**, and keeps **`Original` Direct Play** for LAN.
  - **Deep Browser Buffering (`ManagedMediaSource`):** Uses `hls.js` on iOS 17.1+ Safari, Android, and desktop with 2–5 minute buffering and a visual grey buffered bar inside the scrubber.
  - **Preload 2 Min Ahead:** Pre-warm and cache the next 2 minutes of HLS segments right on your phone before or during playback, plus an in-player quality switcher and **`Download MP4 (Offline)`** in Personal mode.

- **Offline Local AI Captions (`whisper.cpp`, Zero API):**
  - Generate `.auto.srt` subtitles 100% locally on Apple Silicon Metal GPU (auto-detect, English, Chinese, Japanese, Korean) using `large-v3-turbo` or `small` models — no API keys or cloud uploads required.
  - Full dual-mode caption rendering in the web player (custom overlay with font size & timing offset inline + automatic native `<track>` handoff in iOS Safari fullscreen), plus automatic UTF-8 / Big5 / GB18030 / UTF-16 decoding.

- **Movie Folders, TV Episodes & Custom Groups:**
  - Browse local movies and TV series by folder or custom group with episode badges (`S01E01`), inherited folder artwork, and refined Liquid-Obsidian movie details UI.
  - Refactored Rust `SyncHub` locking (eliminates WebSocket join deadlock) and fixed HLS segment PIN authorization.

---

## Carried Forward from v1.4.x

- Liquid-Obsidian visual redesign, pure-black kinetic vector Onboarding, Console Mode auto-fullscreen, Media Pause Overlay, In-Game Quick Overlay (`⌘⇧G`), CrossOver/Steam/Emulator management, and zero-key artwork/subtitle discovery.
