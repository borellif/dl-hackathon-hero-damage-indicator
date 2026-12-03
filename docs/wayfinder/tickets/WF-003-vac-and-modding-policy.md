---
id: WF-003
title: "VAC, sv_pure, and Deadlock modding policy implications"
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

What are the concrete Valve Anti-Cheat (VAC), `sv_pure` / file consistency, and Valve matchmaking / tournament policy implications for each Deadlock modding approach?

Specifically:
1. Which client modification methods (e.g., VPK overrides via `gameinfo.gi`, Panorama CSS/XML/JS modifications, GSI/log reading, memory reading / DLL injection) are safe vs. blocked by Valve vs. risk VAC bans?
2. Does Deadlock enforce file integrity / `sv_pure` differently in matchmaking, private lobbies, live spectating, and replay playback?
3. Because this mod is intended for **Spectators** (including professional **Casters**) and optionally active gameplay, what hard technical or policy constraints must the design respect so users do not risk bans or tournament disqualification?

## Resolution

- **Full cited report**: Branch `research/vac-and-modding-policy` (commit `d1f6cdf`) — view via `git show research/vac-and-modding-policy:docs/research/deadlock-vac-and-policy.md`.
- **Memory reading / DLL injection / hooks = hard red line**: Official Steam Support VAC policy and Valve's Feb 2023 Dota 2 honeypot ban wave (40,000+ accounts permanently banned, including pros) establish zero tolerance for live memory reading or process/DLL hooks. Disqualified for **Spectators**, **Casters**, and players.
- **Out-of-process External Overlays / SourceTV & replay parsing = policy-safest**: Zero VAC risk (never touches game memory or binaries). Note that native GSI does not yet exist in Deadlock, and `.dem` files are post-match (live spectating uses SourceTV HTTP fragments).
- **Client VPK In-Game Mods (`gameinfo.gi` + `citadel/addons`)**: Tolerated today for cosmetic and **Spectator** HUD overrides with no confirmed VAC bans, but no formal Valve guarantee—patches reset `gameinfo.gi`, matchmaking blocks modified `ConVars`, compiled `.vjs_c` mods frequently crash (`FATAL ERROR`) after Panorama updates, and Valve has Source 2 precedent for locking down VPK overrides.
- **Fair-play boundary (Spectator vs. Active Play)**: Custom **Spectator** HUD mods are already used in community tournaments, whereas surfacing map-wide or hidden **Hero Damage** / **Damage Source Color-Coding** during active play risks violating community fair-play rules and Valve's Steam Subscriber Agreement.
