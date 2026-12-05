---
id: EPIC-04
title: "Match Source Adapters & Caster-Friendly Helper App"
type: epic
status: in_progress
stories:
  - HDI-008
  - HDI-009
  - HDI-010
  - HDI-011
---

# EPIC-04: Match Source Adapters & Caster-Friendly Helper App

## Goal

Complete the end-to-end Rust `hdi-helper` application by introducing the **Match Source** **Seam** with both concrete **Adapters** (offline local `.dem` replay playback and zero-`-condebug` live SourceTV spectating), empirically calibrating live visual sync (`sync_offset_ms`), and wrapping everything in a zero-terminal **Caster** status window with unified `auto` mode.

## Architecture Alignment

Completes **Module 2 — Match Source** (`helper/src/source/`) and wires all 5 backend **Modules** plus shared **Configuration** (`helper/src/config.rs`) from [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md):

- **Match Source Seam (`helper/src/source/mod.rs`)**: Clean trait boundary hiding replay pre-indexing vs. live SourceTV streaming from the pure **Highlight Engine** (`helper/src/engine.rs`) and **Bridge Server** (`helper/src/bridge.rs`).
- **ReplayFileAdapter (`helper/src/source/replay.rs`)**: Pre-indexes local `.dem` replays via **Damage Decoder** (`helper/src/damage.rs`) into a sorted `game_time_sec` timeline for O(log n) lookup across seeks/pauses, supports newest-first fast opening-snapshot matching for `auto` mode, and guarantees 100% offline operation.
- **LiveSourceTvAdapter (`helper/src/source/live.rs`)**: Auto-discovers the active spectated match via read-only HTTPS GET calls to `api.deadlock-api.com` (matching the 12-hero `/heartbeat` roster resolved via **Hero Resolver**, with optional `console.log` fallback) and streams Valve's 3-second `steamcontent.com/tv/...` fragments into a ~30-second rolling `game_time_sec` ring buffer.
- **Empirical Sync Calibration (`helper/src/config.rs`)**: Locks `sync_offset_ms` from real live Watch-tab timing measurements rather than guesswork.
- **Caster Status Window & Unified `auto` Mode (`helper/src/main.rs`, UI & orchestrator modules)**: Double-click `hdi-helper.exe` launches a clean status window (`Waiting for Deadlock...` → `Watching live match` / `Loaded replay (100% offline)`), supports `.dem` drag-and-drop, and preserves headless CLI flags (`--headless`, `--replay`, `--broadcast`) for WSL and CI.

## Included Stories

| ID | Title | Type | Verification Tier | Blocked By | Blocks |
| --- | --- | --- | --- | --- | --- |
| [HDI-008](../stories/HDI-008-match-source-seam-and-replay-adapter.md) | Match Source Seam & Local Replay Adapter (`helper/src/source/replay.rs`) | Story | Tier 2 | [HDI-003](../stories/HDI-003-highlight-engine.md), [HDI-004](../stories/HDI-004-hero-resolver.md), [HDI-005](../stories/HDI-005-damage-decoder.md), [HDI-006](../stories/HDI-006-localhost-bridge-server.md), [HDI-007](../stories/HDI-007-panorama-spectator-hud-mod.md) | [HDI-009](../stories/HDI-009-live-sourcetv-adapter.md) |
| [HDI-009](../stories/HDI-009-live-sourcetv-adapter.md) | Live SourceTV Auto-Discovery & Rolling Buffer Adapter (`helper/src/source/live.rs`) | Story | Tier 1 | [HDI-008](../stories/HDI-008-match-source-seam-and-replay-adapter.md) | [HDI-010](../stories/HDI-010-spike-live-sourcetv-sync-calibration.md) |
| [HDI-010](../stories/HDI-010-spike-live-sourcetv-sync-calibration.md) | Spike: Live SourceTV Watch-Tab Verification & `sync_offset_ms` Calibration | Spike | Tier 2 | [HDI-009](../stories/HDI-009-live-sourcetv-adapter.md) | [HDI-011](../stories/HDI-011-caster-status-window-and-auto-mode.md) |
| [HDI-011](../stories/HDI-011-caster-status-window-and-auto-mode.md) | Zero-Terminal Caster Status Window & Unified `auto` Mode UX | Story | Tier 2 | [HDI-010](../stories/HDI-010-spike-live-sourcetv-sync-calibration.md) | [HDI-012](../stories/HDI-012-github-actions-release-workflow.md), [HDI-013](../stories/HDI-013-capture-showcase-media.md) |

## Epic Exit Criteria

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and local `cargo test -- --ignored` (`135966048.dem`) all pass cleanly.
- **Scenario B** (full local replay sync on `135966048.dem`) and **Scenario C** (live SourceTV Watch-tab discovery and calibrated `sync_offset_ms`) in [TEST_PLAN.md](../../TEST_PLAN.md) pass in local Windows Deadlock.
- Double-clicking `hdi-helper.exe` launches the zero-terminal **Caster** status window cleanly, handles both live Watch-tab spectating and local replay playback in `auto` mode (plus `.dem` drag-and-drop), and shuts down cleanly on window close.
- Every Story/Spike in `EPIC-04` has a Fresh Verifier `PASS` and has been merged into `main` by the user.
