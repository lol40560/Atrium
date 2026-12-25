# Atrium v1.1.0 — Release Notes

**Atrium v1.1.0** focuses on **zero-setup media**, **calmer click-to-select controls**, and **Apple Silicon system optimizations**.

> *Apple built it for work. We disagree.*

---

## First-Time Open (Unsigned App)

1. Open the `.dmg` and drag **Atrium.app** into **`/Applications`**.
2. If macOS says *"Atrium is damaged and can't be opened"*, run:
   ```bash
   xattr -cr /Applications/Atrium.app
   ```
3. Launch Atrium normally.

---

## What's New in v1.1.0

- **Click-to-Select Card UX (Trackpad / Mouse):** Clicking a card on `Home` or `Media` now smoothly focuses it into the Hero stage without accidentally launching it — press the Hero **`Play` / `Launch` / `Resume`** button when you're ready. Clicking a card on `Games` opens its detail drawer with an explicit **`Play`** button. Keyboard `Enter` and controller `A` continue to launch immediately.
- **Zero-API-Key Subtitle Engine:**
  - Automatically detects **embedded subtitle tracks** inside `.mkv` / `.mp4` files via `ffprobe` (`--mpv-sid=`).
  - **Auto-Find Subtitles** now queries free, zero-key sources (**Wyzie Subs** + **Stremio OpenSubtitles v3** via Cinemeta IMDb lookup) prioritizing `zh-TW → zh-CN → English`. No OpenSubtitles account or API key required!
  - Added **Import Subtitle (`.srt` / `.ass` / `.vtt`)** to automatically align & copy external subtitle files beside your movie.
- **Zero-API-Key Movie Cover Art Fallback:** Local sidecar images (`poster.jpg` / `folder.jpg` / `fanart.jpg`) → **TMDB** (when key saved) → **Apple iTunes Movie Search** (free, zero key) → offline **macOS QuickLook** thumbnail.
- **System-Level Optimizations:**
  - **Dedicated Game Space:** Automatically promotes windowed games into their own macOS fullscreen Space on launch (ignoring tiny splash windows) and returns to Atrium cleanly when the game closes. Toggleable in **Settings → Console & Ambient Mode**.
  - **Zero-Polling Sleep:** Gamepad polling (80ms) and device/network/playtime background intervals pause completely while Atrium is unfocused or you're in a game, waking instantly when you return.
  - **Low Power Mode Detection:** Gently warns before launching CrossOver games if macOS Low Power Mode is throttling GPU clocks.
  - **1-Click "Close Work Apps & Launch":** When memory pressure is high and Console Mode rules are configured, trigger Graceful Quit directly from the warning banner before launching.
  - **Display-Aware Resolution Recommendation:** Detects your active Mac/external TV display resolution & refresh rate and surfaces a top `Recommended` preset in **Display & Resolution**.
  - **Storage & Cache Cleaner (`Settings → Storage & Cache`):** Safely view and clear Atrium artwork cache, metadata cache, and disposable Steam HTTP caches without touching saves or bottle configs.

---

## Highlights Carried Forward from v1.0.0

- Per-game resolution override, automatic Unreal Engine `GameUserSettings.ini` patching (fixes Hogwarts Legacy & UE4/UE5 resolution locks), and bottle-level **High Resolution Mode (Retina)** toggle.
- Live Steam download/update progress bars, zero-API-key Steam playtime sync, Family Sharing launch guard, single-active-game switch confirmation, native launcher-handoff tracking (`Roblox`, `Minecraft`), and emulator fast-crash recovery.
- 3-Tier Compatibility & 1-Click Smart Setup tailored to your Mac hardware (PE32/PE32+ & Mach-O sniffer, 27 curated recipes, cached Steam/AWACY/PCGW intelligence, `On This Mac` verdicts).
- Console Mode, Ambient Mode, Spotify mini-player, YouTube TV, Safari Web Apps, and minimalist 4-step First-Run Onboarding.
