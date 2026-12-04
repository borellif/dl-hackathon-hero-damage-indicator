---
id: HDI-006
title: "Localhost HTTP Bridge Server (helper/src/bridge.rs)"
type: story
epic: EPIC-02
status: done
verification_tier: tier-1
branch: feat/HDI-006-localhost-bridge-server
blocked_by: [HDI-001]
blocks: [HDI-008]
---

# HDI-006: Localhost HTTP Bridge Server (`helper/src/bridge.rs`)

## Context

In [WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md), we proved that Deadlock's Panorama runtime removed `$.AsyncWebRequest` and that plain HTTP `Image.SetImage` + `ImageLoaded` against `127.0.0.1:18791` provides a zero-certificate, zero-firewall-prompt bidirectional transport between the **In-Game Mod** and `hdi-helper`. The **Bridge Server** **Module** locked in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) owns all HTTP framing, query parsing, and 1×1 PNG encoding behind a strict loopback-only (`127.0.0.1`) server boundary.

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-005: Local Deadlock Panorama and helper-bridge prototype probe](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `helper/src/bridge.rs` (exported via `pub mod bridge;` in `helper/src/lib.rs`):
  - **Strict loopback-only HTTP server**:
    - Binds exclusively to `SocketAddr::from(([127, 0, 0, 1], port))` (supports `port = 0` in tests to obtain an OS-assigned ephemeral port and exposes `local_addr()`).
    - Never binds `0.0.0.0`, `::`, or any external interface (hardcoded loopback IP `127.0.0.1` so no external PC can connect and Windows Firewall does not prompt).
    - Clean graceful shutdown handle so integration tests and Ctrl-C/window-close exit cleanly without leaking sockets or tasks.
  - **Shared state / callback Seam**:
    - Accepts a thread-safe shared state handle (e.g., `Arc<BridgeState>` or trait/callback) allowing callers to read the latest parsed `HeartbeatUpdate` and update the current 12-slot active bitmask (`AtomicU16` or locked state) with zero lock contention on the 10 Hz × 12-slot polling hot path.
  - **Exact Panorama protocol endpoints ([WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md) & [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md))**:
    - `GET /heartbeat?clock=<#GameTime>&slots=<n>&heroes=<csv>&dead=<mask>&t=<seq>`:
      - URL-decodes and parses `clock` (handles `MM:SS`, `H:MM:SS`, negative pre-game strings like `-0:15`, or missing/empty clock safely without crashing), `slots` (`usize`), `heroes` (comma-separated URL-decoded Hero display names), `dead` (`u16` bitmask), and `t` (sequence number).
      - Updates shared heartbeat state and timestamps receipt.
      - Responds `200 OK` with `Content-Type: image/png`, `Cache-Control: no-store`, and valid static 1×1 PNG bytes so Panorama's `Image.SetImage` completes cleanly without console errors.
    - `GET /slot/{0..11}` (ignoring cache-busting `?t=<seq>`):
      - When bit `slot` in the active 12-slot mask is `1`: responds `200 OK` with `Content-Type: image/png`, `Cache-Control: no-store`, and valid static 1×1 PNG bytes.
      - When bit `slot` is `0`: responds `404 Not Found` with `Cache-Control: no-store` and empty body.
    - Out-of-range or malformed slot paths (`/slot/12`, `/slot/-1`, `/slot/foo`) and unknown routes: respond `404 Not Found`.
    - Non-`GET` methods: respond `405 Method Not Allowed` (or `404`), never panicking on malformed requests.
  - **Clock-string parser (`parse_game_clock`)**:
    - Dedicated pure helper converting `#GameTime` strings (`"0:00"`, `"12:34"`, `"1:05:09"`, `"-0:20"`, `""`) into `Option<f32>` seconds, unit-tested independently.
- Localhost ephemeral-port (`127.0.0.1:0`) HTTP integration tests inside `helper/src/bridge.rs` (or `helper/tests/`) matching [TEST_PLAN.md](../../TEST_PLAN.md).

### Out of Scope
- Implementing **Highlight Engine** timing/hold rules (`HDI-003`), **Hero Resolver** localization lookup (`HDI-004`), or **Damage Decoder** (`HDI-005`).
- Outbound HTTPS clients (`api.deadlock-api.com` / `steamcontent.com`, owned by `HDI-009`).
- TLS/HTTPS setup, authentication tokens, or binding any non-loopback address.
- Modifying Panorama UI files (`HDI-007`).

## Acceptance Criteria

- [ ] `helper/src/bridge.rs` binds strictly to `127.0.0.1` (configurable port, supporting `0` for ephemeral test ports) with zero possibility of binding `0.0.0.0` or external interfaces.
- [ ] `GET /heartbeat` accurately parses URL-encoded `clock`, `slots`, `heroes`, `dead`, and `t` parameters, updates shared state, and returns `200 OK` with valid 1×1 PNG bytes and `Cache-Control: no-store`.
- [ ] `GET /slot/{0..11}` returns `200 OK` with valid 1×1 PNG bytes (`\x89PNG\r\n\x1a\n...`) when the slot's active bit is set, and `404 Not Found` when inactive.
- [ ] Out-of-range slots (`/slot/12`, `/slot/-1`, `/slot/abc`) and unknown paths return `404 Not Found` without panicking.
- [ ] `parse_game_clock` cleanly handles `MM:SS`, `H:MM:SS`, negative pre-game strings, and empty/invalid strings.
- [ ] Ephemeral-port (`127.0.0.1:0`) HTTP integration tests run reliably and quickly in `cargo test` with clean shutdown and zero flaky port collisions.
- [ ] All automated Tier 1 checks (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`) pass locally and in GitHub Actions.
- [ ] Changes are submitted on branch `feat/HDI-006-localhost-bridge-server` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** — No local Windows Deadlock launch required.

### Exact Commands
```bash
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test bridge::
cargo test
```

### Explicit Unit & Integration Test Cases (`helper/src/bridge.rs`, matching [TEST_PLAN.md](../../TEST_PLAN.md))
1. `heartbeat_updates_clock_roster_and_dead_mask`: Starts server on `127.0.0.1:0`, requests `/heartbeat?clock=14:22&slots=12&heroes=Abrams,Mo%20%26%20Krill,Seven&dead=5&t=101`, asserts `200 OK` + valid PNG header, and verifies parsed `clock_sec == Some(862.0)`, URL-decoded hero names `["Abrams", "Mo & Krill", "Seven"]`, and `dead_mask == 5`.
2. `slot_returns_200_valid_png_when_active_and_404_when_inactive`: Sets active mask to `(1 << 0) | (1 << 11)`, verifies `/slot/0?t=1` and `/slot/11?t=2` return `200 OK` (`Content-Type: image/png`, valid 1×1 PNG bytes), and `/slot/1?t=3`..`/slot/10?t=12` return `404`.
3. `out_of_range_slots_and_unknown_routes_return_404`: Verifies `/slot/12`, `/slot/-1`, `/slot/notanumber`, and `/unknown` return `404`.
4. `parse_game_clock_formats`: Verifies `"0:00" -> Some(0.0)`, `"09:05" -> Some(545.0)`, `"1:02:03" -> Some(3723.0)`, `"-0:15" -> Some(-15.0)`, and `""` / `"invalid"` -> `None`.
5. `server_binds_strictly_to_loopback`: Confirms `local_addr().ip() == IpAddr::V4(Ipv4Addr::LOCALHOST)` and shuts down cleanly without hanging.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-006-localhost-bridge-server`, runs all commands above, opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently, audits loopback-only binding (`127.0.0.1`), `Cache-Control: no-store`, valid 1×1 PNG payload, and URL decoding, then posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI](./HDI-001-workspace-scaffold-config-and-ci.md)
- **Blocks**:
  - [HDI-008: Match Source Seam & Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
