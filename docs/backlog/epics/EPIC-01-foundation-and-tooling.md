---
id: EPIC-01
title: "Foundation, CI & Build Tooling"
type: epic
status: todo
stories: [HDI-001, HDI-002]
---

# EPIC-01: Foundation, CI & Build Tooling

## Goal

Establish the repository foundation, automated CI quality gates, shared Rust configuration surface, MIT licensing, and local Python VPK/Panorama build and mock-bridge tooling required to build and test the **Spectator**-only **In-Game Mod** (`Option A`: Rust `hdi-helper` + thin Panorama VPK) cleanly in WSL and GitHub Actions.

## Architecture Alignment

Directly implements the repository layout, shared configuration, and build pipeline locked in [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) and [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md):

- **Shared Configuration (`helper/src/config.rs`)**: Single parameterized `Config` struct (`min_damage`, `hold_ms`, `sync_offset_ms`, `port`, `deadlock_dir`) consumed by all downstream Rust **Modules** without coupling core logic to CLI parsing or file I/O.
- **Crate & Vendored Protobuf Scaffold (`helper/`)**: Pins `deadlock-api/deadlock-api` (`rev = 602b7a26`, `haste` with `features = ["async"]`) + `valveprotos` + `prost 0.14` + `protoc-bin-vendored` in `helper/build.rs` so `cargo test` compiles cleanly in WSL and GitHub Actions with zero system `protoc` install.
- **VPK & Panorama Build Tooling (`tools/`)**: Separates pure-Python VPK v2 packing (`tools/pack_vpk.py`, unit-tested in CI without a Deadlock install) from local Windows `resourcecompiler.exe` orchestration (`tools/build_vpk.py`) and fast Panorama visual iteration (`tools/mock_bridge.py`).
- **Automated PR Gate (`.github/workflows/ci.yml`)**: Enforces the Tier 1 automated checks defined in [TEST_PLAN.md](../../TEST_PLAN.md) (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `python3 -m unittest discover -s tools/tests`) on every pull request.

## Included Stories

| Story | Title | Verification Tier | Blocked By | Blocks |
| --- | --- | --- | --- | --- |
| [HDI-001](../stories/HDI-001-workspace-scaffold-config-and-ci.md) | Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI | Tier 1 (Automated-Only) | — | `HDI-002`, `HDI-003`, `HDI-004`, `HDI-005`, `HDI-006` |
| [HDI-002](../stories/HDI-002-vpk-packer-builder-and-mock-bridge.md) | Python VPK v2 Packer, Panorama Compiler Script & Mock Bridge Tool | Tier 1 (Automated-Only) | `HDI-001` | `HDI-007`, `HDI-012` |

## Epic Exit Criteria

- [ ] Both `HDI-001` and `HDI-002` pass the 3-step Dual-Agent Verification Protocol ([TEST_PLAN.md](../../TEST_PLAN.md)) and are merged into `main` by the user.
- [ ] `.github/workflows/ci.yml` runs green on `main` covering Rust formatting, strict Clippy lints, Cargo tests, and Python `tools/tests` unit tests.
- [ ] All four **EPIC-02** core helper Stories (`HDI-003`, `HDI-004`, `HDI-005`, `HDI-006`) and Panorama UI (`HDI-007`) are unblocked for parallel implementation.
