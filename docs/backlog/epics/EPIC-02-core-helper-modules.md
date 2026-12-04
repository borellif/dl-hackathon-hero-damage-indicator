---
id: EPIC-02
title: "Core Rust Helper Modules"
type: epic
status: todo
stories: [HDI-003, HDI-004, HDI-005, HDI-006]
---

# EPIC-02: Core Rust Helper Modules

## Goal

Implement the four independent, deeply encapsulated core Rust **Modules** of `hdi-helper` — **Highlight Engine**, **Hero Resolver**, **Damage Decoder**, and **Bridge Server** — with strict **Module** boundaries and comprehensive Tier 1 unit and integration tests, enabling all four Stories to be developed and verified in parallel immediately after `HDI-001` merges.

## Architecture Alignment

Directly implements Modules 1, 3, 4, and 5 of the locked 6-**Module** deep architecture from [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) (built on empirical findings from [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md) and UX rules from [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md)):

- **Highlight Engine (`helper/src/engine.rs`, `HDI-003`)**: Pure, I/O-free state machine (zero HTTP, zero threads, zero `haste`) that maps `(heartbeat_clock, roster_hero_ids, dead_mask, damage_events, config)` to the 12-slot **Portrait Highlight** active bitmask.
- **Hero Resolver (`helper/src/heroes.rs`, `HDI-004`)**: Translates `m_nHeroID` ↔ displayed Hero names reported by Panorama `/heartbeat?heroes=...` across all bundled Deadlock localization files (`citadel_gc_hero_names_*.txt`) plus a built-in English fallback table.
- **Damage Decoder (`helper/src/damage.rs`, `HDI-005`)**: Wraps `deadlock-api/deadlock-api` `haste` (`rev = 602b7a26`, `features = ["async"]`) + `valveprotos` (`prost 0.14`) to hide `CDemoClassInfo` serializer lookup, entity `m_iTeamNum`/`m_nHeroID` tracking, pause-accurate `#GameTime` computation, and the locked **Hero Damage** predicate.
- **Bridge Server (`helper/src/bridge.rs`, `HDI-006`)**: Localhost-only (`127.0.0.1:<port>`) HTTP server serving the zero-certificate Panorama `Image.SetImage`/`ImageLoaded` protocol (`/heartbeat` uplink + `/slot/{0..11}` 1×1 PNG `200 OK` / `404` downlink).

Keeping each **Module** cleanly separated across these **Seams** allows all four Stories to land independently on parallel feature branches before **Match Source** (`HDI-008`) wires them together into the end-to-end replay and live pipelines.

## Included Stories

| Story | Title | Verification Tier | Blocked By | Blocks |
| --- | --- | --- | --- | --- |
| [HDI-003](../stories/HDI-003-highlight-engine.md) | Pure Highlight Engine State Machine (`helper/src/engine.rs`) | Tier 1 (Automated-Only) | `HDI-001` | `HDI-008` |
| [HDI-004](../stories/HDI-004-hero-resolver.md) | Multi-Locale Hero Resolver (`helper/src/heroes.rs`) | Tier 1 (Automated-Only) | `HDI-001` | `HDI-008` |
| [HDI-005](../stories/HDI-005-damage-decoder.md) | Haste Hero Damage Decoder & Pause-Accurate Clock (`helper/src/damage.rs`) | Tier 1 (+ local WSL `#[ignore]` replay smoke test) | `HDI-001` | `HDI-008` |
| [HDI-006](../stories/HDI-006-localhost-bridge-server.md) | Localhost HTTP Bridge Server (`helper/src/bridge.rs`) | Tier 1 (Automated-Only) | `HDI-001` | `HDI-008` |

## Epic Exit Criteria

- [ ] All four Stories (`HDI-003`, `HDI-004`, `HDI-005`, `HDI-006`) pass the 3-step Dual-Agent Verification Protocol ([TEST_PLAN.md](../../TEST_PLAN.md)) and are merged into `main` by the user.
- [ ] Every **Module** satisfies its unit/integration test checklist from [TEST_PLAN.md](../../TEST_PLAN.md), and `HDI-005`'s local WSL `#[ignore]` smoke test passes against `135966048.dem` with zero decode errors and exact expected **Hero Damage** counts.
- [ ] Strict **Module** boundaries hold (`engine.rs` has zero HTTP/`haste`/I/O imports; `bridge.rs` binds strictly to `127.0.0.1`; zero memory reading or active-play hooks anywhere).
- [ ] [HDI-008: Match Source Seam & Replay Adapter](../stories/HDI-008-match-source-seam-and-replay-adapter.md) is unblocked.
