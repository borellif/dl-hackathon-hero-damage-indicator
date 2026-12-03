---
id: WF-006
title: "Local replay and SourceTV haste hero-damage prototype probe"
parent: MAP
label: wayfinder:prototype
status: open
assignee: borellif
blocked_by: []
blocks: [WF-008]
---

## Blocks

- [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md)

## Question

Build a minimal throwaway Rust `haste` (`features = ["broadcast", "deadlock"]`) probe tested against a real `.dem` replay from `C:\Program Files (x86)\Steam\steamapps\common\Deadlock\game\citadel\replays\` and a live SourceTV broadcast to determine:

1. **Accurate Hero Damage filtering**: Inspect real `CCitadelUserMessage_Damage` events to confirm the exact fields (`entindex_attacker`, `entindex_victim`, `attacker_class`, `victim_class`, `health_lost`, `damage_absorbed`, `damage`) needed to isolate **Hero Damage** (enemy Hero → Hero, including shields, excluding troopers, jungle creeps, objectives, and self-damage) and map each victim entity reliably to its top-bar portrait slot (team + player slot / hero ID).
2. **Live broadcast discovery & tick sync**: Verify how the helper app can discover the active match's SourceTV broadcast URL (e.g., via `[HLTV Broadcast]` console output / `con_logfile` or `api.deadlock-api.com`) and synchronize emitted **Hero Damage** events with the local **Spectator** client's current playback tick (for both live spectate and `.dem` replays) with acceptable latency.
