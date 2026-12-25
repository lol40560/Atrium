# Atrium v1.3.1 — Release Notes

**Atrium v1.3.1** upgrades the first-run **Onboarding** into a frameless, living-room console boot experience inspired by PS5 / Apple TV — eliminating visible native scrollbars, vertical button jumps, and modal box framing.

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

## What's New in v1.3.1

- **Frameless Console-Grade Onboarding:**
  - **Zero Scrollbars & Full-Viewport Lock:** Locks scrolling on `html`, `body`, and `#root` while Onboarding is active (guaranteed cleanup on finish, skip, or unmount), marks the background shell `inert`, and uses `position: fixed; inset: 0; overflow: hidden;` instead of `100vh`.
  - **3-Zone Zero-Jump Shell:** Fixed top bar (top-left Globe **Language Pill** cleared past macOS traffic lights, top-right `Skip` hidden on Step 4), frameless centered content stage (`max-width: 740px`), and fixed pinned bottom bar keeping `Back`, the 4-dot progress indicator, and primary CTA aligned on the exact same vertical baseline across all 4 steps.
  - **Ambient Motion:** GPU-composited cool slate/indigo radial glow shifting gently across steps `0 → 3` with a subtle static grain overlay (`2.6%` opacity) and smooth exit reveal (`scale: 1 → 1.04`, `opacity: 1 → 0`, `320ms`), honoring `prefers-reduced-motion`.
  - **Step Enhancements:** Staggered Welcome boot ceremony; sequential `95ms` scan-spinner → checkmark reveals on Step 2 with conditional footer summary; 4-column service-accented streaming mini-tiles (`YouTube`, `Spotify`, `Netflix`, `Disney+`), 2-column folder/app cards, and collapsed advanced API-key footer toggle on Step 3; upgraded 2×2 shortcut grid with live green controller badge on Step 4.
  - **Keyboard & Gamepad Navigation:** Clean `ArrowLeft` / `ArrowRight` / `Enter` handling (ignoring inputs/selects/focused buttons) plus lightweight gamepad polling (`D-Pad` / stick, `A` confirm, `B` back) with dynamic control hints.

---

## Carried Forward from v1.3.0

- Console Mode auto-fullscreen, Media Pause Overlay with quick subtitle switcher (IINA IPC + YouTube TV), In-Game Quick Overlay (`⌘⇧G`), categorized animated Game Detail Drawer tabs with smart deep-linking, and full top-bar gamepad navigation.
