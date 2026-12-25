# Atrium v1.0.0 — Release Notes

Welcome to **Atrium v1.0.0**, a calm living-room console hub for Apple Silicon Macs.

> *Apple built it for work. We disagree.*

---

## First-Time Open (Unsigned App)

Because this is an unsigned indie build (no paid Apple Developer notarization):

1. Open the `.dmg` and drag **Atrium.app** into **`/Applications`**.
2. If macOS says *"Atrium is damaged and can't be opened"*, open **Terminal** and run:
   ```bash
   xattr -cr /Applications/Atrium.app
   ```
3. Launch Atrium normally. You'll only need to do this once per install/update.

---

## Highlights in v1.0.0

- **Minimalist First-Run Onboarding:** Automatic hardware & tool detection (`CrossOver`, `IINA`, `Spotify`, native macOS games, and retro emulators), optional streaming tile pinning, optional API keys, and a controls cheat sheet.
- **Per-Game Resolution Override & Retina Mode:** Force preset or custom resolutions (`1280×720` → `3840×2160` + `Custom…`), display modes (`Fullscreen` / `Borderless` / `Windowed`), and extra launch arguments for CrossOver games — including automatic Unreal Engine `GameUserSettings.ini` syncing (fixes Hogwarts Legacy & UE4/UE5 resolution locks) and a bottle-level **High Resolution Mode (Retina)** toggle.
- **Unified Console Hub:** CrossOver Steam games, native macOS games, retro ROMs (`Dolphin`, `PCSX2`, `PPSSPP`, `Ryujinx`, `RetroArch`), local movies (`IINA`), streaming services (`YouTube TV`, `Netflix`, `Disney+`), and native `Spotify` mini-player.
- **Live State Engine & Smart Guards:**
  - Live Steam download/update progress bars and safe `Open Steam` routing.
  - Zero-API-key Steam playtime & `LastPlayed` sync from local VDF files.
  - Family Sharing / login prompt launch guard, single-active-game switch confirmation, native launcher-handoff tracking (`Roblox`, `Minecraft`), emulator fast-crash recovery, partial movie download filtering, auto-pause Spotify for video, and offline network awareness.
- **3-Tier Compatibility & 1-Click Smart Setup:** Hardware-tailored recommendations using pure-Rust PE32/PE32+ & Mach-O inspection, curated game recipes, cached community intelligence, 1-click per-game or bottle setup apply, and personal `On This Mac` verdicts.
- **Console & Ambient Mode:** Prevent sleep, hide or gracefully quit configured workspace apps with 1-click restore, CoreAudio output switching, Bluetooth controller battery indicator, and OLED-friendly Ambient Mode.
- **Read-Only Update Check & Sanitized Diagnostics:** Optional GitHub Releases update pill and 1-click Markdown diagnostic report (usernames and keys strictly redacted).

---

## System Requirements

- Mac with Apple Silicon (M1 or newer recommended)
- macOS 14 Sonoma or newer recommended (required for Safari Web Apps)
- Optional: CrossOver, IINA, Spotify, Dolphin/PCSX2/PPSSPP/Ryujinx/RetroArch

---

## Troubleshooting

- **Spotify says permission denied:** Open *System Settings → Privacy & Security → Automation*, enable **Spotify** under **Atrium**, then retry.
- **No games showing yet:** Connect any external SSDs and click **Rescan library**, or add `.app` games directly from **Settings**.
- **Sharing a bug report:** Use **Settings → Copy Diagnostic Info** to paste a clean, redacted summary.
