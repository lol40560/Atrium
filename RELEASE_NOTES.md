# Atrium v1.2.0 — Release Notes

**Atrium v1.2.0** adds **live `Playing` state & hover `Force Quit` controls**, **click-only card selection**, **first-run prerequisite assistance**, **safe Trash game uninstall**, **smart custom poster scaling**, and **9-language i18n support**.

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

## What's New in v1.2.0

- **Live `Playing` & `Installing` State + Hover/Focus `Force Quit`:**
  - The Hero stage now replaces `Play` with a live **`● Playing`** pill (showing session elapsed minutes after 1 min) while a game is running — clicking it brings the game window back to the front.
  - Hovering over (or focusing) the `Playing` pill smoothly reveals a compact **`Force Quit`** button, which opens a confirmation dialog warning that unsaved progress will be lost before terminating the game.
  - Running games display a subtle **`● Playing`** badge on their library tiles.
- **Click-Only Card Selection (Mouse / Trackpad):**
  - Hovering over cards no longer switches the Hero backdrop or selected game view — clicking a card selects it cleanly (keyboard and gamepad navigation continue to focus normally).
- **First-Run Setup & Prerequisite Assistant:**
  - Automatically detects active installer/redistributable/EULA processes (`vc_redist`, `msiexec.exe`, `DXSETUP.exe`, `UE*PrereqSetup`, `.NET`, `Java`), pauses the 18s Steam attention warning, avoids trapping dialogs inside fullscreen Game Spaces, and brings the setup window to the front.
  - New **Prerequisites & Runtimes** block in the Detail Drawer inspects `_CommonRedist`, bottle `system32` DLLs, macOS **Rosetta 2**, and **Java (Temurin)** with 1-click guided actions.
- **Safe Game Uninstall (Move to Trash / Steam URI):**
  - Uninstall CrossOver Steam games, macOS Steam games, standalone `.app` titles, or Retro ROMs right from the Detail Drawer.
  - Strictly validates paths, blocks uninstall while a game/bottle is running, previews disk space to be freed, and moves files to **macOS Trash** (or opens Steam's native uninstall prompt) — never permanent `rm -rf`.
- **Smart Custom Poster Scaling (`Auto` / `Fit` / `Fill`):**
  - Automatically detects wide/landscape custom artwork placed in `2:3` poster slots (e.g., Ace Combat, Minecraft Dungeons II, Roblox) and renders a blurred ambient fill behind a padded `object-fit: contain` foreground so logos are never horizontally clipped.
  - Added a per-item **Poster Scaling** toggle (`Auto` | `Fit` | `Fill`) in **Customize Artwork…**.
- **Multi-Language Interface (9 Locales + Auto):**
  - Supports **English**, **繁體中文**, **简体中文**, **日本語**, **한국어**, **Español**, **Français**, **Deutsch**, and **Português (Brasil)**, auto-detecting your macOS system language by default and switchable in **Settings** or Step 1 of **Onboarding**.
- **macOS & UI Polish:**
  - Suppressed Wine `winemenubuilder.exe` menu-stub creation (`WINEDLLOVERRIDES=winemenubuilder.exe=d` + `CX_SKIP_MENUS=1`) to stop macOS Privacy & Security notifications claiming *"Atrium.app was prevented from modifying apps on your Mac."*
  - Strengthened the translucent obsidian header gradient and Games tab top padding so scrolled filter pills dissolve cleanly behind the navigation bar.
