---
id: EPIC-03
title: "Panorama Top-Bar In-Game Mod"
type: epic
status: done
stories:
  - HDI-007
---

# EPIC-03: Panorama Top-Bar In-Game Mod

## Goal

Deliver the **Spectator**-only Panorama **In-Game Mod** (`mod/panorama/`) that renders vivid `#FF5A00` **Portrait Highlights** on Deadlock's top HUD bar whenever a Hero takes qualifying **Hero Damage**, driven over the zero-certificate localhost bridge (`127.0.0.1:18791`) while staying 100% inert during active gameplay.

## Architecture Alignment

Implements **Module 6 — Panorama Top-Bar Renderer** (`mod/panorama/`) from the locked 6-**Module** architecture in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md):

- **Minimal Override Seam (`hud_spectate_bar.xml`)**: Overrides only `mod/panorama/layout/hud_spectate_bar.xml` — never `citadel_hud_top_bar*.xml` — minimizing patch fragility and avoiding conflicts with other top-bar HUD mods.
- **Strict Spectator-Only Guard**: Gates all DOM injection, timers, and localhost requests on **Spectator** HUD root classes (`spec_mode`, `TeamSpectator`, `replay_playback`), guaranteeing zero active-play side effects and VAC-safe boundaries.
- **Zero-Certificate Localhost Transport**: Uses the empirically verified `Image.SetImage` / `ImageLoaded` protocol ([WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md)) — polling `/slot/{0..11}` at 100ms (10 Hz) and emitting `/heartbeat` (`#GameTime`, 12-hero CSV, `.Dead` bitmask) every 250ms (4 Hz) without TLS certificates or `-condebug`.
- **Locked Visual & Layering Spec**: Applies the [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md) **Portrait Highlight** design — a 4px `#FF5A00` circular border around `#HeroImageArea` (face uncovered, layered above Kill Streak particles and `.healthLow` low-health overlays) plus a `#FF5A00` fill on `.SoulsValueContainer` (keeping `#SoulsValue` legible and Kill Streak flames visible beneath), steady while active with a smooth 0.25s fade-out.

## Included Stories

| ID | Title | Type | Verification Tier | Blocked By | Blocks |
| --- | --- | --- | --- | --- | --- |
| [HDI-007](../stories/HDI-007-panorama-spectator-hud-mod.md) | Spectator-Only Panorama Top-Bar Highlight Mod (`mod/panorama/`) | Story | Tier 2 | [HDI-002](../stories/HDI-002-vpk-packer-builder-and-mock-bridge.md) | [HDI-008](../stories/HDI-008-match-source-seam-and-replay-adapter.md) |

## Epic Exit Criteria

- `mod/panorama/` compiles cleanly with `tools/build_vpk.py` (`0 failed` in `resourcecompiler.exe`) into a valid Deadlock Mod Manager-installable VPK.
- All automated checks pass (`python3 -m unittest discover -s tools/tests`).
- **Scenario A** in [TEST_PLAN.md](../../TEST_PLAN.md) passes completely in local Windows Deadlock (`135966048.dem` via `tools/mock_bridge.py` + active-play bot match inertness check).
- Fresh Verifier posts `PASS` on `HDI-007` and the user merges the PR into `main`.
