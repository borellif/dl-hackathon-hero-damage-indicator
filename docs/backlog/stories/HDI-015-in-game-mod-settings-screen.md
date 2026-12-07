---
id: HDI-015
title: "In-Game Deadlock Spectator Mod Settings Screen (Color Wheel, Opacity, Hold & Fade Timers)"
type: story
epic: EPIC-05
status: done
verification_tier: tier-2
branch: feat/HDI-015-in-game-mod-settings-screen
blocked_by: [HDI-013]
blocks: [HDI-014]
---

# HDI-015: In-Game Deadlock Spectator Mod Settings Screen

## Context

**Spectators** and **Casters** currently rely on fixed highlight defaults (`#FF5A00` flame-orange border with `#FF5A0040` fill, `650ms` hold time, and `350ms` ease-out fade-out). Different broadcast overlays, colorblindness preferences, and casting styles benefit from tuning the **Portrait Highlight** color, transparency, live hold duration, and fade-out duration directly inside Deadlock without editing config files or restarting the helper.

To preserve the non-negotiable VAC-safe **Spectator**-only boundary in [ADR 0001](../../adr/0001-spectator-only-in-game-mod.md), the settings UI mounts exclusively inside `hud_spectate_bar.xml` (never active-play HUDs) and communicates parameter changes to `hdi-helper` over the existing `127.0.0.1:18791` loopback bridge.

## Scope

### In Scope
- **Spectator-Only Settings Entrypoint & Modal (`mod/panorama/`)**:
  - Add a compact **HDI Settings** toggle button in `mod/panorama/layout/hud_spectate_bar.xml` (inside `SpectateBottomBar`, strictly inert outside Spectator/replay mode) that opens/closes an in-game dark-card settings panel (`mod/panorama/layout/custom/hdi_settings.xml` + `mod/panorama/styles/custom/hdi_settings.css`).
  - **Color Wheel + Opacity/Transparency Picker**:
    - Interactive color wheel (hue/saturation selection) with brightness/value adjustment and opacity/transparency slider (`0%–100%`) updating both the circular portrait ring and `.SoulsValueContainer` tint live.
    - Include a live preview swatch/portrait ring inside the settings panel so **Casters** can preview changes even while paused.
  - **Live Hold Time & Fade-Out Time Controls**:
    - Adjust highlight live/hold duration (`hold_ms`, default `650ms`, e.g. `100ms–3000ms`) and fade-out duration (`fade_ms`, default `350ms`, e.g. `0ms–1500ms`) with live numeric readouts.
  - **Defaults & Reset**:
    - Default values match the current production settings (`#FF5A00`, current opacity/alpha, `hold_ms = 650`, `fade_ms = 350`).
    - Include a **"Reset to Defaults"** button that immediately restores all parameters (both visually in Panorama and in `hdi-helper`).
- **Localhost Bridge & Runtime Sync (`helper/src/`)**:
  - Extend `helper/src/bridge.rs` with a loopback-only `GET /settings` endpoint accepting validated query parameters (`color`, `alpha`, `hold_ms`, `fade_ms`) and updating `HighlightEngine`'s live `hold_ms` without requiring a helper restart.
  - Persist updated settings cleanly (optional local config/settings file next to `hdi-helper`, never transmitting anything off-host) and expose unit tests covering parameter parsing, clamping/validation, live `hold_ms` updates, and reset-to-defaults.
- **Compiled VPK & Verifier Sync**:
  - Recompile `mod/panorama/` via `tools/build_vpk.py` (`resourcecompiler.exe`) into `mod/compiled/panorama/` and update `tools/verify_release_bundle.py` / unit tests to cover the new compiled settings assets.

### Out of Scope
- Active-gameplay settings menus or overriding any active-play Deadlock HUD XML (`citadel_hud_top_bar.xml`, main menu settings, etc.).
- Per-damage-type color coding (**Primary Fire Damage** vs. **Ability Damage** vs. Melee — remains Post-MVP).
- Network sync, cloud profiles, or external telemetry.

## Acceptance Criteria

- [x] Clicking the **HDI Settings** button in Deadlock **Spectator** / replay mode opens the in-game settings modal; clicking again (or Close) dismisses it cleanly without interfering with spectator camera controls when closed.
- [x] The color picker provides a color wheel plus opacity/transparency controls that immediately update top-bar **Portrait Highlight** color and transparency in real time.
- [x] Adjusting live hold time (`hold_ms`) updates `hdi-helper`'s `HighlightEngine` live over `127.0.0.1:18791`, and adjusting fade-out time (`fade_ms`) updates Panorama's fade-out animation duration in real time.
- [x] Initial settings match current defaults (`#FF5A00`, default opacity, `650ms` hold, `350ms` fade), and clicking **"Reset to Defaults"** restores every control and live highlight back to those exact defaults.
- [x] Active gameplay remains 100% inert (zero active-play XML overrides, zero polling or UI rendered outside `spec_mode` / `TeamSpectator` / `replay_playback`).
- [x] All Tier 1 checks (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `python3 -m unittest discover -s tools/tests -v`) pass, and Tier 2 local Windows Deadlock verification confirms live color, opacity, hold, fade, and reset behavior.

## Executable Test Plan

1. **Tier 1 Automated Checks**:
   ```bash
   cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   cd .. && python3 -m unittest discover -s tools/tests -v
   ```
2. **Tier 2 Local Windows Deadlock Verification (with User)**:
   - Compile & install updated `hero_damage_indicator.vpk` via Deadlock Mod Manager.
   - Open a replay or live Spectator match with `hdi-helper`, open **HDI Settings**, change color on the wheel, adjust opacity, change hold time and fade-out time, confirm immediate visual updates on Hero portraits, then click **"Reset to Defaults"** and confirm `#FF5A00` / `650ms` / `350ms` are restored.
3. **Dual-Agent Protocol**:
   - Standard Implementer → Fresh Read-Only Verifier + `/code-review` → User Merge Gate (`borellif`).

## Blocking Dependencies

- **Blocked By**:
  - [HDI-013](./HDI-013-capture-showcase-media.md)
- **Blocks**:
  - [HDI-014](./HDI-014-hackathon-readme-and-reviewer-guide.md)
