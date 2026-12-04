---
id: HDI-005
title: "Haste Hero Damage Decoder & Pause-Accurate Clock (helper/src/damage.rs)"
type: story
epic: EPIC-02
status: todo
verification_tier: tier-1
branch: feat/HDI-005-damage-decoder
blocked_by: [HDI-001]
blocks: [HDI-008]
---

# HDI-005: Haste Hero Damage Decoder & Pause-Accurate Clock (`helper/src/damage.rs`)

## Context

In [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md), we empirically verified the exact **Hero Damage** filter predicate and pause-accurate `#GameTime` formula against real Deadlock build `6895` replay `135966048.dem` (`17,497` valid **Hero Damage** events, zero false positives, 9.06s full-match release parse) and a live SourceTV broadcast. The **Damage Decoder** **Module** locked in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) hides all `haste` / `valveprotos` entity-table, serializer-lookup, and clock-pause complexity behind a clean, deep interface emitting `(game_time_sec, victim_hero_id, damage_total)` events.

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-006: Local replay and SourceTV haste hero-damage prototype probe](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `helper/src/damage.rs` (exported via `pub mod damage;` in `helper/src/lib.rs`):
  - **Deep `haste` visitor / decoder (`DamageDecoder`)**:
    - Implements `haste::parser::Visitor` (using the pinned `deadlock-api/deadlock-api` `rev = 602b7a26` `haste` + `valveprotos` crates from `HDI-001`).
    - Decodes `CitadelUserMessageIds::KEUserMsgDamage` (`300`) into `CCitadelUserMessageDamage`.
    - Tracks live entity metadata from `CDemoClassInfo` + entity create/update/delete callbacks: serializer name, `m_iTeamNum` (`2` = Amber Hand, `3` = Sapphire Flame), and `CCitadelPlayerPawn.m_CCitadelHeroComponent.m_spawnedHero.m_nHeroID`.
    - Exposes a clean, decoupled pure evaluation helper (e.g., `evaluate_damage_event(...)`) so unit tests can exercise every inclusion and exclusion rule with synthetic `CCitadelUserMessageDamage` + entity-state fixtures without needing a 394 MB `.dem` file.
  - **Locked **Hero Damage** predicate ([WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md))**:
    ```rust
    victim_serializer == "CCitadelPlayerPawn"
        && attacker_serializer == "CCitadelPlayerPawn"
        && msg.entindex_attacker() != msg.entindex_victim()
        && attacker_team != victim_team
        && (msg.health_lost() as f32 + msg.damage_absorbed()) >= min_damage
    ```
    - Uses `health_lost()` (field `20`) + float `damage_absorbed()` (field `28`) so enemy Hero HP damage, shield/barrier-only damage, and mixed shield+HP damage are all captured.
    - Includes Hero-owned summons/turrets (e.g., McGinnis turrets, Graves skeletons) by checking `attacker_serializer == "CCitadelPlayerPawn"` without restricting `attacker_class == 1`.
    - Includes Shiv Bloodletting deferred enemy-Hero damage while automatically excluding self-replayed NPC damage via `entindex_attacker != entindex_victim`.
    - Excludes troopers, jungle creeps, Sinner's Sacrifice, Guardians/Walkers/Patron/MidBoss/Sentries, self-damage, teammate events, sub-threshold/zero damage, post-death overkill, and world/deleted entities.
  - **Pause-accurate `#GameTime` clock (`MatchClock`)**:
    - Tracks `CnetMsgTick.tick`, `ctx.tick_interval()` (`1/64`), and `CCitadelGameRulesProxy.m_pGameRules` pause/start fields (`m_flGameStartTime`, paused flag, pause start tick, accumulated `total_paused_ticks`).
    - Computes exact `game_time_sec`:
      - `effective_tick = if paused && pause_start_tick > 0 { pause_start_tick - total_paused_ticks } else { net_tick - total_paused_ticks }`
      - `game_time_sec = effective_tick as f32 * tick_interval - m_flGameStartTime`
    - Separated into a directly unit-testable state struct (`MatchClock`) supporting single and multiple pauses cleanly.
  - **Roster snapshot helper**:
    - Tracks discovered `(hero_id, team)` pairs from spawned `CCitadelPlayerPawn` entities so downstream **Match Source** (`HDI-008`) can match local replays and live broadcasts against `/heartbeat?heroes=...`.
  - **Unit tests + local WSL `#[ignore]` replay smoke test**:
    - Deterministic Tier 1 unit tests for every inclusion, exclusion, and multi-pause clock case listed in [TEST_PLAN.md](../../TEST_PLAN.md).
    - Local `#[ignore]` smoke test (`smoke_parse_local_replay_135966048`) that opens `/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem` (or `HDI_TEST_REPLAY` env override) and asserts zero decode errors, valid pause-adjusted clock range, and exact expected **Hero Damage** counts matching [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md) (`17,497` valid events including `832` shield-only events and `53` mixed shield+HP events).

### Out of Scope
- Replay file discovery, full-file indexing cache / binary-search lookup, or live SourceTV HTTP streaming (`source/` **Seam** in `HDI-008` and `HDI-009`).
- **Highlight Engine** hold timers or slot masking (`HDI-003`), **Hero Resolver** localization parsing (`HDI-004`), or HTTP server (`HDI-006`).
- Committing any `.dem` replay binary to git (explicitly forbidden by [TEST_PLAN.md](../../TEST_PLAN.md)).
- Any process memory reading or active-gameplay hooks ([ADR 0001](../../adr/0001-spectator-only-in-game-mod.md)).

## Acceptance Criteria

- [ ] `helper/src/damage.rs` cleanly encapsulates `haste` / `valveprotos` parsing and emits `(game_time_sec, victim_hero_id, damage_total)` events plus discovered match roster `(hero_id, team)` metadata.
- [ ] **Hero Damage** predicate uses float field `28` (`damage_absorbed`) + `health_lost` and enforces `CCitadelPlayerPawn` on both attacker and victim, `entindex_attacker != entindex_victim`, `attacker_team != victim_team`, and total `>= min_damage`.
- [ ] Unit tests with synthetic `CCitadelUserMessageDamage` fixtures pass for every inclusion (HP damage, shield-only damage, mixed shield+HP damage, Hero-owned summons/turrets, Shiv Bloodletting deferred enemy-Hero damage) and every exclusion (troopers, jungle creeps, Sinner's Sacrifice, Guardians/Walkers/Patron/MidBoss/Sentries, self-damage including Shiv self-replayed NPC bleeds, teammates, sub-1/zero damage, post-death overkill, world/deleted entities).
- [ ] `MatchClock` unit tests verify `effective_tick * tick_interval - m_flGameStartTime` across unpaused playback, a single pause/unpause, and multiple consecutive pauses.
- [ ] Local WSL `#[ignore]` smoke test (`cargo test --release -- --ignored`) parses `135966048.dem` with zero decode errors and verifies the empirically locked **Hero Damage** totals (`17,497` total qualifying events).
- [ ] Zero `.dem` files are added to the repository, and all Tier 1 automated checks pass in CI.
- [ ] Changes are submitted on branch `feat/HDI-005-damage-decoder` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** + **Local WSL `#[ignore]` Replay Smoke Test** on `135966048.dem` (no Deadlock launch required).

### Exact Commands
```bash
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test damage::
cargo test
# Local WSL replay smoke test (requires local build-6895 replay on Windows C: drive):
cargo test --release damage:: -- --ignored --nocapture
```

### Explicit Unit Test Cases (`helper/src/damage.rs`, matching [TEST_PLAN.md](../../TEST_PLAN.md))
1. `includes_enemy_hero_hp_shield_only_and_mixed_damage`: Verifies enemy Hero HP-only (`health_lost > 0, damage_absorbed == 0.0`), shield-only (`health_lost == 0, damage_absorbed == 25.0`), and mixed shield+HP events all emit valid **Hero Damage** events with accurate `damage_total`.
2. `includes_hero_owned_summons_and_shiv_deferred_enemy_damage`: Verifies non-primary `attacker_class` Hero-owned summons/turrets (where `attacker_serializer == "CCitadelPlayerPawn"`) and Shiv Bloodletting deferred enemy-Hero damage are included.
3. `excludes_all_npcs_and_objectives`: Verifies troopers, jungle creeps, Sinner's Sacrifice, Guardians, Walkers, Patron, MidBoss, and Sentries (non-`CCitadelPlayerPawn` attacker or victim) produce `None`.
4. `excludes_self_teammate_subthreshold_overkill_and_deleted_entities`: Verifies self-damage (including Shiv self-replayed NPC bleeds), same-team events, `< min_damage` / `0` damage, post-death overkill (`health_lost == 0 && damage_absorbed == 0.0`), and missing/world entity indices produce `None`.
5. `pause_accurate_game_time_across_single_and_multiple_pauses`: Feeds `MatchClock` ticks before, during, and after 1 pause and 3 cumulative pauses (mirroring `135966048.dem`'s `112.33s` paused time) and asserts exact `game_time_sec` continuity.
6. `smoke_parse_local_replay_135966048` (`#[ignore]`): Parses local `135966048.dem` via `DamageDecoder`, asserting 0 errors, `17,497` qualifying **Hero Damage** events, `832` shield-only events, `53` mixed shield+HP events, and 12 distinct Heroes discovered.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-005-damage-decoder`, runs all commands above (including the local WSL `--ignored` smoke test), opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently (including `--ignored` on local WSL), audits the exact predicate against [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md), and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI](./HDI-001-workspace-scaffold-config-and-ci.md)
- **Blocks**:
  - [HDI-008: Match Source Seam & Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
