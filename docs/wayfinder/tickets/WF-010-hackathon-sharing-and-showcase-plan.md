---
id: WF-010
title: "Hackathon sharing and showcase plan"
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

Define the **Hackathon Sharing & Showcase Plan** for the public GitHub repository (`https://github.com/borellif/dl-hackathon-hero-damage-indicator`) targeting hackathon reviewers, **Spectators**, and professional **Casters**:

1. **README structure & layman-friendly trust section**: Define the exact top-level `README.md` outline, including a crystal-clear layman explanation of:
   - What the mod does and why it exists for **Spectators** and **Casters**.
   - How the local server inside `hdi-helper.exe` works in plain English (listens strictly on `127.0.0.1` on the user's own PC; nothing external can connect in; zero personal data or telemetry ever sent out; **100% offline** in replay mode; read-only downloads of public match streams from `api.deadlock-api.com` + Valve's `steamcontent.com` in live spectate mode; zero memory reading / VAC-safe).
   - **Caster** trust guarantees (100% open source, automated GitHub Actions release builds with SHA-256 checksums, honest one-time SmartScreen note, and a 1-command "Build from source yourself" path).
2. **Zero-friction setup & usage guide**: Step-by-step installation via **Deadlock Mod Manager → Mods Library → Add Local Mod** (zero upload, zero manual `gameinfo.gi` edits) + double-clicking `hdi-helper.exe` (`auto` mode + `.dem` drag-and-drop).
3. **Showcase visuals (`docs/screenshots/`) & reviewer walkthrough**: Specify the exact screenshots and animated GIFs/clips to capture in `docs/screenshots/` (e.g., teamfight multi-highlight, Kill Streak + low-health layering, replay demo, before/after comparison) and a 2-minute hackathon reviewer walkthrough.
