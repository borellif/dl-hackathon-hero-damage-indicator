---
id: WF-008
title: "Project setup, build architecture, and module seams"
parent: MAP
label: wayfinder:grilling
status: open
assignee: null
blocked_by: [WF-005, WF-006]
blocks: []
---

## Blocked by

- [Local Deadlock Panorama and helper-bridge prototype probe](./WF-005-local-panorama-bridge-probe.md)
- [Local replay and SourceTV haste hero-damage prototype probe](./WF-006-local-haste-hero-damage-probe.md)

## Question

Using the verified results of the local Panorama/bridge probe and the `haste` hero-damage probe (and applying `codebase-design` deep-module vocabulary), lock the implementation architecture for the repository:

1. **Final architecture**: Confirm Pure **In-Game Mod** vs. **In-Game Mod + Helper App** (Option A), and define the exact module seams (e.g., damage-event decoder/filter, tick-sync/stream reader, local bridge transport, Panorama top-bar renderer, VPK build/packaging script).
2. **Repository & toolchain layout**: Define the directory structure, language/runtime choices, Windows/WSL build workflow (including how `resourcecompiler.exe` and `VPKEdit` are invoked and how `gameinfo.gi` setup is handled safely), and local developer iteration loop.
3. **Downstream planning readiness**: Confirm what information is now clear enough to graduate the **Test Plan & Dual-Agent Verification Protocol**, **Hackathon Sharing & Showcase Plan**, and **Agent-Ready JIRA Backlog (`docs/backlog/`)** into concrete tickets.
