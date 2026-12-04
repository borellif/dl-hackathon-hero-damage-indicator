---
id: HDI-002
title: "Python VPK v2 Packer, Panorama Compiler Script & Mock Bridge Tool"
type: story
epic: EPIC-01
status: done
verification_tier: tier-1
branch: feat/HDI-002-vpk-packer-builder-mock-bridge
blocked_by: [HDI-001]
blocks: [HDI-007, HDI-012]
---

# HDI-002: Python VPK v2 Packer, Panorama Compiler Script & Mock Bridge Tool

## Context

In [WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md) and [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md), we proved that Deadlock loads single-file VPK v2 addons directly via **Deadlock Mod Manager → Mods Library → Add Local Mod** (with zero manual `gameinfo.gi` editing) and that Panorama XML/CSS/JS assets compile in under a second from WSL using `C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe`. We also need a standalone mock localhost bridge server so [HDI-007](./HDI-007-panorama-spectator-hud-mod.md) can iterate on **Portrait Highlight** visuals rapidly in Deadlock without running `haste`.

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-005: Local Deadlock Panorama and helper-bridge prototype probe](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `tools/pack_vpk.py`:
  - Pure Python 3 (standard library only) VPK v2 packer and reader/extractor module + CLI.
  - Writes a valid single-file VPK v2 archive (`signature = 0x55aa1234`, `version = 2`, accurate `tree_size`, `file_data_section_size`, zeroed external/MD5 section sizes, canonical nested `ext -> dir -> filename` null-terminated directory tree, per-file IEEE CRC32, `archive_index = 0x7fff`, `entry_offset`, `entry_length`, `terminator = 0xffff`).
  - Supports deterministic file ordering (sorted paths) so VPK builds are reproducible.
  - Exposes reusable Python functions (`pack_directory`, `list_vpk`, `extract_vpk`) plus CLI flags for packing a compiled content tree into a `.vpk` file and inspecting entries (`--list <vpk_path>`).
- `tools/build_vpk.py`:
  - Orchestrates compiling `mod/panorama/` sources into `.vxml_c`, `.vcss_c`, `.vjs_c`, mirroring the compiled outputs to `mod/compiled/panorama/` (so GitHub Actions `windows-latest` in `HDI-012` can pack deterministically without `resourcecompiler.exe`), and packing `mod/compiled/` into `dist/hero_damage_indicator.vpk` (configurable output path and compiler path via CLI/env var).
  - Invokes `C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe -f -r` from WSL safely: changes working directory to a non-UNC Windows path (e.g., `/mnt/c/Reduced_CSDK_13/game/bin/win64` or staging directory under `/mnt/c/...`) and binds stdin to `subprocess.DEVNULL` (`< /dev/null`) as required by WSL-to-Windows interop verified in [WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md).
  - Stages sources cleanly, validates that all expected compiled `panorama/` files were produced (non-zero compile error fails immediately with clear diagnostics), and invokes `tools/pack_vpk.py` to emit `hero_damage_indicator.vpk`.
- `tools/mock_bridge.py`:
  - Pure Python 3 localhost HTTP server bound strictly to `127.0.0.1:18791` (configurable `--port`), implementing the exact bridge contract from [WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md) and [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md):
    - `GET /slot/{0..11}` (ignoring cache-busting `?t=...`): returns `200 OK` (`Content-Type: image/png`) with a valid 1×1 PNG payload when the slot is active, and `404 Not Found` when inactive or out-of-range (`< 0` or `> 11`).
    - `GET /heartbeat`: parses and logs `clock`, `slots`, `heroes`, `dead`, and `t` query parameters, returning `200 OK` (1×1 PNG) so Panorama's `Image.SetImage` completes cleanly.
  - Supports both `--mode rotate` (deterministic rotating slot pattern, including multi-slot simultaneous patterns for teamfight visual testing) and `--mode interactive` (stdin commands to toggle individual slots `0..11`, all slots, or clear all) plus an importable server class for unit testing on ephemeral port `0`.
- `tools/tests/test_pack_vpk.py`:
  - Unit tests verifying VPK v2 magic/version header fields, directory tree encoding, CRC32 verification, nested subdirectory paths, root-level/extensionless handling, deterministic output bytes, and full pack → list → extract round-trip equality.
- `tools/tests/test_mock_bridge.py`:
  - Unit tests binding `mock_bridge` to `127.0.0.1:0` verifying active slot `200 OK` + valid PNG magic header (`\x89PNG\r\n\x1a\n`), inactive slot `404`, out-of-range slot `404`, `/heartbeat` query parsing/logging, and strict loopback-only bind.

### Out of Scope
- Authoring Panorama XML/CSS/JS mod files under `mod/panorama/` (`HDI-007`).
- Production Rust localhost **Bridge Server** (`HDI-006`).
- Modifying Deadlock's `gameinfo.gi` or touching the user's Steam installation automatically.
- Binding `mock_bridge.py` to `0.0.0.0` or any non-loopback interface, or making any outbound network requests.

## Acceptance Criteria

- [ ] `tools/pack_vpk.py` creates valid, deterministic single-file VPK v2 archives using Python stdlib only, and includes `list_vpk` / `extract_vpk` verification helpers.
- [ ] `tools/build_vpk.py` invokes `resourcecompiler.exe -f -r` with a non-UNC Windows CWD and `DEVNULL` stdin, validates compiled outputs, and calls `pack_vpk.py` to build `hero_damage_indicator.vpk`.
- [ ] `tools/mock_bridge.py` binds strictly to `127.0.0.1` (default port `18791`), supports rotating and interactive modes, returns `200 OK` valid 1×1 PNG for active slots, returns `404` for inactive/out-of-range slots, and logs `/heartbeat` query parameters (`clock`, `slots`, `heroes`, `dead`).
- [ ] `tools/tests/test_pack_vpk.py` and `tools/tests/test_mock_bridge.py` pass completely via `python3 -m unittest discover -s tools/tests` without requiring a local Deadlock installation or `resourcecompiler.exe`.
- [ ] CI workflow (`.github/workflows/ci.yml`) executes all new Python tests and passes green.
- [ ] Changes are submitted on branch `feat/HDI-002-vpk-packer-builder-mock-bridge` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** — `tools/pack_vpk.py` and `tools/mock_bridge.py` are fully verified via automated Python unit tests; end-to-end compilation of real Panorama assets with `tools/build_vpk.py` is additionally exercised in Tier 2 during [HDI-007](./HDI-007-panorama-spectator-hud-mod.md).

### Exact Commands
```bash
python3 -m unittest discover -s tools/tests -v
python3 tools/pack_vpk.py --help
python3 tools/build_vpk.py --help
python3 tools/mock_bridge.py --help
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### Explicit Unit Test Cases
- **`tools/tests/test_pack_vpk.py`** (matching [TEST_PLAN.md](../../TEST_PLAN.md)):
  1. `test_vpk_v2_header_structure`: Validates 28-byte VPK v2 header (`0x55aa1234`, version `2`, `tree_size`, `file_data_section_size`).
  2. `test_roundtrip_pack_list_extract`: Packs nested files (`panorama/layout/hud_spectate_bar.vxml_c`, `panorama/layout/custom/hdi_highlight.vxml_c`, `panorama/styles/custom/hdi_highlight.vcss_c`, `panorama/scripts/custom/hdi_bridge.vjs_c`) and verifies `list_vpk` paths and extracted byte-for-byte contents.
  3. `test_crc32_checksum_matches_payload`: Verifies each directory entry's CRC32 matches `zlib.crc32(data) & 0xffffffff` and detects corruption if tampered.
  4. `test_deterministic_output`: Packing the same tree twice produces identical SHA-256 digests.
- **`tools/tests/test_mock_bridge.py`**:
  1. `test_active_slot_returns_200_valid_png`: Active slot returns `200 OK`, `image/png`, and valid PNG signature bytes.
  2. `test_inactive_and_out_of_range_slots_return_404`: Inactive slots and `/slot/12`, `/slot/-1`, `/slot/abc` return `404`.
  3. `test_heartbeat_records_clock_heroes_and_dead_mask`: Requesting `/heartbeat?clock=12:34&slots=12&heroes=Abrams,Bebop&dead=3&t=42` returns `200 OK` and records parsed fields.
  4. `test_loopback_bind_only`: Rejects non-loopback bind hosts if passed via CLI/config.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-002-vpk-packer-builder-mock-bridge`, runs all commands above, opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently, audits VPK v2 binary format correctness, WSL `resourcecompiler.exe` invocation flags (`non-UNC CWD`, `DEVNULL`), and loopback-only binding, then posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI](./HDI-001-workspace-scaffold-config-and-ci.md)
- **Blocks**:
  - [HDI-007: Panorama Spectator HUD Mod](./HDI-007-panorama-spectator-hud-mod.md)
  - [HDI-012: GitHub Actions Release Workflow](./HDI-012-github-actions-release-workflow.md)
