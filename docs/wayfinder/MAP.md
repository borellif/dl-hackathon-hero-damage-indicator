---
id: MAP
title: "Deadlock Hero Damage Indicator — Wayfinder Map"
label: wayfinder:map
status: closed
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
- **Target users**: Strictly **Spectators** (both **Casters** and regular in-game viewers in live spectate and replays).
- **MVP trigger**: Any **Hero Damage** dealt by one Hero to another Hero (excluding troopers, creeps, objectives, self-damage).
- **Repository & Tracker**: Public GitHub repo `borellif/dl-hackathon-hero-damage-indicator`. Local markdown Wayfinder tracker in [TRACKER.md](./TRACKER.md); final backlog in `docs/backlog/`.
- **Local environment**: Windows + WSL; local Deadlock Steam installation at `C:\Program Files (x86)\Steam\steamapps\common\Deadlock` (`/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock`).
- **Standing workflow constraints**:
  - Architecture is locked to Option A: VAC-safe **Spectator**-only **In-Game Mod** (thin `hud_spectate_bar.xml` Panorama VPK installed via Deadlock Mod Manager local import + Rust `hdi-helper` app across 6 deep modules; [ADR 0001](../adr/0001-spectator-only-in-game-mod.md)).
  - **PR & unit-testing rule**: All new code, script, and CI changes must go on feature branches with unit tests wherever possible and open as PRs for user review and merge (Wayfinder planning doc updates commit directly to `main`).
  - Final backlog Stories must support a **dual-agent workflow**: an Implementer agent builds the Story on a feature branch with unit tests and opens a PR, and a **separate Verifier agent** (fresh context) tests it against the Acceptance Criteria and Test Plan before merge.
- **Skills to consult**: `grilling`, `domain-modeling`, `codebase-design` (for architecture & Story seams), `research` (for primary-source investigations).

## Decisions so far

<!-- Index: one line per closed ticket, linking to the ticket that holds the detail -->

