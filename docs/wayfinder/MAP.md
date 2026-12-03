---
id: MAP
title: "Deadlock Hero Damage Indicator — Wayfinder Map"
label: wayfinder:map
status: open
---

# Deadlock Hero Damage Indicator — Wayfinder Map

## Destination

Produce a complete, implementation-ready planning package for the **Hero Damage Portrait Indicator** Deadlock mod (planning only, gated on Deadlock API feasibility):
1. A verified **Deadlock API & Modding Feasibility Verdict** (including VAC / anti-cheat policy implications).
2. A **Project Setup & Architecture Blueprint** for building and developing the mod.
3. A **Test Plan** combining local Deadlock client verification (replays / sandbox / live spectate), automated repo checks, and **separate-agent verification** (one agent implements a Story; a second, fresh agent verifies it).
4. A **Hackathon Sharing & Showcase Plan** for the public GitHub repository under `borellif` (README, install steps, showcase visuals/description for hackathon reviewers).
5. An agent-ready **JIRA-style Epic / Story / Spike backlog** in `docs/backlog/` where every Story is a single-session, testable code unit with Context, Scope, Acceptance Criteria, Executable Test Plan, and Blocking Dependencies.

## Notes

- **Domain**: Deadlock HUD / spectator modding (`GLOSSARY.md` at repo root).
- **Target users**: **Spectators** (both **Casters** and regular in-game viewers), and optionally active gameplay (not required to be spectator-only unless VAC/policy demands it).
- **MVP trigger**: Any **Hero Damage** dealt by one Hero to another Hero (excluding troopers, creeps, objectives, self-damage). **Damage Source Color-Coding** (**Primary Fire Damage** vs. **Ability Damage** / specific abilities) is a conditional tier gated on API feasibility.
- **Repository & Tracker**: Git repo under `borellif` (`dl-hackathon-hero-damage-indicator`). Local markdown Wayfinder tracker in [TRACKER.md](./TRACKER.md); final backlog in `docs/backlog/`.
- **Local environment**: Local Deadlock Steam installation is available for manual/replay/sandbox testing.
- **Standing workflow constraints**:
  - Every downstream planning track is **gated behind** [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md).
  - Final backlog Stories must support a **dual-agent workflow**: an Implementer agent builds the Story, and a **separate Verifier agent** (fresh context) tests it against the Acceptance Criteria and Test Plan.
- **Skills to consult**: `grilling`, `domain-modeling`, `codebase-design` (for architecture & Story seams), `research` (for primary-source investigations).

## Decisions so far

<!-- Index: one line per closed ticket, linking to the ticket that holds the detail -->

- [Deadlock client modding surfaces and Panorama UI capabilities](./tickets/WF-001-deadlock-client-modding-surfaces.md): Unsigned `citadel/addons` VPKs mounted via `gameinfo.gi` can override top-bar Panorama XML/CSS and run compiled `.vjs_c` JS, though `.vjs_c` overrides are patch-fragile and `$.AsyncWebRequest` may require a local bridge.
- [Deadlock hero-damage event and source data availability](./tickets/WF-002-deadlock-hero-damage-data.md): `CCitadelUserMessage_Damage` (ID 300) provides exact Hero-to-Hero damage and Bullet/Ability/Melee + `ability_id` attribution; no native GSI or client combat log exists, while live SourceTV HTTP broadcasts + Rust `haste` can decode all-12-hero damage for **Spectators**/**Casters** (driving an **External Overlay** or localhost-bridged **In-Game Mod**).
- [VAC, sv_pure, and Deadlock modding policy implications](./tickets/WF-003-vac-and-modding-policy.md): Memory reading/DLL hooks are a hard VAC red line; out-of-process SourceTV/replay tools carry zero VAC risk, and client VPK **Spectator** HUDs are tolerated today (no guaranteed permanence; active-play telemetry advantages cross fair-play lines).

## Not yet specified

<!-- In-scope fog of war toward the destination; graduates into tickets after Feasibility Verdict -->

- **Visual & UX Design for Portrait Highlights**: Highlight styling, timing/decay, overlapping damage from multiple attackers, and color palette for **Damage Source Color-Coding** (if feasible).
- **Project Setup & Build Architecture**: Repository structure, build/packaging pipeline, module seams (`codebase-design`), and local dev loop against the Deadlock Steam install.
- **Test Plan & Dual-Agent Verification Protocol**: Deterministic replay/sandbox scenarios, automated unit/build test harness, and the concrete handoff/verification protocol between Implementer and separate Verifier agents.
- **Hackathon Sharing & Showcase Plan**: Public GitHub repo (`borellif`) structure, demo visuals (screenshots/GIFs/clips), mod description, and reviewer walkthrough.
- **Agent-Ready JIRA Backlog (`docs/backlog/`)**: Epics, Spikes, and single-session testable Stories tailored to the chosen architecture.

## Out of scope

<!-- Consciously ruled out of this effort; never graduates -->

- **Public GameBanana / Deadlock Mod Manager release**: Deferred out of this effort; the hackathon repository will be shared publicly on GitHub under `borellif` for hackathon reviewers, not published to GameBanana yet.
- **Full production mod implementation**: Wayfinding stops at the implementation-ready planning package and backlog (only tiny throwaway feasibility prototypes are permitted if needed to prove a hook).
