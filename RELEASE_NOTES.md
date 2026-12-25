# Atrium v1.4.0 — Release Notes

**Atrium v1.4.0** introduces the **Liquid-Obsidian** visual redesign across the living-room hub and upgrades the first-run **Onboarding** into a pure-black kinetic vector boot sequence.

> *Your Mac, in living-room mode.*

---

## First-Time Open (Unsigned App)

1. Open the `.dmg` and drag **Atrium.app** into **`/Applications`**.
2. If macOS says *"Atrium is damaged and can't be opened"*, run:
   ```bash
   xattr -cr /Applications/Atrium.app
   ```
3. Launch Atrium normally.

---

## What's New in v1.4.0

- **Pure-Black Kinetic Vector Onboarding:**
  - **Flat OLED `#000000` Canvas:** Removed the rounded-square glass logo container, radial spotlight glows, fog gradients, and grain overlay for an uncluttered Apple/PS5-inspired boot screen.
  - **Double-Door Vector Morph:** The standalone white vector **A** mark retracts its inner strut and opens outward symmetrically like double doors, unmasking the **Atrium** wordmark before dissolving completely away (`Web Animations API`).
  - **Minimal Delayed Chrome & Replay:** Language selector, `Replay` button (`R` key), `Skip`, unified centered `Get Started` pill CTA, and spring pagination dots fade in only after the wordmark settles.
  - **Refined Copy & Reduced Motion:** Updated tagline copy (*"Your Mac, in living-room mode."*) with matching Traditional/Simplified Chinese translations, and full `prefers-reduced-motion` support jumping straight to the settled state.

- **Liquid-Obsidian Visual Redesign:**
  - Deep OLED `#06070a` surface hierarchy with specular liquid-glass styling and dynamic hero ambient tinting.
  - Centered 3-column floating navigation island with non-wrapping clock and `⌘K` quick-launch controls.
  - De-cluttered hero metadata strip, floating detached detail drawer sheet (`26px` radius), inset settings groups, and 2×2 quick-action tiles.

---

## Carried Forward from v1.3.x

- Frameless 3-zone Onboarding with zero native scrollbars, keyboard (`←`/`→`/`Enter`), and gamepad navigation.
- Console Mode auto-fullscreen, Media Pause Overlay with quick subtitle switcher (IINA IPC + YouTube TV), In-Game Quick Overlay (`⌘⇧G`), categorized animated Game Detail Drawer tabs with smart deep-linking, and full top-bar gamepad navigation.
