---
id: HDI-010
title: "Spike: Live SourceTV Watch-Tab Verification & sync_offset_ms Calibration"
type: spike
epic: EPIC-04
status: todo
verification_tier: tier-2
branch: "feat/HDI-010-live-sourcetv-sync-calibration"
blocked_by:
  - HDI-009
blocks:
  - HDI-011
---

# HDI-010: Spike: Live SourceTV Watch-Tab Verification & `sync_offset_ms` Calibration

## Context

In [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md) and [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md), we identified a key timing question for live SourceTV spectating: Valve's CDN serves 3-second broadcast fragments (`steamcontent.com/tv/...`), and Deadlock's own **Spectator** client buffers the same stream behind the CDN edge. That means `LiveSourceTvAdapter` often decodes **Hero Damage** events *ahead* of when Deadlock renders those frames on screen — enabling real-time visual synchronization once `sync_offset_ms` is empirically calibrated against the live client.

This **Spike** verifies zero-`-condebug` Watch-tab auto-discovery on live public Deadlock matches (**Scenario C** in [TEST_PLAN.md](../../TEST_PLAN.md)), measures exact visual lead/lag between on-screen **Hero Damage** events and **Portrait Highlight** onset, and locks the calibrated default `sync_offset_ms` in `helper/src/config.rs`.

## Scope

### In Scope

- Run `hdi-helper` (from [HDI-009](./HDI-009-live-sourcetv-adapter.md)) alongside the compiled Panorama VPK (from [HDI-007](./HDI-007-panorama-spectator-hud-mod.md)) on at least 2 live public matches opened via Deadlock's in-game **Watch** tab with **zero `-condebug` launch options**.
- Verify end-to-end live auto-discovery:
  - Panorama `/heartbeat` streams `#GameTime` + 12-hero roster + `.Dead` bitmask.
  - `LiveSourceTvAdapter` matches the active match via `api.deadlock-api.com` (`/v1/matches/active` + `/v1/matches/live/urls`) and connects cleanly to `steamcontent.com/tv/...`.
- Measure empirical visual timing delta (in milliseconds) between on-screen **Hero Damage** (e.g., clear isolated poke/ability engagements and teamfights) and **Portrait Highlight** onset at `sync_offset_ms = 0`, then iterate candidate offsets until on-screen visual sync is tight.
- Lock the empirically calibrated default `sync_offset_ms` in `helper/src/config.rs` (keeping CLI / `hdi.toml` override intact).
- Update unit test assertions in `helper/src/config.rs` (and `helper/src/engine.rs` if default-dependent) to assert the calibrated default value.
- Fix any minor live-stream edge cases uncovered during calibration (only if strictly scoped to live discovery/timing; file follow-up notes for anything larger).
- Record the full empirical measurement log in the PR description (date, Deadlock client build, match IDs, observed lead/lag at `0ms`, tested offset values, and final chosen `sync_offset_ms` default with rationale).

### Out of Scope

- Building the graphical Windows status window or unified `auto` mode UX ([HDI-011](./HDI-011-caster-status-window-and-auto-mode.md)).
- Changing the **Hero Damage** filter predicate or Panorama visual styling.
- Adding per-user adaptive auto-calibration UI in MVP.

## Acceptance Criteria

- [ ] Zero-`-condebug` live Watch-tab auto-discovery (`api.deadlock-api.com` → `steamcontent.com/tv/...`) is verified working on real live Deadlock matches in local Windows Deadlock.
- [ ] Visual lead/lag between on-screen **Hero Damage** and **Portrait Highlight** onset is empirically measured across multiple live engagements and documented in the PR description (including match IDs, client version, baseline delta at `0ms`, tested offsets, and final chosen value).
- [ ] Calibrated default `sync_offset_ms` is locked in `helper/src/config.rs`, with CLI and `hdi.toml` override preserved.
- [ ] Unit tests in `helper/src/config.rs` (and affected `engine.rs` tests) are updated and pass cleanly: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`.
- [ ] **Scenario C — Live SourceTV Spectate (Public Watch Tab)** in [TEST_PLAN.md](../../TEST_PLAN.md) passes with tight on-screen visual sync confirmed by the user.
- [ ] Implemented on branch `feat/HDI-010-live-sourcetv-sync-calibration`, opened as a GitHub PR labeled `needs-verification` containing the measurement log, verified `PASS` by a Fresh Verifier agent, and merged exclusively by the user.

## Executable Test Plan

### 1. Tier 1 Automated Checks

Run from `helper/` in WSL after locking the calibrated default `sync_offset_ms`:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Verify unit tests explicitly assert:
- `Config::default().sync_offset_ms` equals the locked empirical value.
- Explicit `--sync-offset-ms` CLI flag and `hdi.toml` still override the default cleanly.
- `HighlightEngine` applies `sync_offset_ms` accurately in both positive and negative directions.

### 2. Tier 2 Local Windows Deadlock Verification (Scenario C)

Follow **Scenario C — Live SourceTV Spectate (Public Watch Tab)** in [TEST_PLAN.md](../../TEST_PLAN.md):

1. Ensure Deadlock is launched **without** `-condebug` and with the VPK from [HDI-007](./HDI-007-panorama-spectator-hud-mod.md) installed via Deadlock Mod Manager.
2. Start `hdi-helper` in live discovery mode from WSL with debug timing logs enabled (first at `--sync-offset-ms 0`):
   ```bash
   cargo run --release -- --sync-offset-ms 0
   ```
3. Open Deadlock's **Watch** tab and spectate a live public match.
4. Confirm in `hdi-helper` logs:
   - `/heartbeat` roster matches an active `match_id` via `api.deadlock-api.com`.
   - `steamcontent.com/tv/...` fragments stream continuously with zero errors.
5. Observe isolated **Hero Damage** moments (and optional short screen-capture frame count at 60 fps for exact ms measurement) to measure lead/lag between on-screen **Hero Damage** and top-bar **Portrait Highlight** onset.
6. Re-test with the candidate calibrated `--sync-offset-ms <value>` across a second live Watch-tab match to confirm consistent, tight visual synchronization (no systematic early trigger or multi-second delay, and zero NPC/trooper false positives).
7. Leave the match and verify `hdi-helper` cleans up the live stream gracefully.

### 3. Dual-Agent Verification Protocol

Follow Section 3 of [TEST_PLAN.md](../../TEST_PLAN.md):

1. **Implementer**: Conduct Scenario C calibration with the user on `feat/HDI-010-live-sourcetv-sync-calibration`, lock the calibrated `sync_offset_ms` default in `helper/src/config.rs`, update tests, push branch, and open PR labeled `needs-verification` including the complete measurement log.
2. **Fresh Verifier (read-only, clean context)**: Independently run Tier 1 checks, inspect the PR measurement log and `config.rs` diff, confirm live Scenario C sign-off with the user, and post a structured Verification Report (`PASS` or `CHANGES REQUESTED`).
3. **User Merge Gate**: Only the user (`borellif`) merges the PR into `main` after Verifier `PASS`, green CI, and Scenario C sign-off.

## Blocking Dependencies

- **Blocked by**:
  - [HDI-009: Live SourceTV Auto-Discovery & Rolling Buffer Adapter](./HDI-009-live-sourcetv-adapter.md)
- **Blocks**:
  - [HDI-011: Zero-Terminal Caster Status Window & Unified `auto` Mode UX](./HDI-011-caster-status-window-and-auto-mode.md)
