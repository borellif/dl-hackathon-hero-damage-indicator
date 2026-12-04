---
id: HDI-008
title: "Match Source Seam & Local Replay Adapter (helper/src/source/replay.rs)"
type: story
epic: EPIC-04
status: todo
verification_tier: tier-2
branch: "feat/HDI-008-match-source-replay-adapter"
blocked_by:
  - HDI-003
  - HDI-004
  - HDI-005
  - HDI-006
  - HDI-007
blocks:
  - HDI-009
---

# HDI-008: Match Source Seam & Local Replay Adapter (`helper/src/source/replay.rs`)

## Context

With all four standalone backend **Modules** ([HDI-003](./HDI-003-highlight-engine.md), [HDI-004](./HDI-004-hero-resolver.md), [HDI-005](./HDI-005-damage-decoder.md), [HDI-006](./HDI-006-localhost-bridge-server.md)) and the Panorama **In-Game Mod** ([HDI-007](./HDI-007-panorama-spectator-hud-mod.md)) in place, this Story introduces the **Match Source** **Seam** (`helper/src/source/mod.rs`), implements `ReplayFileAdapter` (`helper/src/source/replay.rs`), and wires the complete end-to-end replay pipeline in `helper/src/main.rs`.

Per [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md) and [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md), local `.dem` replay mode must pre-index the full match (~9s in release) into a sorted `game_time_sec` timeline for instant O(log n) lookup across seeks, pauses, and `demo_timescale`, support fast opening-snapshot matching of local `replays/*.dem` files for `auto` mode, and remain **100% offline** (zero outbound network calls).

## Scope

### In Scope

- **Match Source Seam (`helper/src/source/mod.rs`)**:
  - Define a clean `MatchSource` trait / abstraction (e.g., querying **Hero Damage** events within a `(start_time_sec, end_time_sec]` window, reporting source status/metadata, and cleanly shutting down) so the **Highlight Engine** and **Bridge Server** are completely agnostic to replay vs. live SourceTV ingestion.
- **Local Replay Adapter (`helper/src/source/replay.rs`)**:
  - `ReplayFileAdapter`: Uses **Damage Decoder** (`helper/src/damage.rs`) to pre-index a `.dem` replay into a sorted `Vec<(f32, HeroDamageEvent)>` keyed by pause-accurate `game_time_sec`.
  - O(log n) binary-search window queries supporting forward/backward replay seeks, pauses, and `demo_timescale`.
  - Fast opening-snapshot scanner: reads only the initial entity/Hero spawn snapshot from local `replays/*.dem` files (ordered newest-first by mtime) to find the file whose 12-hero roster matches the live Panorama `/heartbeat?heroes=...` uplink without full-parsing non-matching replays.
- **End-to-End Wiring (`helper/src/main.rs`)**:
  - Wire `Config`, **Hero Resolver**, **Damage Decoder**, `ReplayFileAdapter`, **Highlight Engine**, and **Bridge Server** (`127.0.0.1:<port>`, default `18791`).
  - Support `--replay <path>`, positional `<path.dem>` drag-and-drop argument, and local-replay `auto` discovery against Deadlock's `game/citadel/replays/` directory (configurable via `Config.deadlock_dir`).
  - Enforce **100% offline** behavior in replay mode (zero outbound HTTP/DNS requests).
- **Automated Tests**:
  - Unit tests for `ReplayFileAdapter` timeline indexing, O(log n) window queries, forward/backward seeks, pause behavior, opening-snapshot newest-first roster matching, and CLI argument parsing (`--replay` and positional `.dem`).
  - Local `#[ignore]` integration test against `135966048.dem` verifying real pre-index timing, zero decode errors, and expected **Hero Damage** timeline queries.

### Out of Scope

- Live SourceTV discovery or `steamcontent.com` HTTP streaming ([HDI-009](./HDI-009-live-sourcetv-adapter.md)).
- Empirical live `sync_offset_ms` calibration ([HDI-010](./HDI-010-spike-live-sourcetv-sync-calibration.md)).
- Graphical Windows status window ([HDI-011](./HDI-011-caster-status-window-and-auto-mode.md)).

## Acceptance Criteria

