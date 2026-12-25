# Atrium v1.3.0 — Release Notes

**Atrium v1.3.0** introduces **floating media & in-game overlays**, **categorized animated game detail tabs with smart deep-linking**, **full top-bar controller navigation**, and **automatic fullscreen in Console Mode**.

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

## What's New in v1.3.0

- **Console Mode Auto-Fullscreen:**
  - Turning on **Console Mode** now automatically enters macOS fullscreen on Atrium, and turning Console Mode off exits fullscreen only if Console Mode entered it (preserving your preference if you were already fullscreen).
- **Media Pause Overlay & Quick Subtitle Switcher (IINA + YouTube TV):**
  - Connects to IINA's mpv IPC socket (`--mpv-input-ipc-server`) to detect pauses with a 1.1s debounce — keeping quick seeks flicker-free.
  - Displays a translucent obsidian **Pause Overlay** floating cleanly over fullscreen video (leaving IINA's bottom scrub bar clear) with title, year, progress bar, synopsis, **Quick Subtitle Switcher** (Off + embedded & sidecar tracks), **`Resume`**, and **`Back to Atrium`**.
  - **YouTube TV** also displays a frosted pause pill with **`Resume`** and **`Back to Atrium`** when paused.
- **In-Game Quick Overlay (`⌘⇧G`, Customizable):**
  - Global macOS Carbon hotkey (**`⌘ + ⇧ + G`** by default, customizable in **Settings** or turned off) opens Atrium's floating right-side drawer over games without quitting.
  - Includes **`Resume Game`**, **`Back to Atrium`**, **`Force Quit`** (with unsaved-progress confirmation), **System Volume slider**, **Audio Output switcher**, **Spotify mini-controls**, **1-click Screenshot** (`~/Pictures/Atrium/`), and connected **Controller Battery** badge.
- **Categorized Game Detail Drawer Tabs & Smart Deep-Linking:**
  - Organized into crisp animated top tabs with a sliding pill indicator: **`Overview`**, **`Display & Engine`** (CrossOver), and **`Compatibility`** (with a subtle indicator dot when optimizations are available).
  - Clicking the Hero **`● Playable · Suggest DXMT ●`** badge opens directly to **`Compatibility`**; clicking the technical pill (`AUTO · MSYNC · STEAM`) opens directly to **`Display & Engine`**; clicking a game card opens **`Overview`**.
  - Gamepad **`L1 / R1`** switches directly between drawer tabs.
- **Full Controller Navigation for Top Bar:**
  - Pressing **Up** past the top row of cards now moves focus cleanly into the top bar so Bluetooth controllers can operate **`Home / Games / Media`**, **`Console`**, **Control Center**, **Spotify**, **`⌘K` Search**, and **Settings**.
  - Pressing **`Select / View`** toggles **Control Center** directly, and subtle monochrome **`L1` / `R1`** hints appear when a controller is connected.
