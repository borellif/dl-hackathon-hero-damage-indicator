---
id: EPIC-05
title: "Release Automation, Showcase Media & Hackathon README"
type: epic
status: todo
stories: [HDI-012, HDI-013, HDI-015, HDI-014]
---

# EPIC-05: Release Automation, Showcase Media & Hackathon README

## Goal

Ship a trustworthy, zero-friction public hackathon release of the **Hero Damage Portrait Indicator** **Spectator**-only **In-Game Mod** under `borellif/dl-hackathon-hero-damage-indicator`. By the end of this Epic, **Spectators** and **Casters** can install the `.vpk` and run a verifiable GitHub Actions-built Windows helper in two zero-terminal steps, and hackathon reviewers can evaluate the project in under two minutes with or without Deadlock installed.

## Showcase & Release Alignment

Every deliverable in this Epic maps directly to the locked contracts in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md), [TEST_PLAN.md](../../TEST_PLAN.md), and [GLOSSARY.md](../../../GLOSSARY.md):

- **Automated Release Provenance (`HDI-012`)**: GitHub Actions (`.github/workflows/release.yml`) builds `hdi-helper-windows-x64.exe` on `windows-latest`, validates/packages `hero_damage_indicator.vpk`, and publishes `SHA256SUMS.txt` alongside both binaries on `v*` tags (with a safe `workflow_dispatch` dry-run mode).
- **In-Game Showcase Visuals (`HDI-013`)**: Captures all four locked visual assets in `docs/screenshots/` (`hero-teamfight.gif` ≤ 10 MB, `before-after-top-bar.png`, `layering-killstreak-lowhp.png`, and `helper-status-window.png`) demonstrating real `#FF5A00` **Portrait Highlight** behavior on **Hero Damage** and zero-terminal **Caster** usability.
- **Public Hackathon `README.md` (`HDI-014`)**: Publishes the 7-section repository homepage combining the visual showcase, 2-step Deadlock Mod Manager local import + helper quick start, plain-English **Caster** safety/privacy/local-server trust section, 2-minute reviewer walkthrough, 6-module architecture diagram, and post-MVP roadmap.

## Included Stories

| ID | Title | Type | Verification Tier | Branch | Blocked By |
| --- | --- | --- | --- | --- | --- |
| [HDI-012](../stories/HDI-012-github-actions-release-workflow.md) | GitHub Actions Windows Release Workflow & SHA-256 Checksums | Story | Tier 1 | `feat/HDI-012-github-actions-release-workflow` | `HDI-002`, `HDI-011` |
| [HDI-013](../stories/HDI-013-capture-showcase-media.md) | Capture & Optimize Hackathon Showcase Visuals (`docs/screenshots/`) | Story | Tier 2 | `feat/HDI-013-capture-showcase-media` | `HDI-011` |
| [HDI-015](../stories/HDI-015-in-game-mod-settings-screen.md) | In-Game Deadlock Spectator Mod Settings Screen (Color Wheel, Opacity, Hold & Fade Timers) | Story | Tier 2 | `feat/HDI-015-in-game-mod-settings-screen` | `HDI-013` |
| [HDI-014](../stories/HDI-014-hackathon-readme-and-reviewer-guide.md) | Public Hackathon `README.md` with Layman Caster Trust Section & 2-Minute Reviewer Walkthrough | Story | Tier 1 | `feat/HDI-014-hackathon-readme-and-reviewer-guide` | `HDI-012`, `HDI-013`, `HDI-015` |

## Epic Exit Criteria

- [ ] `.github/workflows/release.yml` passes automated schema/bundle validation and dry-run verification, producing `hdi-helper-windows-x64.exe`, `hero_damage_indicator.vpk`, and `SHA256SUMS.txt` on `v*` tags.
- [ ] All four showcase visual assets in `docs/screenshots/` are committed, verified against real Deadlock **Spectator** output from `135966048.dem`, and pass the automated presence + GIF ≤ 10 MB size check.
- [ ] Root `README.md` implements all 7 sections of [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md), uses canonical [GLOSSARY.md](../../../GLOSSARY.md) language, and passes automated relative link and image-embed verification.
- [ ] All three Stories (`HDI-012`, `HDI-013`, `HDI-014`) have been verified via the 3-step Dual-Agent Protocol in [TEST_PLAN.md](../../TEST_PLAN.md) and merged to `main` by the user.
