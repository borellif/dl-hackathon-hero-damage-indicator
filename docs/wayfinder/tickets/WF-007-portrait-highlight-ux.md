---
id: WF-007
title: "Portrait highlight visual and UX behavior"
parent: MAP
label: wayfinder:grilling
status: open
assignee: null
blocked_by: [WF-005]
blocks: []
---

## Blocked by

- [Local Deadlock Panorama and helper-bridge prototype probe](./WF-005-local-panorama-bridge-probe.md)

## Question

Grounded in the real `citadel_hud_top_bar_player.xml` portrait structure discovered during the local Panorama probe, define the exact **Portrait Highlight** visual and UX behavior for **Spectators** and **Casters**:

1. **Visual styling**: What does the **Portrait Highlight** look like on a top-bar Hero portrait (e.g., border glow, pulse, backdrop tint, corner badge) so it reads instantly on a busy cast without obscuring HP, respawn timers, or ultimate indicators?
2. **Timing & decay**: How long does a **Portrait Highlight** stay active after a **Hero Damage** event, how does continuous damage refresh/extend it, and is there a minimum damage threshold or debounce to avoid visual noise?
3. **Edge cases**: How should the highlight behave on Hero death, brief damage ticks (DoTs), simultaneous teamfights (multiple portraits highlighted at once), and replay seeking/pausing?

## Context from prototype

- Live probe on build `6895` verified attaching overlays from `hud_spectate_bar.xml` directly onto each `CitadelHudTopBarPlayer` card without overriding `citadel_hud_top_bar*.xml`.
- Initial visual feedback from the user during the live probe: avoid a box covering the whole portrait; prefer turning the **soul number box area** (`.SoulsValueContainer`) under the portrait **orange** plus a **3–4px orange border around the portrait circle** (`#HeroImageArea` / `.HeroContentsCoinInnerBorder`).
