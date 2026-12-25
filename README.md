# Atrium

> **Apple built it for work. We disagree.**

A calm, minimalist living-room console hub for Apple Silicon Macs — bringing together CrossOver Steam games, native macOS games, retro emulators, local movies, streaming services, and Spotify under one obsidian frosted-glass roof.

Atrium is a lightweight **visual shell and orchestrator** built on Tauri v2, React 19, and Rust. It never re-implements Wine, video decoders, or DRM browsers — it launches the best native engines cleanly (`CrossOver.app`, macOS `.app` bundles, Safari Web Apps, `IINA`, `Spotify`, and retro emulators).

---

## First-Time Open (Unsigned App)

Atrium is currently distributed as an **unsigned indie build** (no paid Apple Developer notarization). Follow these two quick steps on first install:

1. Open the downloaded `.dmg` and drag **Atrium.app** into **`/Applications`**.
2. If macOS says *"Atrium is damaged and can't be opened"* (normal for unsigned apps), open **Terminal** and run:
   ```bash
   xattr -cr /Applications/Atrium.app
   ```
   Then launch Atrium normally from Applications or Spotlight.

---

## Features (v1.1)

- **Click-to-Select Card UX:** Clicking a card with mouse/trackpad on `Home` or `Media` selects it into the Hero preview without accidentally launching; press Hero **`Play` / `Launch` / `Resume`** to launch (on `Games`, clicking opens the detail drawer with an explicit **`Play`** button). Keyboard `Enter` and controller `A` launch immediately.
- **Games Hub:** CrossOver Steam bottles (with external SSD `dosdevices` resolution), native macOS Steam & `.app` games, and retro emulator ROMs (`Dolphin`, `PCSX2`, `PPSSPP`, `Ryujinx`, `RetroArch`, and custom presets).
- **Per-Game Resolution & Retina Mode:** Preset/custom resolution (with **display-aware Recommended resolution**), display mode (`Fullscreen` / `Borderless` / `Windowed`), extra launch args, automatic Unreal Engine `GameUserSettings.ini` patching (fixes Hogwarts Legacy & UE4/UE5 resolution locks), and bottle-level **High Resolution Mode (Retina)** toggle.
- **System Optimizations:** Dedicated Game Space (auto-promotes windowed games into their own macOS fullscreen Space and returns to Atrium on exit), zero-polling sleep when unfocused/gaming, Low Power Mode detection warning, 1-click **`Close Work Apps & Launch`** on high memory pressure, and **`Settings → Storage & Cache`** safe cleanup tool.
- **Live State Engine & Smart Guards:**
  - Live Steam download/update progress bars (`Downloading`, `Installing`, `Update Paused`, `Update Required`) via lightweight `appmanifest_*.acf` polling.
  - Zero-API-key Steam playtime & `LastPlayed` sync directly from local `loginusers.vdf` and `localconfig.vdf`.
  - Family Sharing / blocking-dialog launch guard, single-active-game switch confirmation, native launcher-handoff tracking (`Roblox` → `RobloxPlayer`, `Minecraft`), emulator fast-crash recovery, and offline network awareness.
- **3-Tier Compatibility & 1-Click Smart Setup:**
  - Hardware profiler (Apple Silicon chip, GPU tier, unified memory, fanless vs active cooling).
  - Pure-Rust binary sniffer (PE32/PE32+ DX9/10/11/12/DLSS/anti-cheat detection + Mach-O `arm64` / `Universal` / `x86_64` Rosetta 2 / `32-bit` detection).
  - Curated recipes, cached Steam/AreWeAntiCheatYet/PCGamingWiki intelligence, 1-click **Apply for This Game** (`per_game` override default) or **Apply to entire Bottle**, and personal **`On This Mac`** verdicts.
- **Media & Living Room:**
  - Local movies powered by `IINA` with instant Continue Watching refresh, partial download filtering, **zero-API-key movie posters** (local sidecars → TMDB if key saved → Apple iTunes → QuickLook), **embedded MKV subtitle track detection**, **zero-key Auto-Find Subtitles** (`Wyzie Subs` + `Stremio OpenSubtitles v3`, prioritizing `zh-TW → zh-CN → en`), and **Import Subtitle (`.srt` / `.ass` / `.vtt`)**.
  - Streaming tiles (`YouTube TV` isolated WebKit window, `Netflix` / `Disney+` via Safari Web Apps, custom HTTPS services) + auto-pause Spotify for video playback.
  - **Console Mode** (prevents sleep, gently hides/gracefully quits configured work apps with 1-click restore), **Ambient Mode**, CoreAudio output switcher, and Bluetooth controller battery status.
- **First-Run Setup Assistant:** Minimalist 4-step welcome guide with automatic environment detection and zero dead ends. Replay anytime via **Settings → Replay Welcome Guide**.

---

## Controls

| Shortcut / Input | Action |
| --- | --- |
| `⌘K` | Quick Search & Launch |
| `⌘M` | Spotify Mini-Player |
| `⌘.` | Control Center & Console Mode |
| `⌘⇧I` | Enter Ambient Mode |
| Arrow keys / `Enter` / `Esc` | Navigate grid, launch, back/home |
| Bluetooth Controller | D-pad/stick move, `A` launch, `B` back, `X` details, `Y` search, `L1`/`R1` tabs, `Start` settings |

---

## Privacy & Local Storage

- **No accounts or telemetry:** Atrium sends zero analytics and requires no Steam Web API key.
- **Optional API keys** (`SteamGridDB`, `TMDB`, `OpenSubtitles`) are stored exclusively in your **macOS Keychain**.
- **Sanitized Diagnostics:** **Settings → Copy Diagnostic Info** redacts home usernames and never outputs API key values.
- **Safe `cxbottle.conf` editing:** Per-game overrides never touch `cxbottle.conf`; bottle-level writes create `cxbottle.conf.bak`, write atomically, and refuse edits while a bottle is running.

---

## Development & Building

Requirements: Apple Silicon Mac, Xcode Command Line Tools, Rust stable, Node.js 24+.

```bash
npm ci
npm run tauri dev
```

Preview with the built-in Dev Mock Library (no real apps or bottles touched):

```bash
VITE_MOCK_LIBRARY=1 npm run tauri dev
```

Run tests, typecheck, and build an unsigned Apple Silicon `.app` + `.dmg`:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
npm run build
npm run tauri build -- --target aarch64-apple-darwin
```

Optional: enable the lightweight read-only GitHub Release update check by setting `ATRIUM_GITHUB_REPO="owner/repo"` at build time (or updating `DEFAULT_GITHUB_REPO` in `src-tauri/src/system/updater.rs`).
