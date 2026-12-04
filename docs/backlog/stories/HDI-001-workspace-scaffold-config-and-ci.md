---
id: HDI-001
title: "Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI"
type: story
epic: EPIC-01
status: done
verification_tier: tier-1
branch: feat/HDI-001-workspace-scaffold-config-ci
blocked_by: []
blocks: [HDI-002, HDI-003, HDI-004, HDI-005, HDI-006]
---

# HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI

## Context

To unblock parallel implementation of the core Rust **Modules** in [EPIC-02](../epics/EPIC-02-core-helper-modules.md) and Python VPK tooling in [HDI-002](./HDI-002-vpk-packer-builder-and-mock-bridge.md), the repository needs its baseline Rust crate (`helper/`), pinned `haste` / `valveprotos` dependencies verified in [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md), shared `Config` surface locked in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md), MIT `LICENSE`, and the automated GitHub Actions PR gate specified in [TEST_PLAN.md](../../TEST_PLAN.md).

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-006: Local replay and SourceTV haste hero-damage prototype probe](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `LICENSE`: Standard MIT license at repository root.
- `helper/Cargo.toml`:
  - Crate name `hdi-helper`, Rust 2021/2024 edition compatible with WSL `rustc 1.100.1` and `windows-latest` CI.
  - Pins `deadlock-api/deadlock-api` at exact `rev = "602b7a26"` for `haste` (`features = ["async"]`) and `valveprotos`, plus `prost = "0.14"`, `protoc-bin-vendored` (build dependency), and minimal dependencies needed for CLI/TOML config parsing (e.g., `serde`, `toml`, `clap` or zero-bloat parser).
  - Never uses upstream `blukai/haste` (known broken on build `6895` replays and missing float field `28` `damage_absorbed`).
- `helper/build.rs`: Configures `PROTOC` via `protoc-bin-vendored::protoc_bin_path()` so `valveprotos` / `prost-build` compiles hermetically without a system `protoc` binary.
- `helper/src/lib.rs`: Exports `pub mod config;` and documents the reserved **Module** layout (`damage`, `source`, `engine`, `heroes`, `bridge`) cleanly without stubbing dead code that fails Clippy.
- `helper/src/main.rs`: Minimal runnable entrypoint that parses `Config` (supporting `--help` and optional `hdi.toml` loading), prints a clear startup configuration summary, and exits cleanly.
- `helper/src/config.rs`:
  - Public `Config` struct with locked MVP defaults:
    - `min_damage: f32` = `1.0`
    - `hold_ms: u64` = `1000`
    - `sync_offset_ms: i64` = `0`
    - `port: u16` = `18791`
    - `deadlock_dir: Option<PathBuf>` = `None`
    - Optional CLI source override fields (`replay: Option<PathBuf>`, `broadcast: Option<String>`) ready for downstream **Match Source** wiring.
  - Precedence rules: built-in defaults < optional `hdi.toml` < CLI flags, with validation rejecting invalid values (e.g., `port == 0`, negative `min_damage`, `min_damage.is_nan()`).
  - Comprehensive unit tests covering defaults, valid/invalid `hdi.toml`, CLI flag overrides, and precedence order.
- `.github/workflows/ci.yml`:
  - Triggers on `pull_request` and `push` to `main`.
  - Runs in `helper/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
  - Runs Python unit tests: `python3 -m unittest discover -s tools/tests` (gracefully discovering `tools/tests` once present or running an empty/minimal `tools/tests/__init__.py` placeholder so CI executes immediately).

### Out of Scope
- Implementing **Highlight Engine** (`engine.rs`), **Hero Resolver** (`heroes.rs`), **Damage Decoder** (`damage.rs`), **Bridge Server** (`bridge.rs`), or **Match Source** (`source/`) logic (owned by `EPIC-02` and `HDI-008`).
- Python VPK packing/compiler/mock-bridge scripts (`HDI-002`).
- Panorama UI files under `mod/panorama/` (`HDI-007`) or release build workflows (`HDI-012`).
- Any memory reading, DLL injection, active-gameplay hooks, or telemetry/outbound network calls (strictly prohibited by [ADR 0001](../../adr/0001-spectator-only-in-game-mod.md)).

## Acceptance Criteria

- [ ] `LICENSE` exists at repo root with valid MIT license text.
- [ ] `helper/Cargo.toml` pins `haste` (`features = ["async"]`) and `valveprotos` from `deadlock-api/deadlock-api` at `rev = "602b7a26"` with `prost` `0.14` and `protoc-bin-vendored`, and `helper/Cargo.lock` resolves cleanly.
- [ ] `helper/build.rs` sets `PROTOC` from `protoc-bin-vendored` so a clean build succeeds without system `protoc`.
- [ ] `helper/src/config.rs` exposes `Config` with exact defaults (`min_damage = 1.0`, `hold_ms = 1000`, `sync_offset_ms = 0`, `port = 18791`, `deadlock_dir = None`), supports optional `hdi.toml` + CLI flag overrides with deterministic precedence, and validates bad inputs cleanly.
- [ ] Unit tests in `helper/src/config.rs` cover defaults, TOML parsing, malformed TOML error handling, CLI overrides, precedence, and validation edge cases.
- [ ] `helper/src/main.rs` compiles cleanly and supports `--help`.
- [ ] `.github/workflows/ci.yml` runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `python3 -m unittest discover -s tools/tests` on PRs and pushes to `main`.
- [ ] All automated Tier 1 checks pass locally and in GitHub Actions.
- [ ] Changes are submitted on branch `feat/HDI-001-workspace-scaffold-config-ci` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** — No local Windows Deadlock launch required.

### Exact Commands
```bash
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --help
cd ..
python3 -m unittest discover -s tools/tests
```

### Explicit Unit Test Cases (`helper/src/config.rs`)
1. `default_config_matches_locked_spec`: Asserts `min_damage == 1.0`, `hold_ms == 1000`, `sync_offset_ms == 0`, `port == 18791`, `deadlock_dir.is_none()`.
2. `loads_partial_and_full_hdi_toml`: Parses a temp `hdi.toml` overriding a subset and full set of fields, confirming unspecified fields keep defaults.
3. `cli_flags_override_toml_values`: Verifies CLI arguments (`--port`, `--hold-ms`, `--min-damage`, `--sync-offset-ms`, `--deadlock-dir`) override values from `hdi.toml`.
4. `missing_optional_toml_falls_back_to_defaults`: Confirms absence of `hdi.toml` is not an error when no explicit config path is requested.
5. `rejects_invalid_toml_and_invalid_values`: Verifies clear `Err` returns on malformed TOML, `port == 0`, negative `min_damage`, and `NaN` `min_damage`.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-001-workspace-scaffold-config-ci`, runs all commands above, opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently, audits pinned `deadlock-api/deadlock-api` rev `602b7a26` and CI YAML, and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**: None
- **Blocks**:
  - [HDI-002: Python VPK v2 Packer, Panorama Compiler Script & Mock Bridge Tool](./HDI-002-vpk-packer-builder-and-mock-bridge.md)
  - [HDI-003: Pure Highlight Engine State Machine](./HDI-003-highlight-engine.md)
  - [HDI-004: Multi-Locale Hero Resolver](./HDI-004-hero-resolver.md)
  - [HDI-005: Haste Hero Damage Decoder & Pause-Accurate Clock](./HDI-005-damage-decoder.md)
  - [HDI-006: Localhost HTTP Bridge Server](./HDI-006-localhost-bridge-server.md)
