---
id: HDI-014
title: "Public Hackathon README.md with Layman Caster Trust Section & 2-Minute Reviewer Walkthrough"
type: story
epic: EPIC-05
status: todo
verification_tier: tier-1
branch: feat/HDI-014-hackathon-readme-and-reviewer-guide
blocked_by: [HDI-012, HDI-013, HDI-015]
blocks: []
---

# HDI-014: Public Hackathon `README.md` with Layman Caster Trust Section & 2-Minute Reviewer Walkthrough

## Context

The root `README.md` is the front door of the hackathon repository (`https://github.com/borellif/dl-hackathon-hero-damage-indicator`, private / proprietary — All Rights Reserved). It must serve two audiences simultaneously without friction:

1. **Spectators & Casters**: Understand the **In-Game Mod** in five seconds from the top-of-page teamfight GIF, trust its local-only VAC-safe architecture in plain English (no networking jargon), and get running in two zero-terminal steps.
2. **Hackathon Reviewers & Engineers**: Evaluate the engineering quality in ~2 minutes—both *without* Deadlock installed and *with* Deadlock installed—via clear links to the 6-module architecture, [ADR 0001](../../adr/0001-spectator-only-in-game-mod.md), [TEST_PLAN.md](../../TEST_PLAN.md), and automated test commands.

[SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) locks the exact 7-section structure, trust-table guarantees, and showcase embeds required for this Story.

## Scope

