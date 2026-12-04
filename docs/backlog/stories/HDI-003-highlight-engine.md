---
id: HDI-003
title: "Pure Highlight Engine State Machine (helper/src/engine.rs)"
type: story
epic: EPIC-02
status: done
verification_tier: tier-1
branch: feat/HDI-003-highlight-engine
blocked_by: [HDI-001]
blocks: [HDI-008]
---

# HDI-003: Pure Highlight Engine State Machine (`helper/src/engine.rs`)

## Context

The **Highlight Engine** is the pure, deterministic core **Module** locked in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) that translates incoming **Hero Damage** events and Panorama `/heartbeat` clock/roster/death state into the 12-slot **Portrait Highlight** active bitmask, enforcing all timing and edge-case rules specified in [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md). Keeping this **Module** completely free of HTTP, threads, filesystem I/O, and `haste` allows millisecond-fast synthetic timeline unit testing.

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-007: Portrait highlight visual and UX behavior](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `helper/src/engine.rs` (exported via `pub mod engine;` in `helper/src/lib.rs`):
  - **Pure, I/O-free data types & API**:
    - `HeroDamageEvent { game_time_sec: f32, victim_hero_id: u32, damage_total: f32 }` (or shared canonical event type usable by `damage.rs` and `source/`).
    - `HeartbeatSnapshot { clock_sec: Option<f32>, wall_time_ms: u64, roster_hero_ids: [Option<u32>; 12], dead_mask: u16 }` (supporting explicit wall-clock timestamps injected by callers for 100% deterministic tests, zero `Instant::now()` inside pure transitions).
    - `HighlightEngine`:
      - Constructed from `Config` (`min_damage`, `hold_ms`, `sync_offset_ms`).
      - Methods to apply a `HeartbeatSnapshot`, ingest **Hero Damage** events (either streamed or queried from a time window), and compute/return the current 12-slot active mask (`u16`, bits `0..12`).
  - **Locked UX & timing behavior ([WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md))**:
    - **1.0s hold duration & timer reset**: A qualifying **Hero Damage** event (`damage_total >= config.min_damage`) activates the matching slot's **Portrait Highlight** for `config.hold_ms` (default `1000` ms). Subsequent qualifying **Hero Damage** events (sustained fights / DoTs) reset the hold timer cleanly without dropping active state.
    - **Sub-second `#GameTime` interpolation**: Anchors wall-clock interpolation on each 1-second `#GameTime` tick transition so events fire smoothly at sub-second precision, shifted by `config.sync_offset_ms`.
    - **Immediate clear on Hero death (`.Dead`)**: Setting bit `i` in `dead_mask` immediately clears slot `i` and suppresses re-activation while dead.
    - **Immediate clear on replay seek**: Detects backward jumps or forward jumps beyond normal playback progression in `#GameTime` and immediately clears all active **Portrait Highlights** before re-syncing to the new timestamp.
    - **Clean expiry on replay pause**: When `#GameTime` stops advancing across heartbeats (paused replay), wall-clock advancement expires existing hold timers cleanly rather than leaving highlights stuck indefinitely.
    - **Uncapped simultaneous teamfights**: All 12 slots (`0..12`) track independently with zero concurrency cap.
    - **Alive `.Disconnected` Heroes & pre-game clock**: Disconnected Heroes are not masked out by `dead_mask` and remain highlightable if alive and receiving **Hero Damage**; pre-game / missing clock (`clock_sec: None` or `< 0.0`) keeps all 12 slots inactive (`0`).
    - **Live roster remapping**: When `roster_hero_ids` order changes mid-match (Hero or lane swap), active/new highlights map strictly by `victim_hero_id` to the current top-bar slot index.
- Comprehensive unit test suite inside `helper/src/engine.rs` covering every case listed in [TEST_PLAN.md](../../TEST_PLAN.md).

### Out of Scope
- Any dependency on `haste`, `valveprotos`, HTTP servers, sockets, async runtimes, or filesystem I/O.
- Parsing Panorama clock strings (`MM:SS`) or HTTP query strings (owned by `bridge.rs` in [HDI-006](./HDI-006-localhost-bridge-server.md)).
- Parsing `.dem` replays or SourceTV streams (owned by `damage.rs` in [HDI-005](./HDI-005-damage-decoder.md) and `source/` in [HDI-008](./HDI-008-match-source-seam-and-replay-adapter.md)).
- **Damage Source Color-Coding** (**Primary Fire Damage** vs. **Ability Damage** visual distinction — deferred out of MVP per [ADR 0001](../../adr/0001-spectator-only-in-game-mod.md)).

## Acceptance Criteria

- [ ] `helper/src/engine.rs` has zero HTTP, filesystem, thread, or `haste` dependencies and compiles with zero warnings under `cargo clippy --all-targets -- -D warnings`.
- [ ] Hold duration defaults to `1000` ms (`config.hold_ms`) and resets on continuous **Hero Damage** / DoT events without flickering off.
- [ ] Events below `config.min_damage` (default `1.0`) are ignored; events `>= config.min_damage` trigger the victim's current slot.
- [ ] Hero death (`dead_mask` bit set) immediately clears that slot's **Portrait Highlight** and prevents stale triggers while dead.
- [ ] Replay seek (both backward and forward `#GameTime` jumps) immediately clears all active highlights.
- [ ] Replay pause (stalled `#GameTime` clock while wall time advances) lets active highlights expire cleanly after `hold_ms` instead of sticking.
- [ ] `sync_offset_ms` accurately shifts event activation timing forward/backward relative to `#GameTime`.
- [ ] All 12 slots can be highlighted simultaneously (`0x0FFF`) with no cap, alive `.Disconnected` Heroes remain highlightable, pre-game / missing clocks stay inactive (`0`), and mid-match roster order changes remap highlights to the right slot.
- [ ] All automated Tier 1 unit tests pass locally and in GitHub Actions.
- [ ] Changes are submitted on branch `feat/HDI-003-highlight-engine` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** — No local Windows Deadlock launch required.

### Exact Commands
```bash
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test engine::
cargo test
```

### Explicit Unit Test Cases (`helper/src/engine.rs`, matching [TEST_PLAN.md](../../TEST_PLAN.md))
1. `hold_duration_and_timer_reset_on_sustained_damage`: Single **Hero Damage** event stays active for `1000` ms and clears after expiry; repeated events every `400` ms keep the slot continuously active for the full duration plus `1000` ms after the last event.
2. `min_damage_threshold_filters_sub_threshold_events`: Verifies default `1.0` ignores `0.99` and triggers on `1.0`, and custom `min_damage = 50.0` filters `49.9` while triggering `50.0`.
3. `immediate_clear_on_hero_death`: Active highlight clears on the exact heartbeat where the slot's `.Dead` bit is set, even if `< 1000` ms has elapsed.
4. `immediate_clear_on_replay_seek_forward_and_backward`: Active highlights clear immediately when `#GameTime` jumps backward (e.g., `120.0 -> 45.0`) or forward (e.g., `120.0 -> 180.0`).
5. `clean_expiry_on_replay_pause`: When `#GameTime` stays frozen at `100.0` across successive heartbeats while `wall_time_ms` advances past `hold_ms`, active highlights expire cleanly to `0`.
6. `sync_offset_ms_shifts_activation_window`: Positive and negative `sync_offset_ms` shift when an event at `game_time_sec = T` becomes active relative to `#GameTime`.
7. `uncapped_twelve_slot_teamfight`: Simultaneous **Hero Damage** events across all 12 Heroes produce active mask `0x0FFF`.
8. `disconnected_alive_hero_highlights_and_pregame_stays_inactive`: Alive Hero not flagged in `dead_mask` highlights normally; `clock_sec: None` or negative pre-game clock returns `0`.
9. `mid_match_roster_swap_remaps_slot_index`: Swapping two Heroes' positions in `roster_hero_ids` moves/routes subsequent highlights to the updated slot index.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-003-highlight-engine`, runs all commands above, opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently, audits purity (zero I/O / `haste` / HTTP imports) and every edge case in [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md), and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI](./HDI-001-workspace-scaffold-config-and-ci.md)
- **Blocks**:
  - [HDI-008: Match Source Seam & Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
