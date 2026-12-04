---
id: WF-009
title: "Test plan and dual-agent verification protocol"
parent: MAP
label: wayfinder:grilling
status: closed
assignee: borellif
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

## Resolution

Locked the **Test Plan & Dual-Agent Verification Protocol** and created the canonical living reference at [docs/TEST_PLAN.md](../../TEST_PLAN.md):

1. **Automated PR Test Gate**: Every code/script/CI PR runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (covering pure **Highlight Engine**, **Damage Decoder** synthetic protobuf fixtures + pause-accurate `#GameTime` math, multi-locale **Hero Resolver**, and ephemeral-port localhost **Bridge Server** tests), and `python3 -m unittest` for VPK v2 packer integrity. A local `#[ignore]` Rust smoke test (`cargo test -- --ignored`) validates real build-6895 parsing against `135966048.dem` in WSL without committing a 394 MB `.dem` to GitHub.
2. **Two-Tier Verification Matrix**:
   - **Tier 1 (Automated-Only)** for pure backend/config/CI/packer Stories (no Deadlock launch required).
   - **Tier 2 (Automated + Local Windows Deadlock)** for Panorama UI, `tools/build_vpk.py`, replay sync, and live SourceTV Stories — covering Scenario A (visual/UX & Kill Streak/low-health layering + active-play inertness via `tools/mock_bridge.py` + `135966048.dem`), Scenario B (full `135966048.dem` replay true-positive / zero-false-positive / pause / seek / swap checks), and Scenario C (live public Watch-tab SourceTV discovery + empirical lead/lag measurement to lock default `sync_offset_ms`).
3. **3-Step Dual-Agent Protocol (Implementer → Read-Only Fresh Verifier → User Merge Gate)**:
   - Implementer builds one Story + unit tests on `feat/<story-id>-<slug>` and opens a PR labeled `needs-verification`.
   - Separate Fresh Verifier (clean context, strictly read-only — never edits code) independently executes the Story's Executable Test Plan, audits seams and VAC/**Spectator**-only safety, and posts a structured `PASS` / `CHANGES REQUESTED` PR report.
   - Once Verifier posts `PASS` and CI is green (plus Tier 2 sign-off when applicable), the user reviews and merges the PR into `main`.
