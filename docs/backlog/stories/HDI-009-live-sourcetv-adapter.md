---
id: HDI-009
title: "Live SourceTV Auto-Discovery & Rolling Buffer Adapter (helper/src/source/live.rs)"
type: story
epic: EPIC-04
status: done
verification_tier: tier-1
branch: "feat/HDI-009-live-sourcetv-adapter"
blocked_by:
  - HDI-008
blocks:
  - HDI-010
---

# HDI-009: Live SourceTV Auto-Discovery & Rolling Buffer Adapter (`helper/src/source/live.rs`)

## Context

In [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md), we verified that live Deadlock **Spectator** matches can be discovered with zero `-condebug` launch options by matching the 12-hero `/heartbeat` roster against public, read-only endpoints on `api.deadlock-api.com` (`/v1/matches/active` and `/v1/matches/live/urls`), and streamed in real time from Valve's 3-second SourceTV CDN fragments (`steamcontent.com/tv/<match_id>_<salt>`) using `deadlock-api/deadlock-api` `haste` (`features = ["async"]`).

This Story implements `LiveSourceTvAdapter` behind the `MatchSource` **Seam** introduced in [HDI-008](./HDI-008-match-source-seam-and-replay-adapter.md), fully verified via Tier 1 mocked local HTTP and chunk-buffer unit tests. Live Watch-tab verification and empirical `sync_offset_ms` tuning are isolated in the follow-up Spike [HDI-010](./HDI-010-spike-live-sourcetv-sync-calibration.md).

## Scope

### In Scope

- **Live SourceTV Adapter (`helper/src/source/live.rs`)**:
  - Implements the `MatchSource` **Seam** from `helper/src/source/mod.rs`.
  - **Auto-Discovery (Zero `-condebug`)**:
    - Performs read-only HTTPS `GET` requests to `https://api.deadlock-api.com/v1/matches/active` and `https://api.deadlock-api.com/v1/matches/live/urls` (with base URL injectable for deterministic unit testing).
    - Matches the 12-hero `/heartbeat` roster (resolved to `hero_id` sets by team via **Hero Resolver**) against active matches to find the `match_id` and resolve its `steamcontent.com/tv/<match_id>_<salt>` broadcast URL.
    - Optional `console.log` fallback: if Deadlock's `console.log` exists and contains a recent `[HLTV Broadcast]` URL, supports falling back to it when API discovery returns no match or is unreachable.
  - **Explicit Broadcast Override**:
    - Supports `--broadcast <url>` in `helper/src/main.rs` to connect directly to a SourceTV broadcast URL without discovery.
  - **Rolling ~30s `game_time_sec` Ring Buffer**:
    - Streams Valve's 3-second SourceTV CDN fragments via `haste` (`features = ["async"]`) + **Damage Decoder** (`helper/src/damage.rs`).
    - Stores decoded `(game_time_sec, HeroDamageEvent)` entries in a bounded ~30-second rolling ring buffer so the **Highlight Engine** can drain events aligned to `/heartbeat?clock=<#GameTime>` + `sync_offset_ms` cleanly without 3-second chunk jitter.
    - Evicts entries older than the rolling retention window to keep memory flat over long matches.
  - **Resilience & Lifecycle**:
    - Graceful retry/backoff on transient HTTP/fragment errors without crashing the helper.
    - Clean teardown on `DemStop` / match end or when the **Spectator** leaves the match (canceling background stream tasks and clearing buffer state).
  - **Strict Read-Only Network Discipline**:
    - Exclusively uses `GET` requests (never `POST`/`PUT`/telemetry/uploads); no network calls occur unless live mode is invoked.
- **Automated Tests (Tier 1)**:
  - Mocked local HTTP server tests (`127.0.0.1:0`) covering:
    - Matching a 12-hero roster against `/v1/matches/active` + resolving the broadcast URL from `/v1/matches/live/urls` (including distinguishing matches with overlapping Heroes and handling team swaps / missing URLs).
    - `console.log` `[HLTV Broadcast]` fallback extraction.
    - `--broadcast <url>` direct wiring.
    - Rolling ~30s ring buffer insertion, time-window draining, out-of-order/duplicate guard, and old-event eviction.
    - Graceful reconnect on transient `503`/timeout and clean termination on `DemStop` / cancellation.
    - Assertion that every outbound request issued by the discovery client uses HTTP `GET` only.

