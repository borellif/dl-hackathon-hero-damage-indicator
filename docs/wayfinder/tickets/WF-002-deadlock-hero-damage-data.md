---
id: WF-002
title: "Deadlock hero-damage event and source data availability"
parent: MAP
label: wayfinder:research
status: closed
assignee: research-subagent
blocked_by: []
blocks: [WF-004]
---

## Blocks

- [Feasibility verdict and architectural direction](./WF-004-feasibility-verdict.md)

## Question

What live match, HUD, or telemetry data does Deadlock expose to client-side UI or external tools for detecting **Hero Damage**?

Specifically:
1. Does Deadlock's Panorama UI (or client game events / netprops / panel classes / JS bindings) expose when a Hero takes **Hero Damage** specifically from another Hero—and distinguish it from trooper, jungle creep, objective, or self-damage?
2. Can that data distinguish **Primary Fire Damage** (M1 / weapon) vs. **Ability Damage** (or identify the specific ability)?
3. Does Deadlock expose CS2/Dota 2-style Game State Integration (GSI), console combat logs, demo/replay parsing streams, or any live match API that could power an **External Overlay** if in-game Panorama logic cannot see damage sources?
4. Are there differences in data availability between **Spectator** view (live spectate / replays) and active gameplay?

## Resolution

- **Full cited report**: Branch `research/deadlock-hero-damage-data` (commit `2d96113`) — view via `git show research/deadlock-hero-damage-data:docs/research/deadlock-hero-damage-data.md`.
- **Full Hero Damage & source attribution exists in Source 2 protobufs**: `CCitadelUserMessage_Damage` (`k_EUserMsg_Damage`, ID `300`) carries `entindex_attacker`, `entindex_victim`, `attacker_class`, `victim_class`, `entindex_inflictor`, `entindex_ability`, `ability_id`, `citadel_type` (`CITADEL_DAMAGETYPE_BULLET`, `CITADEL_DAMAGETYPE_ABILITY`, `CITADEL_DAMAGETYPE_MELEE`), `damage`, `health_lost`, `damage_absorbed`, and post-damage HP/shields—sufficient for both **Hero Damage** isolation and **Damage Source Color-Coding**.
- **No GSI and no client combat log**: Deadlock has no CS2/Dota 2-style Game State Integration (GSI), and `citadel_combatlog_file` is `sv`/`devonly`.
- **Panorama JS vs. SourceTV broadcast stream**: Deadlock's `client.dll` does not expose Dota 2 Custom Games' `Entities`/`Players` JS singletons, so pure Panorama JS likely cannot read cross-hero damage sources natively. However, live SourceTV HTTP broadcasts (`steamcontent.com/tv/...` via `api.deadlock-api.com` or custom `tv_broadcast_url` / `hltv-relay`) and `.dem` replays can be decoded with Rust `haste` (`features = ["broadcast", "deadlock"]`) to drive either an **External Overlay** or a localhost-bridged **In-Game Mod**.
- **Spectator vs. active play**: SourceTV broadcasts/replays include global `CCitadelUserMessage_Damage` for all 12 heroes (with anti-ghosting delay on official live broadcasts), whereas active gameplay is Fog-of-War / PVS-culled.
- **Local-install unknowns to verify**: `cl_panorama_script_help` / `dump_panorama_events` output in `-dev -console`, current `citadel_hud_top_bar*.vxml_c` bindings, whether localhost HTTP/IPC from Panorama `.vjs_c` works on the latest patch, `haste` classification of edge-case abilities/procs on a real `.dem` replay, and `[HLTV Broadcast]` tick-sync logging.