### In Scope
- Author root `README.md` implementing all 7 sections locked in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md):
  1. **Hero Banner & 1-Line Pitch**: Project title, 1-sentence pitch (VAC-safe **Spectator**-only **In-Game Mod** for Valve's *Deadlock* that applies a **Portrait Highlight** whenever a Hero takes **Hero Damage**), Proprietary (**All Rights Reserved**) license link, and inline embed of `docs/screenshots/hero-teamfight.gif`.
  2. **Why It Exists & Visual Showcase**: Concise 6v6 teamfight clarity problem statement and embedded gallery of `docs/screenshots/before-after-top-bar.png`, `docs/screenshots/layering-killstreak-lowhp.png`, and `docs/screenshots/helper-status-window.png` with 1-line captions.
  3. **2-Step Quick Start (Spectators & Casters)**:
     - Step 1: Download `hero_damage_indicator.vpk` from GitHub Releases → **Deadlock Mod Manager → Mods Library → Add Local Mod** (zero uploads, zero manual `gameinfo.gi` edits).
     - Step 2: Download and double-click `hdi-helper-windows-x64.exe` (`Waiting for Deadlock...` status window), then watch a live match from the Watch tab (`auto` mode) or open/drag-and-drop a `.dem` replay file onto the `.exe`.
  4. **Safety, Privacy & How the Local Server Works (Plain English)**:
     - Plain-English callout + **"What Talks to What?"** traffic table covering: `127.0.0.1:18791`-only local bridge (no inbound network access, no Windows Firewall prompt, zero telemetry/uploads), **Replay Mode = 100% offline**, **Live Spectate Mode = read-only HTTPS `GET`** from `api.deadlock-api.com` and Valve's `steamcontent.com`, and **VAC-Safe & Spectator-Only** guarantees (zero memory reading, zero DLL injection, mounts only inside `hud_spectate_bar.xml`).
     - Verifiable builds & SmartScreen trust box: Proprietary (**All Rights Reserved**) license, GitHub Actions (`windows-latest`) release provenance, `SHA256SUMS.txt` PowerShell/bash verification snippet, and honest explanation of the one-time Windows SmartScreen *"Windows protected your PC"* prompt (*More info → Run anyway*).
  5. **2-Minute Hackathon Reviewer Walkthrough**:
     - **Without Deadlock installed (~2 min)**: Inspect `docs/screenshots/` visuals → review the 6-module architecture, [ADR 0001](../../adr/0001-spectator-only-in-game-mod.md), and [TEST_PLAN.md](../../TEST_PLAN.md) → run `cd helper && cargo test` and `python3 -m unittest discover -s tools/tests`.
     - **With Deadlock installed (~2 min)**: Import `hero_damage_indicator.vpk` via Deadlock Mod Manager → run `hdi-helper-windows-x64.exe` (or `cargo run`) → verify **Portrait Highlights** on enemy **Hero Damage** and zero highlights on troopers/creeps or active play.
  6. **Architecture & Developer Setup**:
     - Compact Mermaid diagram (`flowchart LR`) of the 6 locked modules (**Damage Decoder**, **Match Source** [`ReplayFileAdapter` / `LiveSourceTvAdapter`], **Highlight Engine**, **Hero Resolver**, **Bridge Server**, **Panorama Top-Bar Renderer**).
     - Direct clickable links to `GLOSSARY.md`, `docs/adr/0001-spectator-only-in-game-mod.md`, `docs/TEST_PLAN.md`, `docs/SHOWCASE_PLAN.md`, and `docs/backlog/README.md`.
     - Developer loop commands: WSL Rust checks (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`), `.vpk` compilation (`tools/build_vpk.py`), and fast UI iteration (`tools/mock_bridge.py`).
  7. **Scope, Limitations & Post-MVP Roadmap**:
     - Explicit MVP boundaries (**Spectator**-only, any **Hero Damage** `>= 1` HP/shield, no active-gameplay support).
     - Post-MVP roadmap: **Damage Source Color-Coding** (**Primary Fire Damage** / **Ability Damage** / Melee), configurable threshold/color settings UI, and GameBanana / Deadlock Mod Manager store publishing.
- Add an automated verification test (`tools/tests/test_readme_links.py`) that validates:
  - Root `README.md` exists and contains all 7 required sections.
  - Every relative markdown link and image path in `README.md` resolves to an existing file in the repository.
  - All four `docs/screenshots/*` assets and all canonical planning docs (`GLOSSARY.md`, `docs/adr/0001-spectator-only-in-game-mod.md`, `docs/TEST_PLAN.md`, `docs/backlog/README.md`, `LICENSE`) are referenced.
  - Required trust keywords (`127.0.0.1`, `SHA256SUMS.txt`, `SmartScreen`, `api.deadlock-api.com`, `steamcontent.com`, `All Rights Reserved`) appear in the Safety & Privacy / Licensing sections (and zero `MIT` self-licensing claims).
  - Mermaid code fence syntax avoids unsupported diagram types or HTML tags in node labels.

### Out of Scope
- Editing code in `helper/` or `mod/panorama/`.
- Modifying `.github/workflows/release.yml` (done in `HDI-012`) or recapturing screenshots (done in `HDI-013`).
- Creating external blog posts, GameBanana listings, or Discord announcements.

## Acceptance Criteria

- [ ] Root `README.md` follows the exact 7-section top-to-bottom structure specified in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md).
- [ ] `docs/screenshots/hero-teamfight.gif` is embedded at the top in Section 1, and `before-after-top-bar.png`, `layering-killstreak-lowhp.png`, and `helper-status-window.png` are embedded with clear captions in Section 2.
- [ ] Section 3 provides a zero-terminal 2-step **Spectator**/**Caster** Quick Start referencing the exact release asset names (`hero_damage_indicator.vpk` and `hdi-helper-windows-x64.exe`) and **Deadlock Mod Manager → Mods Library → Add Local Mod**.
- [ ] Section 4 explains `127.0.0.1:18791`, offline replay mode, read-only live spectate `GET` traffic (`api.deadlock-api.com` + `steamcontent.com`), VAC-safe **Spectator**-only boundaries, GitHub Actions build provenance + `SHA256SUMS.txt`, and honest Windows SmartScreen guidance in clear layman's language (reflecting Proprietary — All Rights Reserved licensing with zero MIT self-licensing claims).
- [ ] Section 5 provides a concrete ~2-minute reviewer walkthrough for both *without Deadlock* and *with Deadlock* paths using exact runnable commands from the repository.
- [ ] Section 6 includes a valid Mermaid diagram of the 6 modules, clickable links to `GLOSSARY.md`, `docs/adr/0001-spectator-only-in-game-mod.md`, `docs/TEST_PLAN.md`, and `docs/backlog/README.md`, and accurate developer commands.
- [ ] Section 7 states MVP boundaries and post-MVP roadmap items using exact [GLOSSARY.md](../../../GLOSSARY.md) terminology (no forbidden synonyms).
- [ ] `tools/tests/test_readme_links.py` passes via `python3 -m unittest discover -s tools/tests -v` with zero broken relative links or missing embeds.

## Executable Test Plan

Follow the **Tier 1 (Automated-Only)** rules and the **3-Step Dual-Agent Implementer ↔ Fresh Verifier Protocol** in [TEST_PLAN.md](../../TEST_PLAN.md) and the full `README.md` blueprint in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md):

1. **Automated Test Commands (Implementer & Fresh Verifier)**:
   ```bash
   python3 -m unittest discover -s tools/tests -v
   cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   ```
2. **Manual Reviewer Dry-Run (Fresh Verifier)**:
   - Execute the **Without Deadlock installed (~2 min)** walkthrough from `README.md` verbatim and confirm every command and relative link works out of the box.
   - Audit `README.md` line-by-line against [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) Section 2 and [GLOSSARY.md](../../../GLOSSARY.md) to verify tone, layman clarity for **Casters**, and zero terminology drift.
3. **Dual-Agent Protocol**:
   - **Step 1 (Implementer)**: Authors `README.md` and `tools/tests/test_readme_links.py` on `feat/HDI-014-hackathon-readme-and-reviewer-guide`, runs all tests, pushes, and opens a PR labeled `needs-verification`.
   - **Step 2 (Fresh Verifier, Read-Only)**: In a clean session, checks out the PR branch, runs the automated test suite and the 2-minute walkthrough commands verbatim, audits all 7 sections against [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md), and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
   - **Step 3 (User Merge Gate)**: After `PASS` and green CI, notify `borellif` for review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-012](./HDI-012-github-actions-release-workflow.md) — finalizes `.github/workflows/release.yml`, exact release asset names, and `SHA256SUMS.txt` format documented in `README.md`.
  - [HDI-013](./HDI-013-capture-showcase-media.md) — commits all four `docs/screenshots/` showcase visuals embedded in `README.md` and checked by `test_readme_links.py`.
  - [HDI-015](./HDI-015-in-game-mod-settings-screen.md) — adds the in-game Deadlock Spectator mod settings screen (color wheel, opacity, hold/fade timers, reset to defaults) documented in `README.md`.
- **Blocks**:
  - None (final Story of `EPIC-05` and the hackathon MVP backlog).