- [Deadlock client modding surfaces and Panorama UI capabilities](./tickets/WF-001-deadlock-client-modding-surfaces.md): Unsigned `citadel/addons` VPKs mounted via `gameinfo.gi` can override top-bar Panorama XML/CSS and run compiled `.vjs_c` JS, though `.vjs_c` overrides are patch-fragile and `$.AsyncWebRequest` may require a local bridge.
- [Deadlock hero-damage event and source data availability](./tickets/WF-002-deadlock-hero-damage-data.md): `CCitadelUserMessage_Damage` (ID 300) provides exact Hero-to-Hero damage and Bullet/Ability/Melee + `ability_id` attribution; no native GSI or client combat log exists, while live SourceTV HTTP broadcasts + Rust `haste` can decode all-12-hero damage for **Spectators**/**Casters** (driving an **External Overlay** or localhost-bridged **In-Game Mod**).
- [VAC, sv_pure, and Deadlock modding policy implications](./tickets/WF-003-vac-and-modding-policy.md): Memory reading/DLL hooks are a hard VAC red line; out-of-process SourceTV/replay tools carry zero VAC risk, and client VPK **Spectator** HUDs are tolerated today (no guaranteed permanence; active-play telemetry advantages cross fair-play lines).
- [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md): Feasible as a VAC-safe, **Spectator**-only **In-Game Mod** (expected Option A: `haste` SourceTV/replay helper app + Panorama VPK top-bar mod; pure Panorama if local probe finds native bindings), MVP = any **Hero Damage** only; gated next on two local Windows prototype probes ([ADR 0001](../adr/0001-spectator-only-in-game-mod.md)).
- [Local Deadlock Panorama and helper-bridge prototype probe](./tickets/WF-005-local-panorama-bridge-probe.md): Confirmed Option A required (`$.AsyncWebRequest` removed, no native Hero Damage UI state); proved live on build 6895 via `hud_spectate_bar.xml` **Spectator**-only injection, `C:\Reduced_CSDK_13` compile + Python VPK v2 + DMM local import, and zero-cert `Image.SetImage`/`ImageLoaded` two-way localhost bridge (12-slot highlight downlink + `#GameTime` & 12-hero roster uplink).
- [Portrait highlight visual and UX behavior](./tickets/WF-007-portrait-highlight-ux.md): Vivid flame orange (`#FF5A00`) 4px circular portrait ring (above low-health/fire layers, Hero face uncovered) + orange soul box fill (`.SoulsValueContainer`, letting Kill Streak flames leak below); steady for **1.0s** after last hit (resetting on each hit) with **0.25s** fade-out; triggers on any **Hero Damage** (`>= 1` HP/shield, threshold deferred to post-MVP setting); clears on `.Dead`, replay seek, and replay pause; uncapped in teamfights; active on alive disconnected Heroes, off in pre-game/draft.
- [Local replay and SourceTV haste hero-damage prototype probe](./tickets/WF-006-local-haste-hero-damage-probe.md): Proved `deadlock-api/deadlock-api` `haste` + updated `valveprotos` on build 6895 (`135966048.dem` 39-min replay parsed in 9.06s; live SourceTV 3s fragments decoded in real time); locked exact Hero-agnostic **Hero Damage** predicate (including shields via new float field 28, Hero-owned summons, and Shiv deferred Hero damage; zero NPC/self/teammate false positives), `m_nHeroID` → Panorama `/heartbeat` roster slot mapping, pause-accurate `#GameTime` sync, and zero-`-condebug` broadcast auto-discovery via `api.deadlock-api.com`.
- [Project setup, build architecture, and module seams](./tickets/WF-008-project-setup-and-architecture.md): Locked Option A 6-module deep architecture (**Damage Decoder**, **Match Source** with `ReplayFileAdapter` + `LiveSourceTvAdapter`, pure **Highlight Engine**, **Hero Resolver**, **Bridge Server**, **Panorama Top-Bar Renderer** at 100ms poll / 250ms heartbeat), `Config` struct (`min_damage`, `hold_ms`, `sync_offset_ms`, `port`), repo layout with `docs/screenshots/`, WSL-native Rust + GitHub Actions `windows-latest` `.exe` + `tools/build_vpk.py` DMM local import, transparent zero-terminal **Caster** UX, and feature-branch PR + unit-test rule; graduated Test Plan, Showcase Plan, and Backlog tickets.
- [Test plan and dual-agent verification protocol](./tickets/WF-009-test-plan-and-dual-agent-verification.md): Created canonical [docs/TEST_PLAN.md](../TEST_PLAN.md) locking the automated PR test gate (`cargo fmt/clippy/test` + `unittest` + local `#[ignore]` replay smoke test), Tier 1 automated vs. Tier 2 local Windows Deadlock verification scenarios (visual/layering, full replay, live SourceTV lead/lag), and the 3-step Implementer → read-only Fresh Verifier → User Merge PR protocol.
- [Hackathon sharing and showcase plan](./tickets/WF-010-hackathon-sharing-and-showcase-plan.md): Created canonical [docs/SHOWCASE_PLAN.md](../SHOWCASE_PLAN.md) locking the 7-section `README.md` blueprint (with plain-English **Caster** local-server & network trust transparency and 2-minute reviewer walkthrough), 4 showcase assets in `docs/screenshots/` (GIF ≤ 10 MB), MIT `LICENSE`, and 3-asset GitHub Actions release bundle (`hdi-helper-windows-x64.exe`, `hero_damage_indicator.vpk`, `SHA256SUMS.txt`).
- [Agent-ready JIRA backlog in docs/backlog/](./tickets/WF-011-agent-ready-jira-backlog.md): Authored and independently audited the complete agent-ready backlog in [docs/backlog/README.md](../backlog/README.md) (5 Epics, 13 Stories, 1 Calibration Spike aligned to the 6 **Modules**, PR + unit-test rules, Tier 1/Tier 2 verification in [docs/TEST_PLAN.md](../TEST_PLAN.md), and showcase specs in [docs/SHOWCASE_PLAN.md](../SHOWCASE_PLAN.md)), completing the Wayfinder Destination.

## Not yet specified

<!-- All in-scope items have graduated into concrete tickets! -->

## Out of scope

<!-- Consciously ruled out of this effort; never graduates -->

- **Active-gameplay support**: Ruled out in [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md); active play is Fog-of-War restricted and Hero-only top-bar cues leak hidden enemy ambushes.
- **Damage Source Color-Coding**: Ruled out for MVP in [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md); MVP triggers **Portrait Highlight** on any **Hero Damage** only.
- **External Overlay (OBS Browser Source / transparent desktop window)**: Ruled out in [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md) as too finicky across OBS setups, monitor sizes, and UI scales; we are building a true Deadlock **In-Game Mod**.
- **Memory reading / DLL injection**: Permanently ruled out in [Feasibility verdict and architectural direction](./tickets/WF-004-feasibility-verdict.md) due to VAC / Game Ban risk.
- **Public GameBanana / Deadlock Mod Manager release**: Deferred out of this effort; the hackathon repository will be shared publicly on GitHub under `borellif` for hackathon reviewers, not published to GameBanana yet.
- **Full production mod implementation**: Wayfinding stops at the implementation-ready planning package and backlog (only tiny throwaway feasibility prototypes are permitted if needed to prove a hook).
