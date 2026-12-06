---
id: HDI-011
title: "Zero-Terminal Caster Status Window & Unified auto Mode UX"
type: story
epic: EPIC-04
status: done
verification_tier: tier-2
branch: "feat/HDI-011-caster-status-window-auto-mode"
blocked_by:
  - HDI-010
blocks:
  - HDI-012
  - HDI-013
---

# HDI-011: Zero-Terminal Caster Status Window & Unified `auto` Mode UX

## Context

Most Deadlock **Spectators** and **Casters** should never have to open PowerShell, pass CLI flags, or guess whether the helper is running. Per [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md), double-clicking `hdi-helper.exe` on Windows should open a clean, lightweight, zero-terminal status window running in unified `auto` mode — automatically switching between live SourceTV spectating and offline local `replays/*.dem` playback based on Panorama's `/heartbeat` uplink — while preserving full headless CLI mode (`--headless`, `--replay`, `--broadcast`) for WSL development and automated testing.

This Story completes `EPIC-04` and unblocks release packaging ([HDI-012](./HDI-012-github-actions-release-workflow.md)) and hackathon showcase capture ([HDI-013](./HDI-013-capture-showcase-media.md)).

## Scope

### In Scope

- **Unified `auto` Mode Orchestrator (Pure, Unit-Testable State Machine)**:
  - Decouple session orchestration & status transitions from GUI rendering so the entire state machine is unit-testable in WSL/CI without a Windows display server.
  - States & transitions driven by Panorama `/heartbeat` events and `MatchSource` outcomes:
    - `WaitingForDeadlock` (`Waiting for Deadlock...` — bridge listening on `127.0.0.1:<port>`, no recent heartbeat).
    - `DiscoveringMatch` (`Connected to Deadlock — locating match...` — heartbeat received with 12-hero roster).
    - `WatchingLive { match_id }` (`Watching live match` — matched via `LiveSourceTvAdapter`).
    - `IndexingReplay { filename }` → `LoadedReplay { filename }` (`Loaded replay (100% offline)` — matched via newest-first `ReplayFileAdapter` opening-snapshot scan or explicit `--replay` / `.dem` drag-and-drop).
    - `Error { message }` (clear, actionable non-technical status such as `Port 18791 is already in use` or `No matching live broadcast or local replay found yet — retrying...`).
  - **Seamless Match Switching**: When a **Spectator** leaves a replay or live match (heartbeat stops / roster changes), cleanly tears down the previous adapter, resets active highlights, and returns to `WaitingForDeadlock` or immediately discovers the new match.
  - **Discovery Order in `auto` Mode**: When a 12-hero roster arrives in `auto` mode, checks live SourceTV discovery (`api.deadlock-api.com`) and local `replays/*.dem` (newest-first opening-snapshot scan) cleanly without blocking the localhost HTTP bridge, never making outbound internet requests when explicitly launched in replay mode (`--replay` or `.dem` drag-and-drop).
- **Zero-Terminal Windows Status Window**:
  - When `hdi-helper.exe` is double-clicked on Windows (or a `.dem` file is dropped onto `hdi-helper.exe`), launches a compact native status window with no visible console terminal (`#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]` or equivalent clean Windows GUI entrypoint that still supports CLI stdout/stderr when `--headless` is passed).
  - Displays:
    - Current human-readable status (`Waiting for Deadlock...`, `Watching live match`, `Loaded replay (100% offline)`, etc.).
    - Active local bridge indicator (`Local bridge active on 127.0.0.1:18791`).
    - Current match / replay filename (when active) and a concise hint (`Close this window to stop`).
  - Closing the status window cleanly cancels any active `MatchSource`, shuts down the `127.0.0.1:18791` bridge server, and exits with code `0`.
- **Headless CLI Mode Preserved**:
  - `--headless` forces terminal-only logging (default on Linux/WSL) so WSL dev workflows, CI, and power users keep full scriptable CLI support alongside `--replay <path>`, positional `<file.dem>`, `--broadcast <url>`, `--port`, `--sync-offset-ms`, and `--config`.

### Out of Scope

- Settings/preferences editor UI (post-MVP; configuration stays via CLI flags and optional `hdi.toml`).
- System tray background daemonization or auto-start on Windows login.
- GitHub Actions release workflow packaging ([HDI-012](./HDI-012-github-actions-release-workflow.md)).

## Acceptance Criteria

