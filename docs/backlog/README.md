# Deadlock Hero Damage Indicator — Implementation Backlog

Agent-ready JIRA-style backlog for implementing the **Hero Damage Portrait Indicator**, a VAC-safe **Spectator**-only **In-Game Mod** for Valve's *Deadlock* (`Option A`: Rust `hdi-helper` + thin Panorama VPK). Every Story is scoped to a single focused session with explicit module seams, unit tests, Acceptance Criteria, an Executable Test Plan, and blocking dependencies.

## Canonical Planning Documents

Read these authoritative references before starting any Story or Verification pass:

- [GLOSSARY.md](../../GLOSSARY.md) — Mandatory domain terminology (**Hero Damage**, **Portrait Highlight**, **Spectator**, **Caster**, **In-Game Mod**, **External Overlay**) and terms to avoid.
- [ADR 0001 — Spectator-Only In-Game Mod Architecture](../adr/0001-spectator-only-in-game-mod.md) — Locked Option A architectural decision and non-negotiable VAC / fair-play boundaries.
- [docs/TEST_PLAN.md](../TEST_PLAN.md) — Automated PR test gate, Tier 1 vs. Tier 2 verification matrix, local Deadlock scenarios, and the 3-step Dual-Agent Protocol.
- [docs/SHOWCASE_PLAN.md](../SHOWCASE_PLAN.md) — 7-section `README.md` blueprint, `docs/screenshots/` media specifications, MIT license, and 3-asset GitHub Release bundle.
- [docs/wayfinder/MAP.md](../wayfinder/MAP.md) — Full research and decision history leading up to this backlog.

---

## Dependency Graph & Parallel Execution Waves

After `HDI-001` lands, **five Stories (`HDI-002` through `HDI-006`) fan out in parallel**. Later, once `HDI-011` lands, **two release/showcase Stories (`HDI-012` and `HDI-013`) run in parallel** before converging on the final `README.md` Story (`HDI-014`).

```mermaid
flowchart LR
    HDI001["HDI-001: Scaffold, Config & CI"]

    subgraph ParallelCore["Parallel Wave 1 (5-Way Fan-Out)"]
        HDI002["HDI-002: VPK Packer, Builder & Mock Bridge"]
        HDI003["HDI-003: Highlight Engine"]
        HDI004["HDI-004: Hero Resolver"]
        HDI005["HDI-005: Damage Decoder"]
        HDI006["HDI-006: Bridge Server"]
    end

    HDI007["HDI-007: Panorama Spectator Mod (Tier 2)"]
    HDI008["HDI-008: Match Source Seam & Replay Adapter (Tier 2)"]
    HDI009["HDI-009: Live SourceTV Adapter"]
    HDI010["HDI-010: Spike - Live SourceTV Calibration (Tier 2)"]
    HDI011["HDI-011: Caster Status Window & Auto Mode (Tier 2)"]

    subgraph ParallelShowcase["Parallel Wave 2 (2-Way Fan-Out)"]
        HDI012["HDI-012: Windows Release Workflow & SHA-256"]
        HDI013["HDI-013: Capture Showcase Media (Tier 2)"]
    end

    HDI015["HDI-015: In-Game Mod Settings Screen (Tier 2)"]
    HDI014["HDI-014: Public Hackathon README & Reviewer Guide"]

    HDI001 --> HDI002
    HDI001 --> HDI003
    HDI001 --> HDI004
    HDI001 --> HDI005
    HDI001 --> HDI006

    HDI002 --> HDI007

    HDI003 --> HDI008
    HDI004 --> HDI008
    HDI005 --> HDI008
    HDI006 --> HDI008
    HDI007 --> HDI008

    HDI008 --> HDI009
    HDI009 --> HDI010
    HDI010 --> HDI011

    HDI002 --> HDI012
    HDI011 --> HDI012
    HDI011 --> HDI013

    HDI012 --> HDI014
    HDI013 --> HDI015
    HDI015 --> HDI014
```

---

## Epics

