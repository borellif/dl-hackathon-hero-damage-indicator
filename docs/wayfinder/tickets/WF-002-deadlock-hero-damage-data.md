---
id: WF-002
title: "Deadlock hero-damage event and source data availability"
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

What live match, HUD, or telemetry data does Deadlock expose to client-side UI or external tools for detecting **Hero Damage**?

Specifically:
1. Does Deadlock's Panorama UI (or client game events / netprops / panel classes / JS bindings) expose when a Hero takes **Hero Damage** specifically from another Hero—and distinguish it from trooper, jungle creep, objective, or self-damage?
2. Can that data distinguish **Primary Fire Damage** (M1 / weapon) vs. **Ability Damage** (or identify the specific ability)?
3. Does Deadlock expose CS2/Dota 2-style Game State Integration (GSI), console combat logs, demo/replay parsing streams, or any live match API that could power an **External Overlay** if in-game Panorama logic cannot see damage sources?
4. Are there differences in data availability between **Spectator** view (live spectate / replays) and active gameplay?
