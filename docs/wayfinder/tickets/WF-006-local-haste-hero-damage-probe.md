---
id: WF-006
title: "Local replay and SourceTV haste hero-damage prototype probe"
parent: MAP
label: wayfinder:prototype
status: closed
assignee: borellif
blocked_by: []
blocks: [WF-008]
---

## Blocks

- [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md)

## Question

Build a minimal throwaway Rust `haste` (`features = ["broadcast", "deadlock"]`) probe tested against a real `.dem` replay from `C:\Program Files (x86)\Steam\steamapps\common\Deadlock\game\citadel\replays\` and a live SourceTV broadcast to determine:

1. **Accurate Hero Damage filtering**: Inspect real `CCitadelUserMessage_Damage` events to confirm the exact fields (`entindex_attacker`, `entindex_victim`, `attacker_class`, `victim_class`, `health_lost`, `damage_absorbed`, `damage`) needed to isolate **Hero Damage** (enemy Hero → Hero, including shields, excluding troopers, jungle creeps, objectives, and self-damage) and map each victim entity reliably to its top-bar portrait slot (team + player slot / hero ID).
2. **Live broadcast discovery & tick sync**: Verify how the helper app can discover the active match's SourceTV broadcast URL (e.g., via `[HLTV Broadcast]` console output / `con_logfile` or `api.deadlock-api.com`) and synchronize emitted **Hero Damage** events with the local **Spectator** client's current playback tick (for both live spectate and `.dem` replays) with acceptable latency.

## Resolution

Verified empirically against both the local Deadlock build `6895` replay (`135966048.dem`, 394 MB, 39m07s) and a live Valve SourceTV HTTP broadcast (`http://dist1-ord1.steamcontent.com/tv/148218876_1656322215`) using a throwaway Rust probe compiled natively in WSL (`rustc 1.100.1`, `cargo 1.100.1`, vendored `protoc`).

1. **Parser crate requirement (`deadlock-api/deadlock-api`, NOT upstream `blukai/haste`)**
   - Upstream `blukai/haste` (`d2cdbf2c`) **fails** on build `6895` replays (`unknown char ,` in `haste_vartype`) and uses older `valveprotos` whose `damage_absorbed` reads deprecated field `10` (always `0`, silently dropping all shield-only hits).
   - **`deadlock-api/deadlock-api` (`rev = 602b7a26`, package `haste`, `features = ["async"]`)** compiles cleanly with `prost 0.14`, includes Valve's late-2026 multi-arg template / 64-tps / live-broadcast `DemStop` fixes, and exposes the live float `damage_absorbed` field (`28`).
   - Release build parsed the entire 39-minute `135966048.dem` end-to-end in **9.06 seconds** (`73,148` `CCitadelUserMessage_Damage` events, 0 errors).

2. **Exact Hero Damage filter predicate (zero special-case ability exclusions)**
   - Decode `CitadelUserMessageIds::KEUserMsgDamage` (`300`) into `CCitadelUserMessageDamage`, resolving entity serializer names from `CDemoClassInfo` and `m_iTeamNum` (`2` = Amber Hand, `3` = Sapphire Flame):
     ```rust
     victim_serializer == "CCitadelPlayerPawn"
     && attacker_serializer == "CCitadelPlayerPawn"
     && msg.entindex_attacker() != msg.entindex_victim()
     && attacker_team != victim_team
     && (msg.health_lost() as f32 + msg.damage_absorbed()) >= 1.0 // field 20 + float field 28
     ```
   - **Confirmed inclusions (user-approved):**
     - All enemy Hero → Hero HP hits (`16,612`), shield/barrier-only hits (`832`), and mixed shield+HP hits (`53`) = **17,497** valid hits in `135966048.dem`.
     - **Hero-owned summons & turrets** (e.g., McGinnis turrets, Graves skeletons): included by checking `attacker_serializer == "CCitadelPlayerPawn"` without requiring `attacker_class == 1`.
     - **Shiv's Bloodletting deferred enemy-Hero damage** (`Shiv_Defer_Damage` where an opposing Hero is credited): **kept included** (user decision); self-replayed NPC damage from Bloodletting is already automatically excluded by `entindex_attacker != entindex_victim`.
   - **Confirmed exclusions (zero false positives in `135966048.dem`):** self-damage (`2,827`), teammate heals/buffs (`754`), sub-1/zero damage (`1,381`), post-death overkill (`41`), troopers (`1,580`), jungle creeps (`1,617`), Sinner's Sacrifice (`185`), Guardians/Walkers/Patron/MidBoss/Sentries (`863`), world/deleted entities (`88`), and all Hero → non-Hero damage (`23,000+`).

3. **Victim-to-top-bar slot mapping**
   - Entity `entindex_victim` → `CCitadelPlayerPawn.m_CCitadelHeroComponent.m_spawnedHero.m_nHeroID` → internal `hero_*` key → display name from the local Deadlock install (`game/citadel/resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_<lang>.txt`) → matched against the live left-to-right 12-hero roster already streamed by Panorama's `/heartbeat?heroes=...` uplink.
   - Matching via live `/heartbeat` avoids static lane/slot desyncs (confirmed in `135966048.dem` that `m_nAssignedLane` resets to `0` mid-match and players swap lanes/heroes). Non-English localization robustness (reading active client locale or an unlocalized hero token from Panorama) to be finalized in [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md).

4. **Pause-accurate `#GameTime` sync & live SourceTV broadcast discovery**
   - **Exact `#GameTime` formula (verified across 3 real pauses totaling `112.33s` in `135966048.dem`):**
     - `effective_tick = if paused && pause_start_tick > 0 { pause_start_tick - total_paused_ticks } else { net_tick - total_paused_ticks }`
     - `game_time_sec = effective_tick * tick_interval - m_flGameStartTime` (using `CnetMsgTick.tick`, `ctx.tick_interval() = 1/64`, and `CCitadelGameRulesProxy.m_pGameRules`).
   - **Local `.dem` replay sync:** Pre-index the full `.dem` (~9s) into a sorted `Vec<(f32, HeroDamageEvent)>` keyed by `game_time_sec` for instant O(log n) lookup across forward/backward seeks, pauses, and `demo_timescale`, driven by Panorama `/heartbeat?clock=<#GameTime>` with sub-second interpolation anchored on each 1s clock transition.
   - **Live SourceTV auto-discovery & streaming (zero `-condebug` required):**
     - Public, no-API-key `https://api.deadlock-api.com/v1/matches/active` (150 active matches with `players[].hero_id`, `team`, `match_id`) + `/v1/matches/live/urls` (62 active `steamcontent.com/tv/<match_id>_<salt>` URLs) lets the helper auto-discover the spectated match by matching the 12-hero roster from Panorama `/heartbeat` (with optional `console.log` fallback if present).
     - Live 15-second broadcast test decoded 3.00s CDN fragments (`64 tps`, `192` ticks/fragment) in real time (**238** valid **Hero Damage** hits, including 7 shield-only hits). A ~20–30s rolling `game_time_sec` ring buffer drained against `/heartbeat?clock=<#GameTime>` smooths 3s CDN chunking; exact client-vs-helper lead/lag will be verified in the live spectate Test Plan.

5. **Throwaway probe artifacts (outside production code):**
   - Scratch Cargo project, source, and live broadcast sample log kept in conversation scratch (`haste_probe/Cargo.toml`, `haste_probe/src/main.rs`, `haste_probe/broadcast_148218876_output.txt`); git working tree kept completely clean of prototype code.