- [ ] `helper/src/source/mod.rs` defines the `MatchSource` **Seam** cleanly with zero Panorama HTTP or `haste` leakage into `helper/src/engine.rs` or `helper/src/bridge.rs`.
- [ ] `ReplayFileAdapter` pre-indexes a `.dem` file into a sorted `Vec<(f32, HeroDamageEvent)>` and serves O(log n) range queries cleanly across forward seeks, backward seeks, and pauses.
- [ ] Fast opening-snapshot scanning inspects local `replays/*.dem` files newest-first and matches a 12-hero `/heartbeat` roster accurately without full-indexing non-matching replays.
- [ ] `helper/src/main.rs` wires all 5 backend **Modules** cleanly and supports both `--replay <path>` and a positional `<file.dem>` argument while making zero outbound internet requests in replay mode.
- [ ] All Tier 1 automated checks pass (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`), including unit tests for `source/replay.rs` and CLI wiring.
- [ ] Local `#[ignore]` integration test (`cargo test -- --ignored`) passes against `135966048.dem` with 0 decode errors and verified **Hero Damage** counts matching [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md).
- [ ] **Scenario B — Full Local Replay Sync (`135966048.dem`)** in [TEST_PLAN.md](../../TEST_PLAN.md) passes in local Windows Deadlock.
- [ ] Implemented on branch `feat/HDI-008-match-source-replay-adapter`, opened as a GitHub PR labeled `needs-verification`, verified `PASS` by a Fresh Verifier agent, and merged exclusively by the user.

## Executable Test Plan

### 1. Tier 1 Automated Checks

Run from `helper/` in WSL:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Required unit test coverage in `helper/src/source/replay.rs` and `helper/src/main.rs`:
- Sorted timeline range queries (exact boundaries, empty windows, multi-event windows, simultaneous teamfight ticks).
- Forward and backward seek queries returning accurate events without stale leakage.
- Opening-snapshot newest-first matching (selecting the newest matching `.dem`, skipping non-matching or unreadable `.dem` files gracefully).
- CLI argument parsing for `--replay <path>` and positional `<file.dem>`.

### 2. Local Real-Replay Integration Test (`#[ignore]`)

Run in WSL with the local build-6895 replay present at `/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem`:

```bash
cargo test --release -- --ignored
```

Confirm:
- Full pre-index completes cleanly (~9s in release) with 0 decode errors.
- Decoded **Hero Damage** count matches the verified baseline (`17,497` qualifying events in `135966048.dem`).
- Opening-snapshot scan identifies `135966048.dem` in a fraction of full-parse time.

### 3. Tier 2 Local Windows Deadlock Verification (Scenario B)

Follow **Scenario B — Full Local Replay Sync (`135966048.dem`, 39m07s)** in [TEST_PLAN.md](../../TEST_PLAN.md):

1. Ensure the compiled VPK from [HDI-007](./HDI-007-panorama-spectator-hud-mod.md) is active in Deadlock Mod Manager.
2. Run `hdi-helper` from WSL against `135966048.dem` (test both explicit `--replay` / positional `.dem` path and local-replay `auto` discovery):
   ```bash
   cargo run --release -- --replay "/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem"
   ```
3. Load `135966048.dem` in Windows Deadlock and verify:
   - **True Positives**: **Portrait Highlights** trigger accurately on enemy **Hero Damage** (HP damage, shield-only damage, Hero-owned summons/turrets, and Shiv Bloodletting deferred enemy-Hero damage).
   - **Zero False Positives**: Lane troopers, jungle creeps, Sinner's Sacrifice, Guardians/Walkers/Patron, self-damage, and teammate heals/buffs trigger **no** highlights.
   - **Teamfights & Swaps**: 3+ simultaneous Heroes highlight independently with no cap; mid-match Hero/lane swaps keep highlights mapped to the exact right top-bar portraits.
   - **Pause & Seek**: Pausing lets highlights expire cleanly rather than sticking; seeking forward/backward clears active highlights immediately and re-syncs cleanly at the new `#GameTime`.

### 4. Dual-Agent Verification Protocol

Follow Section 3 of [TEST_PLAN.md](../../TEST_PLAN.md):

1. **Implementer**: Implement on `feat/HDI-008-match-source-replay-adapter`, run all Tier 1 + `#[ignore]` checks, push branch, and open PR labeled `needs-verification`.
2. **Fresh Verifier (read-only, clean context)**: Audit `MatchSource` seam cleanliness, offline-only replay guarantee, and test thoroughness; independently run Tier 1, `#[ignore]`, and Scenario B with the user; post structured Verification Report (`PASS` or `CHANGES REQUESTED`).
3. **User Merge Gate**: Only the user (`borellif`) merges the PR into `main` after Verifier `PASS`, green CI, and Scenario B sign-off.

## Blocking Dependencies

- **Blocked by**:
  - [HDI-003: Pure Highlight Engine State Machine](./HDI-003-highlight-engine.md)
  - [HDI-004: Multi-Locale Hero Resolver](./HDI-004-hero-resolver.md)
  - [HDI-005: Haste Hero Damage Decoder & Pause-Accurate Clock](./HDI-005-damage-decoder.md)
  - [HDI-006: Localhost Bridge HTTP Server](./HDI-006-localhost-bridge-server.md)
  - [HDI-007: Spectator-Only Panorama Top-Bar Highlight Mod](./HDI-007-panorama-spectator-hud-mod.md)
- **Blocks**:
  - [HDI-009: Live SourceTV Auto-Discovery & Rolling Buffer Adapter](./HDI-009-live-sourcetv-adapter.md)
