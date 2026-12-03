---
id: WF-007
title: "Portrait highlight visual and UX behavior"
parent: MAP
label: wayfinder:grilling
status: closed
assignee: borellif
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

## Resolution

Locked visual and UX specification for the **Portrait Highlight** on top-bar `CitadelHudTopBarPlayer` cards in **Spectator** view:

1. **Visual styling & layering**
   - **Color**: Vivid, high-contrast flame orange (`#FF5A00`) so it pops cleanly against both Team 1 (Amber Hand warm gold) and Team 2 (Sapphire Flame blue).
   - **Circular portrait border**: A **4px solid `#FF5A00` circular border** around the Hero portrait coin (`#HeroImageArea`), leaving the Hero portrait face completely uncovered.
   - **Soul number box**: Fill `.SoulsValueContainer` with `#FF5A00` while active, keeping `#SoulsValue` digits crisp and readable and leaving the Rejuvenator `3px` gold bottom bar, health bar, and `#StatusRow` ultimate/rejuvenator icons intact.
   - **Layering with Kill Streak ("on fire") & Low Health**: While active, the orange 4px circular border sits **above** both the Kill Streak particle glow (`#KillStreakContainer`) and the followed Hero's low-health red flash (`.healthLow` `.HeroContentsCoinBackground`), and the orange soul box takes over the Kill Streak mint-teal soul box fill. Kill Streak flames (`z-index: -1`) continue leaking below the soul box as usual; once the **Portrait Highlight** fades out, stock team / Kill Streak styling is restored cleanly.
   - **Motion**: Steady while active (no pulse/flash so it never competes with stock low-health flashing), followed by a smooth **0.25s fade-out**.

2. **Timing, refresh & trigger threshold**
   - **Hold duration**: **1.0 second** after the latest qualifying **Hero Damage** hit, followed by the **0.25s** fade-out.
   - **Continuous damage / DoTs**: Each new qualifying **Hero Damage** hit resets the 1.0s hold timer so sustained fights and DoTs stay solidly lit without flickering.
   - **MVP trigger threshold**: Any qualifying **Hero Damage** (`>= 1` HP or shield damage dealt by an enemy Hero, excluding troopers, jungle creeps, objectives, and self-damage). A user-configurable minimum damage threshold is explicitly deferred out of MVP as a post-MVP helper-app setting (note for [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md) to keep threshold/duration cleanly parameterized).

3. **Edge cases**
   - **Hero death (`.Dead`)**: Clear the **Portrait Highlight** immediately on death so it never clutters the respawn countdown.
   - **Simultaneous teamfights**: All 12 portraits highlight independently with no cap.
   - **Disconnected Heroes (`.Disconnected`)**: Still highlight if alive in-lane and taking **Hero Damage** (so **Casters** notice a disconnected Hero getting caught).
   - **Pre-game / draft**: Highlights stay inactive prior to match combat.
   - **Replay seeking & pausing**: Clear all active highlights immediately on replay seek/scrub; when a replay is paused (clock stops advancing), clear highlights cleanly once expired rather than leaving them stuck on screen.
