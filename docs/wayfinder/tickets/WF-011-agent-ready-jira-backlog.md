---
id: WF-011
title: "Agent-ready JIRA backlog in docs/backlog/"
parent: MAP
label: wayfinder:task
status: open
assignee: null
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
