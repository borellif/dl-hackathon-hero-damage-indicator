---
id: WF-005
title: "Local Deadlock Panorama and helper-bridge prototype probe"
parent: MAP
label: wayfinder:prototype
status: open
assignee: null
blocked_by: []
blocks: [WF-007, WF-008]
---

## Blocks

- [Portrait highlight visual and UX behavior](./WF-007-portrait-highlight-ux.md)
- [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md)

## Question

Inspect the local Windows Deadlock installation (`C:\Program Files (x86)\Steam\steamapps\common\Deadlock`) and run a minimal throwaway prototype to determine the exact **In-Game Mod** hook:

1. **Native top-bar DOM & bindings**: Extract and decompile `citadel_hud_top_bar*.vxml_c`, `.vcss_c`, and stock `.vjs_c`/`.vts_c` from `game/citadel/pak01_dir.vpk` (via `Source2Viewer-CLI`), inspect stock `gameinfo.gi`, and check `-dev -console` (`cl_panorama_script_help`, `dump_panorama_events`, `F6` Panorama Inspector) in a replay. Does Deadlock natively expose **Hero Damage** (attacker Hero vs. NPC) to Panorama UI, or does it only show health bar changes?
2. **Windows compilation & VPK pipeline**: Verify what compiler/packing tools (`resourcecompiler.exe` / CSDK / `VPKEdit`) are needed on Windows to compile a minimal modified `citadel_hud_top_bar` `.vxml_c` + `.vcss_c` + `.vjs_c` into `game/citadel/addons/pak01_dir.vpk` and load it cleanly in **Spectator** / replay mode.
3. **Helper-app bridge**: If native Panorama cannot detect **Hero Damage** on its own, prove a working local communication channel from a localhost helper app into Panorama `.vjs_c` on the current Deadlock patch (testing `$.AsyncWebRequest` / `fetch` vs. local IPC such as BabelTower's `BTIPC` pattern) by toggling a test CSS class on a top-bar Hero portrait in-game.
