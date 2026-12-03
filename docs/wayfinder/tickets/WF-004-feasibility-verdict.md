---
id: WF-004
title: "Feasibility verdict and architectural direction"
parent: MAP
label: wayfinder:grilling
status: open
assignee: null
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