### Out of Scope

- Live Windows Deadlock Watch-tab testing and empirical `sync_offset_ms` measurement ([HDI-010](./HDI-010-spike-live-sourcetv-sync-calibration.md)).
- Unified `auto` mode UX orchestration and graphical Windows status window ([HDI-011](./HDI-011-caster-status-window-and-auto-mode.md)).
- Any write/upload/telemetry network behavior or Steam/game memory access.

## Acceptance Criteria

- [ ] `LiveSourceTvAdapter` in `helper/src/source/live.rs` implements the `MatchSource` **Seam** cleanly without leaking HTTP or `haste` async details into `engine.rs` or `bridge.rs`.
- [ ] Discovery matches the 12-hero `/heartbeat` roster against `api.deadlock-api.com/v1/matches/active` + `/v1/matches/live/urls` using read-only HTTP `GET` requests, with optional `console.log` fallback and `--broadcast <url>` override.
- [ ] Rolling ~30-second `game_time_sec` ring buffer buffers decoded **Hero Damage** events across 3-second fragments, serves accurate time-window queries, and evicts expired entries cleanly.
- [ ] Transient fragment/network failures retry gracefully and match-end / `DemStop` / cancellation cleans up background tasks with zero task leaks.
- [ ] All Tier 1 automated checks pass with zero real-internet dependencies in CI (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`).
- [ ] Implemented on branch `feat/HDI-009-live-sourcetv-adapter`, opened as a GitHub PR labeled `needs-verification`, verified `PASS` by a Fresh Verifier agent, and merged exclusively by the user.

## Executable Test Plan

### 1. Tier 1 Automated Checks

Run from `helper/` in WSL (all unit/integration tests must run completely offline against local `127.0.0.1:0` mock HTTP servers):

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Required test cases in `helper/src/source/live.rs` (and `tests/` if separated):
1. **Roster Discovery Match**: Mock `/v1/matches/active` returning multiple matches + `/v1/matches/live/urls` → resolves exact `match_id` and `steamcontent.com/tv/...` URL for the 12-hero roster.
2. **Discovery Edge Cases**: Partial/unmatched roster returns `None` cleanly; missing entry in `/v1/matches/live/urls` handles gracefully; HTTP `500`/timeout does not panic.
3. **`console.log` Fallback**: Synthetic log fixture containing `[HLTV Broadcast]` URLs extracts the latest valid broadcast URL.
4. **Read-Only Network Discipline**: Mock HTTP server records HTTP methods for all requests and asserts every request is `GET` with zero request body.
5. **Rolling ~30s Ring Buffer**: Inserting events spanning `t = 0.0..60.0s` evicts events older than the 30s retention window while serving accurate `(start, end]` queries for recent ticks.
6. **Reconnect & Match-End Teardown**: Simulated transient `503` recovers on retry; cancellation token / `DemStop` stops the streaming task cleanly.

### 2. Tier 2 Deferred Explicitly to HDI-010

No live Windows Deadlock launch is required for `HDI-009` (Tier 1). Live public Watch-tab end-to-end verification and `sync_offset_ms` calibration happen immediately next in [HDI-010](./HDI-010-spike-live-sourcetv-sync-calibration.md).

### 3. Dual-Agent Verification Protocol

Follow Section 3 of [TEST_PLAN.md](../../TEST_PLAN.md):

1. **Implementer**: Implement on `feat/HDI-009-live-sourcetv-adapter`, run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`, push branch, and open PR labeled `needs-verification`.
2. **Fresh Verifier (read-only, clean context)**: Independently run all Tier 1 commands; audit read-only GET network discipline, ring-buffer bounds, cancellation safety, and `MatchSource` seam isolation; post structured Verification Report (`PASS` or `CHANGES REQUESTED`).
3. **User Merge Gate**: Only the user (`borellif`) merges the PR into `main` after Verifier `PASS` and green CI.

## Blocking Dependencies

- **Blocked by**:
  - [HDI-008: Match Source Seam & Local Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
- **Blocks**:
  - [HDI-010: Spike: Live SourceTV Watch-Tab Verification & `sync_offset_ms` Calibration](./HDI-010-spike-live-sourcetv-sync-calibration.md)
