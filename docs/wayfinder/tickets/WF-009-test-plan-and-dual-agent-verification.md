---
id: WF-009
title: "Test plan and dual-agent verification protocol"
parent: MAP
label: wayfinder:grilling
status: open
assignee: null
blocked_by: [WF-008]
blocks: [WF-011]
---

## Blocked by

- [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md)

## Blocks

- [Agent-ready JIRA backlog in docs/backlog/](./WF-011-agent-ready-jira-backlog.md)

## Question

Define the complete **Test Plan** and **Dual-Agent Verification Protocol** for the locked Option A architecture (**In-Game Mod** + Rust `hdi-helper` app):

1. **Automated unit & build tests (PR gate)**: Specify the exact unit test suites and CI checks required on every code/script/CI pull request — covering the pure **Highlight Engine**, **Damage Decoder** predicate, **Hero Resolver**, **Bridge Server**, `tools/pack_vpk.py` / `tools/build_vpk.py`, and Rust `fmt` / `clippy` / `test`.
2. **Local Deadlock client verification scenarios**: Define deterministic end-to-end verification tests on the local Windows Deadlock installation (`135966048.dem` replay, `citadel_botmatch_6v6_spectator.cfg` bot spectate, and live SourceTV spectate), including:
   - True-positive **Hero Damage** highlights (HP hits, shield-only hits, Hero-owned summons/turrets, Shiv deferred enemy-Hero damage) and zero false positives (troopers, jungle creeps, objectives, self-damage, teammates).
   - Visual & UX checks from [Portrait highlight visual and UX behavior](./WF-007-portrait-highlight-ux.md) (4px `#FF5A00` circular ring above Kill Streak fire & low-health red glow, `#FF5A00` `.SoulsValueContainer` with flames leaking below, 1.0s hold + 0.25s fade-out, `.Dead` / seek / pause clearing, uncapped teamfights, active-play inertness).
   - Empirical measurement of live SourceTV client-vs-helper lead/lag and tuning of `sync_offset_ms`.
3. **Dual-agent Implementer ↔ Verifier protocol**: Lock the exact handoff, isolation, and sign-off workflow where an Implementer agent builds a Story on a feature branch with unit tests and opens a PR, and a separate fresh Verifier agent independently verifies Acceptance Criteria and the Executable Test Plan before the user merges the PR.