- [ ] Unified `auto` mode and status-window state machine is cleanly separated from GUI rendering and thoroughly covered by Tier 1 unit tests (`WaitingForDeadlock` → live match, `WaitingForDeadlock` → local replay, explicit `.dem` drag-and-drop offline mode, match exit/roster change teardown, and port-conflict/error recovery).
- [ ] Double-clicking `hdi-helper.exe` on Windows opens a clean zero-terminal status window showing live status (`Waiting for Deadlock...` → `Watching live match` / `Loaded replay (100% offline)`), the active `127.0.0.1:18791` indicator, and exits cleanly when closed.
- [ ] Dragging and dropping a `.dem` file onto `hdi-helper.exe` launches the status window directly in offline replay mode (`Loaded replay (100% offline)`) with zero outbound network calls.
- [ ] Unified `auto` mode works seamlessly in local Windows Deadlock for **both** a live public Watch-tab match and a local `replays/*.dem` replay (including switching from one to the other without restarting `hdi-helper.exe`).
- [ ] Headless CLI mode (`--headless`, `--replay`, `--broadcast`) continues working cleanly in WSL and CI.
- [ ] All Tier 1 automated checks pass (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`), and Windows target compiles cleanly (`x86_64-pc-windows-msvc` in CI or local Windows build).
- [ ] Implemented on branch `feat/HDI-011-caster-status-window-auto-mode`, opened as a GitHub PR labeled `needs-verification`, verified `PASS` by a Fresh Verifier agent, and merged exclusively by the user.

## Executable Test Plan

### 1. Tier 1 Automated Checks

Run from `helper/` in WSL:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Required state-machine and CLI unit tests:
1. Initial state is `WaitingForDeadlock` with bridge endpoint `127.0.0.1:<port>` displayed.
2. Receiving a `/heartbeat` 12-hero roster in `auto` mode transitions to `WatchingLive` when live discovery succeeds, or `LoadedReplay` when local `replays/*.dem` opening-snapshot matches.
3. Launching with positional `<file.dem>` or `--replay <path>` skips live discovery completely (100% offline) and transitions directly to `IndexingReplay` → `LoadedReplay`.
4. Heartbeat timeout / match exit or new 12-hero roster cleanly tears down the active adapter and transitions back to `WaitingForDeadlock` / `DiscoveringMatch`.
5. Bind failure on `127.0.0.1:18791` surfaces a clear non-panicking `Error` status message.
6. CLI flag parser accepts `--headless`, `--replay`, positional `.dem`, `--broadcast`, `--port`, `--sync-offset-ms`, and `--config`.

### 2. Tier 2 Local Windows Deadlock Verification

Test the compiled Windows `hdi-helper.exe` alongside the active VPK in Deadlock Mod Manager:

1. **Double-Click & Live Watch-Tab `auto` Mode**:
   - Double-click `hdi-helper.exe` in Windows Explorer (confirm zero raw terminal window appears).
   - Verify window displays `Waiting for Deadlock...` and `127.0.0.1:18791`.
   - Open Deadlock's **Watch** tab and spectate a live match → confirm status updates to `Watching live match` and **Portrait Highlights** trigger accurately.
2. **Match Switch → Local Replay `auto` Mode (No Restart)**:
   - Leave the live match → confirm status returns cleanly to `Waiting for Deadlock...`.
   - Load saved replay `135966048.dem` → confirm `auto` mode discovers the local replay, transitions to `Loaded replay (100% offline)`, and highlights trigger accurately.
3. **`.dem` Drag-and-Drop**:
   - Close the status window (verify `hdi-helper.exe` exits completely in Task Manager and releases port `18791`).
   - Drag `135966048.dem` onto `hdi-helper.exe` → confirm status window opens directly in offline replay mode and syncs with Deadlock.
4. **Headless CLI Sanity Check (WSL)**:
   - Run `cargo run -- --headless --replay "/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem"` and confirm clean console logging without attempting to open a GUI window.

### 3. Dual-Agent Verification Protocol

Follow Section 3 of [TEST_PLAN.md](../../TEST_PLAN.md):

1. **Implementer**: Implement on `feat/HDI-011-caster-status-window-auto-mode`, run all Tier 1 checks, verify Windows build + Tier 2 checks with the user, push branch, and open PR labeled `needs-verification`.
2. **Fresh Verifier (read-only, clean context)**: Audit state-machine isolation, clean shutdown/cancellation, offline replay guarantee, and zero-terminal UX; independently run Tier 1 checks and walk through the Tier 2 Windows checks with the user; post structured Verification Report (`PASS` or `CHANGES REQUESTED`).
3. **User Merge Gate**: Only the user (`borellif`) merges the PR into `main` after Verifier `PASS`, green CI, and Tier 2 sign-off.

## Blocking Dependencies

- **Blocked by**:
  - [HDI-010: Spike: Live SourceTV Watch-Tab Verification & `sync_offset_ms` Calibration](./HDI-010-spike-live-sourcetv-sync-calibration.md)
- **Blocks**:
  - [HDI-012: GitHub Actions Release Workflow](./HDI-012-github-actions-release-workflow.md)
  - [HDI-013: Capture Showcase Media](./HDI-013-capture-showcase-media.md)