| ID | Epic | Stories | Primary Outcome |
| --- | --- | --- | --- |
| [EPIC-01](./epics/EPIC-01-foundation-and-tooling.md) | Foundation, CI & Build Tooling | `HDI-001`, `HDI-002` | Rust crate scaffold, `Config`, MIT license, CI gate, Python VPK v2 packer, Panorama builder, and mock bridge. |
| [EPIC-02](./epics/EPIC-02-core-helper-modules.md) | Core Rust Helper Modules | `HDI-003`, `HDI-004`, `HDI-005`, `HDI-006` | Four independent deep Rust modules (`engine`, `heroes`, `damage`, `bridge`) with full unit & integration test suites. |
| [EPIC-03](./epics/EPIC-03-panorama-top-bar-mod.md) | Panorama Top-Bar In-Game Mod | `HDI-007` | **Spectator**-only `hud_spectate_bar.xml` override applying `#FF5A00` **Portrait Highlights** over the localhost bridge. |
| [EPIC-04](./epics/EPIC-04-match-sources-and-caster-ux.md) | Match Source Adapters & Caster-Friendly Helper App | `HDI-008`, `HDI-009`, `HDI-010`, `HDI-011` | `MatchSource` seam, local replay adapter, live SourceTV auto-discovery & calibration, and zero-terminal **Caster** status window. |
| [EPIC-05](./epics/EPIC-05-release-and-hackathon-showcase.md) | Release Automation, Showcase Media & Hackathon README | `HDI-012`, `HDI-013`, `HDI-015`, `HDI-014` | GitHub Actions Windows release bundle (`SHA256SUMS.txt`), `docs/screenshots/` showcase visuals, in-game Spectator mod settings screen, and public hackathon `README.md`. |

---

## Complete Stories & Spikes

| ID | Title | Epic | Type | Tier | Branch | Blocked By |
| --- | --- | --- | --- | --- | --- | --- |
| [HDI-001](./stories/HDI-001-workspace-scaffold-config-and-ci.md) | Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI | [EPIC-01](./epics/EPIC-01-foundation-and-tooling.md) | Story | Tier 1 | `feat/HDI-001-workspace-scaffold-config-ci` | None |
| [HDI-002](./stories/HDI-002-vpk-packer-builder-and-mock-bridge.md) | Python VPK v2 Packer, Panorama Compiler Script & Mock Bridge Tool | [EPIC-01](./epics/EPIC-01-foundation-and-tooling.md) | Story | Tier 1 | `feat/HDI-002-vpk-packer-builder-mock-bridge` | `HDI-001` |
| [HDI-003](./stories/HDI-003-highlight-engine.md) | Pure Highlight Engine State Machine (`helper/src/engine.rs`) | [EPIC-02](./epics/EPIC-02-core-helper-modules.md) | Story | Tier 1 | `feat/HDI-003-highlight-engine` | `HDI-001` |
| [HDI-004](./stories/HDI-004-hero-resolver.md) | Multi-Locale Hero Resolver (`helper/src/heroes.rs`) | [EPIC-02](./epics/EPIC-02-core-helper-modules.md) | Story | Tier 1 | `feat/HDI-004-hero-resolver` | `HDI-001` |
| [HDI-005](./stories/HDI-005-damage-decoder.md) | Haste Hero Damage Decoder & Pause-Accurate Clock (`helper/src/damage.rs`) | [EPIC-02](./epics/EPIC-02-core-helper-modules.md) | Story | Tier 1 | `feat/HDI-005-damage-decoder` | `HDI-001` |
| [HDI-006](./stories/HDI-006-localhost-bridge-server.md) | Localhost HTTP Bridge Server (`helper/src/bridge.rs`) | [EPIC-02](./epics/EPIC-02-core-helper-modules.md) | Story | Tier 1 | `feat/HDI-006-localhost-bridge-server` | `HDI-001` |
| [HDI-007](./stories/HDI-007-panorama-spectator-hud-mod.md) | Spectator-Only Panorama Top-Bar Highlight Mod (`mod/panorama/`) | [EPIC-03](./epics/EPIC-03-panorama-top-bar-mod.md) | Story | Tier 2 | `feat/HDI-007-panorama-spectator-hud-mod` | `HDI-002` |
| [HDI-008](./stories/HDI-008-match-source-seam-and-replay-adapter.md) | Match Source Seam & Local Replay Adapter (`helper/src/source/replay.rs`) | [EPIC-04](./epics/EPIC-04-match-sources-and-caster-ux.md) | Story | Tier 2 | `feat/HDI-008-match-source-replay-adapter` | `HDI-003`, `HDI-004`, `HDI-005`, `HDI-006`, `HDI-007` |
| [HDI-009](./stories/HDI-009-live-sourcetv-adapter.md) | Live SourceTV Auto-Discovery & Rolling Buffer Adapter (`helper/src/source/live.rs`) | [EPIC-04](./epics/EPIC-04-match-sources-and-caster-ux.md) | Story | Tier 1 | `feat/HDI-009-live-sourcetv-adapter` | `HDI-008` |
| [HDI-010](./stories/HDI-010-spike-live-sourcetv-sync-calibration.md) | Spike: Live SourceTV Watch-Tab Verification & `sync_offset_ms` Calibration | [EPIC-04](./epics/EPIC-04-match-sources-and-caster-ux.md) | Spike | Tier 2 | `feat/HDI-010-live-sourcetv-sync-calibration` | `HDI-009` |
| [HDI-011](./stories/HDI-011-caster-status-window-and-auto-mode.md) | Zero-Terminal Caster Status Window & Unified `auto` Mode UX | [EPIC-04](./epics/EPIC-04-match-sources-and-caster-ux.md) | Story | Tier 2 | `feat/HDI-011-caster-status-window-auto-mode` | `HDI-010` |
| [HDI-012](./stories/HDI-012-github-actions-release-workflow.md) | GitHub Actions Windows Release Workflow & SHA-256 Checksums | [EPIC-05](./epics/EPIC-05-release-and-hackathon-showcase.md) | Story | Tier 1 | `feat/HDI-012-github-actions-release-workflow` | `HDI-002`, `HDI-011` |
| [HDI-013](./stories/HDI-013-capture-showcase-media.md) | Capture & Optimize Hackathon Showcase Visuals (`docs/screenshots/`) | [EPIC-05](./epics/EPIC-05-release-and-hackathon-showcase.md) | Story | Tier 2 | `feat/HDI-013-capture-showcase-media` | `HDI-011` |
| [HDI-015](./stories/HDI-015-in-game-mod-settings-screen.md) | In-Game Deadlock Spectator Mod Settings Screen (Color Wheel, Opacity, Hold & Fade Timers) | [EPIC-05](./epics/EPIC-05-release-and-hackathon-showcase.md) | Story | Tier 2 | `feat/HDI-015-in-game-mod-settings-screen` | `HDI-013` |
| [HDI-014](./stories/HDI-014-hackathon-readme-and-reviewer-guide.md) | Public Hackathon `README.md` with Layman Caster Trust Section & 2-Minute Reviewer Walkthrough | [EPIC-05](./epics/EPIC-05-release-and-hackathon-showcase.md) | Story | Tier 1 | `feat/HDI-014-hackathon-readme-and-reviewer-guide` | `HDI-012`, `HDI-013`, `HDI-015` |

