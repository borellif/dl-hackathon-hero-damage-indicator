---
id: WF-005
title: "Local Deadlock Panorama and helper-bridge prototype probe"
parent: MAP
label: wayfinder:prototype
status: closed
assignee: borellif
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

## Resolution

Verified live against the local Windows Deadlock installation (`ClientVersion=6895`, `VersionDate=Dec 01 2026`, `C:\Program Files (x86)\Steam\steamapps\common\Deadlock`) using a throwaway compiled Panorama addon (`hdi_probe_pak99_dir.vpk`) loaded via **Deadlock Mod Manager** ("Add Local Mod", zero upload) and tested on saved replay `135966048.dem`.

1. **Native top-bar DOM & bindings — Option A (Helper App + Thin Panorama VPK) is confirmed required**
   - Extracted and decompiled stock `citadel_hud_top_bar.vxml_c`, `citadel_hud_top_bar_team.vxml_c`, `citadel_hud_top_bar_player.vxml_c`, `citadel_hud_top_bar.vcss_c`, `hud.vxml_c`, `hud_spectate_bar.vxml_c`, and `citadel_hud_combat_log.vxml_c` via `Source2Viewer-CLI 21.2`.
   - Stock Deadlock has **zero** in-match HUD JS files and exposes **no** built-in "taking **Hero Damage**" state on `CitadelHudTopBarPlayer` (only `.healthLow`, `.Dead`, `.Disconnected`, `.KillStreak`, `.SpectatorTarget`, `.LocalPlayer`, `.UltimateCooldownReady`). `CitadelHudCombatLog` is a bulk-request UI panel (`CitadelClientMsg_RequestBulkCombatLog`), not a live per-tick feed.
   - **Clean Spectator-only injection seam verified:** Instead of overriding the complex `citadel_hud_top_bar*.xml` files, overriding only the 60-line `hud_spectate_bar.xml` and guarding on HUD root classes (`spec_mode`, `TeamSpectator`, `replay_playback`) keeps the script completely inert in active play, avoids conflicts with other top-bar mods, and dynamically attaches overlays onto `#TopBar` → `#TeamFriendly` / `#TeamEnemy` → `#PlayersContainer` → each `CitadelHudTopBarPlayer` (`#HeroImageArea` and `.SoulsValueContainer`).

2. **Windows compilation, VPK packing & DMM local install — verified end-to-end**
   - Deadlock ships `resourcecompiler.dll` without standalone `resourcecompiler.exe`. Compiling `.xml` → `.vxml_c`, `.css` → `.vcss_c`, and `.js` → `.vjs_c` succeeded in `<1s` (`4 compiled, 0 failed`) from WSL using `C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe -f -r` (note: Windows interop from WSL requires `cd` to a non-UNC Windows path and `< /dev/null` on stdin).
   - A 50-line Python VPK v2 packer produced a valid single-file `pak99_dir.vpk` verified by `Source2Viewer-CLI --vpk_list` and accepted directly by **Deadlock Mod Manager → Add Local Mod** (no upload, no manual `gameinfo.gi` editing required for users).

3. **Zero-certificate localhost helper bridge — proven live on ClientVersion 6895**
   - Local `panorama.dll` explicitly confirms `$.AsyncWebRequest` is disabled (`ERROR: AsyncWebRequest has been removed.`).
   - **Proven working channel (`Image.SetImage` + `ImageLoaded`):**
     - **Downlink (Helper App → Panorama):** 12 hidden 2×2 `<Image>` panels polling `http://127.0.0.1:18791/slot/{0..11}?t={seq}` over plain HTTP (zero TLS certificates, zero Steam restart). Returning `200 OK` (1×1 PNG) fires `ImageLoaded` and activates the **Portrait Highlight** via `BLoadLayout` CSS class `.HdiActive`; returning `404` leaves it inactive. Confirmed visually in replay `135966048.dem` with rotating dummy slots.
     - **Uplink (Panorama → Helper App):** A 13th hidden `<Image>` heartbeat to `/heartbeat?clock=<#GameTime>&slots=<n>&heroes=<comma-list>&t=<seq>` cleanly delivered the exact live match clock (`0:01`, `0:02`, …) and all 12 top-bar Hero names in exact left-to-right slot order (including live Hero swap updates between `0:01` and `0:02`), with **no `-condebug` required**.
   - **Visual design feedback forwarded to [Portrait highlight visual and UX behavior](./WF-007-portrait-highlight-ux.md):** User noted that the probe's rectangular box covered the portrait; preferred direction is turning the **soul number box** (`.SoulsValueContainer`) orange plus a **3–4px orange circular border** around the Hero portrait coin (`#HeroImageArea` / `.HeroContentsCoinInnerBorder`).

4. **Throwaway probe artifacts (outside production code):**
   - Scratch source, VPK packer, and localhost probe server kept in conversation scratch (`probe_mod/`, `pack_vpk.py`, `probe_server.py`, `probe_server.log`); dummy server stopped after live verification.
