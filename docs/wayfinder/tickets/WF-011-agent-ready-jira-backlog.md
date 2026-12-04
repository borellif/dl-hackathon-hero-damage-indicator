---
id: WF-011
title: "Agent-ready JIRA backlog in docs/backlog/"
parent: MAP
label: wayfinder:task
status: closed
assignee: borellif
blocked_by: [WF-009, WF-010]
blocks: []
---

## Blocked by

- [Test plan and dual-agent verification protocol](./WF-009-test-plan-and-dual-agent-verification.md)
- [Hackathon sharing and showcase plan](./WF-010-hackathon-sharing-and-showcase-plan.md)

## Question

Author the complete, implementation-ready JIRA-style backlog under `docs/backlog/` (Epics, any remaining Spikes, and single-session testable Stories) covering the full MVP build of the **Hero Damage Portrait Indicator** mod and its hackathon showcase deliverables:

- Align every Story cleanly to the locked 6-**Module** architecture and repo layout from [Project setup, build architecture, and module seams](./WF-008-project-setup-and-architecture.md).
- Require feature-branch PRs (merged by the user) and unit tests wherever possible on every code/script/CI Story.
- Ensure every Story is self-contained for a single agent session and includes: **Context**, **Scope**, **Acceptance Criteria**, **Executable Test Plan** (following the locked Test Plan and Dual-Agent Verification Protocol), and **Blocking Dependencies**.

## Resolution

Authored and independently audited the complete, implementation-ready JIRA-style backlog under [docs/backlog/README.md](../../backlog/README.md) (**5 Epics**, **13 Stories**, **1 Empirical Calibration Spike** — 20 markdown files total):

- **[EPIC-01: Foundation, CI & Build Tooling](../../backlog/epics/EPIC-01-foundation-and-tooling.md)**: `HDI-001` (Rust crate scaffold, pinned `deadlock-api/deadlock-api` `haste`, `Config`, MIT `LICENSE`, CI) and `HDI-002` (`tools/pack_vpk.py`, `tools/build_vpk.py` with `mod/compiled/panorama/` output, `tools/mock_bridge.py`, Python unit tests).
- **[EPIC-02: Core Rust Helper Modules](../../backlog/epics/EPIC-02-core-helper-modules.md)** *(4-way parallel wave after `HDI-001`)*: `HDI-003` (`engine.rs`), `HDI-004` (`heroes.rs`), `HDI-005` (`damage.rs` + `#[ignore]` `135966048.dem` smoke test), `HDI-006` (`bridge.rs` strictly `127.0.0.1`).
- **[EPIC-03: Panorama Top-Bar In-Game Mod](../../backlog/epics/EPIC-03-panorama-top-bar-mod.md)**: `HDI-007` (**Spectator**-only `hud_spectate_bar.xml` override, `#FF5A00` 4px ring & soul box fill, 100ms/250ms bridge, Scenario A Tier 2 verification).
- **[EPIC-04: Match Source Adapters & Caster-Friendly Helper App](../../backlog/epics/EPIC-04-match-sources-and-caster-ux.md)**: `HDI-008` (`MatchSource` seam + `ReplayFileAdapter` + Scenario B), `HDI-009` (`LiveSourceTvAdapter` + mocked HTTP unit tests), `HDI-010` (Spike: live Watch-tab Scenario C verification & `sync_offset_ms` calibration), `HDI-011` (zero-terminal **Caster** status window & unified `auto` mode).
- **[EPIC-05: Release Automation, Showcase Media & Hackathon README](../../backlog/epics/EPIC-05-release-and-hackathon-showcase.md)**: `HDI-012` (`.github/workflows/release.yml` 3-asset Windows bundle + `SHA256SUMS.txt`), `HDI-013` (4 `docs/screenshots/` showcase visuals), `HDI-014` (7-section public hackathon `README.md` with plain-English **Caster** trust section & 2-minute reviewer walkthrough).

Every Story/Spike enforces feature-branch PRs (merged exclusively by the user), unit tests, strict `GLOSSARY.md` terminology, Tier 1 / Tier 2 verification from [docs/TEST_PLAN.md](../../TEST_PLAN.md), and the 3-step **Implementer → Read-Only Fresh Verifier → User Merge Gate** protocol. Verified via programmatic link/frontmatter/DAG checks and an independent read-only fresh-context consistency audit (zero broken links, symmetric DAG, consistent `tier-1`/`tier-2` metadata, and end-to-end `mod/compiled/panorama/` handoff into GitHub Actions release packaging).
