---
id: WF-004
title: "Feasibility verdict and architectural direction"
parent: MAP
label: wayfinder:grilling
status: closed
assignee: borellif
blocked_by: [WF-001, WF-002, WF-003]
blocks: []
---

## Blocked by

- [Deadlock client modding surfaces and Panorama UI capabilities](./WF-001-deadlock-client-modding-surfaces.md)
- [Deadlock hero-damage event and source data availability](./WF-002-deadlock-hero-damage-data.md)
- [VAC, sv_pure, and Deadlock modding policy implications](./WF-003-vac-and-modding-policy.md)

## Question

Given the primary-source feasibility research on Deadlock client modding surfaces, hero-damage data availability, and VAC/modding policy:

1. Is an **In-Game Mod** for **Hero Damage** **Portrait Highlights** feasible and VAC-safe—or should we pivot to an **External Overlay**, or close the effort as infeasible?
2. Is **Damage Source Color-Coding** (**Primary Fire Damage** vs. **Ability Damage** / specific abilities) supported by the available data, or should it be cut / deferred?
3. Should the mod run in both **Spectator** view and active gameplay, or must it be restricted (e.g., spectator/replay-only) due to VAC, `sv_pure`, or data-availability constraints?
4. Do we need a small throwaway `wayfinder:prototype` ticket tested on the local Deadlock Steam install to verify the hook end-to-end before graduating the project setup, test plan, showcase plan, and Epic/Story/Spike backlog out of **Not yet specified**?

## Resolution

- **Feasibility verdict**: **Feasible** as a VAC-safe, **Spectator**-only **In-Game Mod**.
- **Architectural direction**:
  - Target an **In-Game Mod** modifying Deadlock's native top-bar Hero portraits (`citadel_hud_top_bar*.xml`).
  - Best case: **Pure In-Game Mod** (only if local Deadlock install inspection confirms native Panorama bindings expose enemy-hero damage).
  - Expected case (**Option A — In-Game Mod + Helper App**): A VAC-safe out-of-process Rust `haste` helper app reading `CCitadelUserMessage_Damage` from live SourceTV broadcasts / `.dem` replays and signaling a thin Panorama `.vjs_c` addon.
  - **External Overlay** (OBS browser source / transparent window) is ruled **out of scope** due to monitor, resolution, HUD-scale, and OBS setup fragility.
  - **Memory reading / DLL injection** is permanently ruled **out of scope** (VAC red line).
- **Scope decisions**:
  - **Spectator-only**: Scoped strictly to **Spectators** and **Casters** (live spectate and replays). Active gameplay is ruled **out of scope** (Fog of War limits and fair-play implications).
  - **MVP trigger only**: Trigger **Portrait Highlight** on any **Hero Damage** (any damage dealt by one Hero to another Hero, excluding troopers, jungle creeps, objectives, self-damage). **Damage Source Color-Coding** is ruled **out of scope** for this effort.
- **Environment & next gate**:
  - Deadlock Steam installation is on Windows at `C:\Program Files (x86)\Steam\steamapps\common\Deadlock` (accessible from WSL at `/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock`).
  - Before locking the final project setup, test plan, hackathon showcase, and Epic/Story/Spike backlog, run two local prototype probes against the Windows install: [Local Deadlock Panorama and helper-bridge prototype probe](./WF-005-local-panorama-bridge-probe.md) and [Local replay and SourceTV haste hero-damage prototype probe](./WF-006-local-haste-hero-damage-probe.md).
- **ADR**: [0001-spectator-only-in-game-mod.md](../../adr/0001-spectator-only-in-game-mod.md).
