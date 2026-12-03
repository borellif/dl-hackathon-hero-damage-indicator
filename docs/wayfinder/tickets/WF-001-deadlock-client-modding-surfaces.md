---
id: WF-001
title: "Deadlock client modding surfaces and Panorama UI capabilities"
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

What official and community client-side modding surfaces exist for Valve's Deadlock (Source 2 Panorama UI XML/CSS/JS, VPK asset overrides, `gameinfo.gi` / addon mounting, Steam Workshop / Deadlock Mod Manager tooling, client scripting)?

Specifically:
1. How are Deadlock client HUD mods packaged, installed, and loaded by the game?
2. Can a client-side Deadlock mod inject custom styling **and** custom JavaScript/logic into the top-bar Hero portrait HUD, or are mods limited to static CSS/XML/asset overrides?
3. What existing open-source Deadlock HUD mods, Panorama tools, or Source 2 decompilers/compilers (e.g., Source 2 Viewer / ValveResourceFormat) demonstrate what is actually possible today?

## Resolution

- **Full cited report**: Branch `research/deadlock-client-modding-surfaces` (commit `533e4ec`) — view via `git show research/deadlock-client-modding-surfaces:docs/research/deadlock-client-modding-surfaces.md`.
- **Packaging & loading**: Client HUD mods are unsigned Source 2 VPKs (`pak01_dir.vpk`–`pak99_dir.vpk`, lower numbers win) placed in `game/citadel/addons/` and mounted by adding `Game citadel/addons` to `SearchPaths` in `game/citadel/gameinfo.gi`. Matchmaking blocks `-tools` and edits to 7 protected `gameinfo.gi` sections (`Engine2`, `MaterialSystem2`, `NetworkSystem`, `Particles`, `RenderSystem`, `SceneSystem`, `WorldRenderer`), but not `FileSystem`/`SearchPaths` (Steam updates overwrite `gameinfo.gi`).
- **Top-bar Panorama UI**: Hero portraits live in `panorama/layout/citadel_hud_top_bar.xml` and `citadel_hud_top_bar_player.xml` (compiled `.vxml_c` / `.vcss_c` / `.vjs_c`). Community Deadlock HUD mods prove custom Panorama XML, CSS, and compiled `.vjs_c` JS execute in unsigned addons, though `$.AsyncWebRequest` has faced restrictions (some mods use a local IPC bridge) and full `.vxml_c` overrides collide across HUD mods and can break on patches.
- **Tooling**: Inspection via **Source 2 Viewer** (`ValveResourceFormat` / `Source2Viewer-CLI`) and in-game **Panorama Debugger (`F6`)**; compilation via Valve's `resourcecompiler.exe` (via community CSDK wrappers like `Deadlock-Mod-Compiler`/`S2QC`) and `VPKEdit`/`vpkeditcli`.
- **Local-install unknowns to verify if we pursue an In-Game Mod**: Exact top-bar DOM/built-in damage CSS classes, live `.vjs_c` execution on the current patch, and Linux vs. Windows `resourcecompiler.exe` build pipeline.
