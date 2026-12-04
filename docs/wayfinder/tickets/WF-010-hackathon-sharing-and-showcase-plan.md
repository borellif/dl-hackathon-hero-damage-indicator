---
id: WF-010
title: "Hackathon sharing and showcase plan"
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

Define the **Hackathon Sharing & Showcase Plan** for the public GitHub repository (`https://github.com/borellif/dl-hackathon-hero-damage-indicator`) targeting hackathon reviewers, **Spectators**, and professional **Casters**:

1. **README structure & layman-friendly trust section**: Define the exact top-level `README.md` outline, including a crystal-clear layman explanation of:
   - What the mod does and why it exists for **Spectators** and **Casters**.
   - How the local server inside `hdi-helper.exe` works in plain English (listens strictly on `127.0.0.1` on the user's own PC; nothing external can connect in; zero personal data or telemetry ever sent out; **100% offline** in replay mode; read-only downloads of public match streams from `api.deadlock-api.com` + Valve's `steamcontent.com` in live spectate mode; zero memory reading / VAC-safe).
   - **Caster** trust guarantees (100% open source, automated GitHub Actions release builds with SHA-256 checksums, honest one-time SmartScreen note, and a 1-command "Build from source yourself" path).
2. **Zero-friction setup & usage guide**: Step-by-step installation via **Deadlock Mod Manager → Mods Library → Add Local Mod** (zero upload, zero manual `gameinfo.gi` edits) + double-clicking `hdi-helper.exe` (`auto` mode + `.dem` drag-and-drop).
3. **Showcase visuals (`docs/screenshots/`) & reviewer walkthrough**: Specify the exact screenshots and animated GIFs/clips to capture in `docs/screenshots/` (e.g., teamfight multi-highlight, Kill Streak + low-health layering, replay demo, before/after comparison) and a 2-minute hackathon reviewer walkthrough.

## Resolution

Locked the **Hackathon Sharing & Showcase Plan** and recorded the canonical specification in [docs/SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md):

1. **7-Section `README.md` Blueprint (Spectator / Caster First, Reviewer Second)**:
   - Hero banner + 1-line pitch (`docs/screenshots/hero-teamfight.gif` inline at top) → Why It Exists & Visual Showcase → 2-Step Quick Start (**Deadlock Mod Manager → Mods Library → Add Local Mod** + double-click `hdi-helper-windows-x64.exe`) → Plain-English Safety, Privacy & Local Server Trust section (`127.0.0.1`-only bind, zero uploads/telemetry/firewall prompt, **100% offline** in Replay mode, read-only public match download from `api.deadlock-api.com` + Valve's `steamcontent.com` in Live Spectate, VAC-safe zero memory reading, GitHub Actions provenance + `SHA256SUMS.txt` + honest SmartScreen note + 1-command `cargo build --release`) → 2-Minute Hackathon Reviewer Walkthrough (both *without* and *with* Deadlock installed) → 6-**Module** Mermaid architecture & developer guide → Scope, Limitations & Post-MVP Roadmap.
2. **4-Asset Showcase Visuals Set in `docs/screenshots/`** (GIFs capped at ≤ 10 MB for reliable GitHub inline rendering):
   - `hero-teamfight.gif` (5–8s real teamfight multi-highlight clip from `135966048.dem`)
   - `before-after-top-bar.png` (stock vs. modded top-bar comparison)
   - `layering-killstreak-lowhp.png` (close-up of `#FF5A00` 4px ring over Kill Streak fire & low-health glow + `#FF5A00` soul box with flames leaking below)
   - `helper-status-window.png` (clean double-clicked `hdi-helper.exe` status window)
3. **GitHub Release Bundle & License**:
   - MIT `LICENSE` at repo root.
   - Tagged GitHub Releases (`release.yml`) publish exactly 3 GitHub Actions-built assets: `hdi-helper-windows-x64.exe`, `hero_damage_indicator.vpk`, and `SHA256SUMS.txt`.
4. **Canonical Reference**: Created [docs/SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) alongside [docs/TEST_PLAN.md](../../TEST_PLAN.md) so the Showcase/README/Release Stories in `docs/backlog/` reference one authoritative spec.