---

## Agent Execution Quick-Start

Every code, script, CI, media, or documentation Story follows the standing **PR + Unit-Testing Rule** and the **3-Step Dual-Agent Protocol** defined in [docs/TEST_PLAN.md](../TEST_PLAN.md). No agent grades its own work.

### For Implementer Agents (Step 1)
1. Pick a Story whose `blocked_by` dependencies are all merged on `main`.
2. Create the Story's exact feature branch (`feat/<story-id>-<short-slug>`) from latest `main`.
3. Stay strictly inside the Story's **In Scope** section and locked module seams; write thorough unit/integration tests for every new or modified behavior.
4. Run the full automated gate before pushing:
   - Rust (`helper/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (plus `cargo test -- --ignored` locally when touching replay parsing).
   - Python (`tools/`): `python3 -m unittest discover -s tools/tests -v`.
5. Push the branch and open a GitHub PR labeled `needs-verification` containing: changed files, Story link, Acceptance Criteria checklist, and verbatim automated test results.

### For Read-Only Fresh Verifier Agents (Step 2)
1. Start in a **fresh conversation session** with zero shared history from the Implementer.
2. Read only the target Story file, [GLOSSARY.md](../../GLOSSARY.md), [docs/TEST_PLAN.md](../TEST_PLAN.md) (and [docs/SHOWCASE_PLAN.md](../SHOWCASE_PLAN.md) for `EPIC-05`), and the PR diff/branch.
3. **Never edit files on the PR branch.**
4. Independently check out the PR branch, run every command in the Story's **Executable Test Plan**, and coordinate any **Tier 2** local Windows Deadlock walkthrough with the user.
5. Audit Acceptance Criteria coverage, module seam cleanliness, unit test quality, and VAC-safe **Spectator**-only invariants (`127.0.0.1`-only bind, zero memory reading, zero active-play hooks).
6. Post a structured Verification Report on the PR (`PASS` or `CHANGES REQUESTED`, commands run, item-by-item Acceptance Criteria matrix, and exact findings if changes are needed).

### User Merge Gate (Step 3)
- Once the Fresh Verifier posts **`PASS`**, GitHub Actions CI is green, and any Tier 2 local Deadlock checks are signed off, notify `borellif` that the PR is ready for review and merge. Only the user merges PRs into `main`.
