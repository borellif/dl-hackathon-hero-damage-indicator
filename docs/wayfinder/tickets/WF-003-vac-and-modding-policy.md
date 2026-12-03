---
id: WF-003
title: "VAC, sv_pure, and Deadlock modding policy implications"
parent: MAP
label: wayfinder:research
status: open
assignee: null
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
