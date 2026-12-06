---
id: HDI-012
title: "GitHub Actions Windows Release Workflow & SHA-256 Checksums"
type: story
epic: EPIC-05
status: done
verification_tier: tier-1
branch: feat/HDI-012-github-actions-release-workflow
blocked_by: [HDI-002, HDI-011]
blocks: [HDI-014]
---

# HDI-012: GitHub Actions Windows Release Workflow & SHA-256 Checksums

## Context

For **Spectators** and **Casters** to trust a standalone Windows helper executable without compiling Rust locally, [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) requires reproducible, publicly verifiable builds compiled by GitHub Actions (`windows-latest`) with published SHA-256 digests. Every tagged GitHub Release (`v*`) must attach the exact 3-asset bundle:

1. `hdi-helper-windows-x64.exe`
2. `hero_damage_indicator.vpk`
3. `SHA256SUMS.txt`

Because Valve's `resourcecompiler.exe` (`C:\Reduced_CSDK_13`) is a local Windows SDK tool unavailable on GitHub-hosted runners, the release workflow packages the committed compiled Panorama payload (`mod/compiled/panorama/`, produced by `tools/build_vpk.py` and committed in [HDI-007](./HDI-007-panorama-spectator-hud-mod.md)) into `dist/hero_damage_indicator.vpk` using `tools/pack_vpk.py` from `HDI-002`, verifies both release binaries, generates `SHA256SUMS.txt`, and supports a safe `workflow_dispatch` dry-run that builds and validates the bundle without publishing a public release.

## Scope

### In Scope
- Create `.github/workflows/release.yml` triggered on:
  - `push` to tags matching `v*` (builds, validates, generates `SHA256SUMS.txt`, and publishes a GitHub Release with the 3 exact assets).
  - `workflow_dispatch` (full build + validation dry-run on `windows-latest` that uploads the 3 files as a workflow artifact without creating or publishing a GitHub Release).
- Configure the `windows-latest` job in `.github/workflows/release.yml` to:
  - Run the Rust quality gate (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`) and Python VPK unit tests (`python -m unittest discover -s tools/tests`).
  - Build `helper/` in `--release` mode for `x86_64-pc-windows-msvc` and copy the resulting binary to `dist/hdi-helper-windows-x64.exe`.
  - Package `mod/compiled/` via `tools/pack_vpk.py` into the DMM-ready **In-Game Mod** archive at `dist/hero_damage_indicator.vpk`, and validate via `tools/verify_release_bundle.py` (checking VPK v2 header, exact compiled `panorama/` entries `layout/hud_spectate_bar.vxml_c`, `layout/custom/hdi_highlight.vxml_c`, `styles/custom/hdi_highlight.vcss_c`, `scripts/custom/hdi_bridge.vjs_c`, zero `citadel_hud_top_bar` overrides, and CRC32 integrity).
  - Generate `dist/SHA256SUMS.txt` containing lowercase hex SHA-256 digests in standard `sha256sum` format (`<64-hex>  <filename>`) for `hdi-helper-windows-x64.exe` and `hero_damage_indicator.vpk`, and verify the checksums before uploading.
  - Use least-privilege `permissions: contents: write` (only required for creating the GitHub Release on `v*` tag pushes).
- Add a standalone Python helper script (`tools/verify_release_bundle.py`) that:
  - Generates and verifies `SHA256SUMS.txt` for a release `dist/` directory.
  - Validates the `.vpk` archive structure and CRC32 checksums using the `tools/pack_vpk.py` library.
  - Validates `.github/workflows/release.yml` configuration (triggers, `windows-latest` runner, exact 3 asset filenames).
- Add unit tests in `tools/tests/test_release_bundle.py` covering checksum generation/verification, tamper detection, missing-asset failure, and `.github/workflows/release.yml` structural assertions.

### Out of Scope
- Code-signing certificates / EV Authenticode signing (Windows SmartScreen transparency is documented in `HDI-014`).
- Publishing to GameBanana, Deadlock Mod Manager store, or crates.io.
- Linux or macOS release binaries (MVP targets Windows Deadlock **Spectators** and **Casters**; WSL developers run via `cargo run`).
- Editing `README.md` or capturing `docs/screenshots/` (handled in `HDI-013` and `HDI-014`).

## Acceptance Criteria

- [ ] `.github/workflows/release.yml` exists, is valid YAML, triggers on `push.tags: ["v*"]` and `workflow_dispatch`, and runs on `windows-latest`.
- [ ] The workflow compiles `helper/` in release mode into `hdi-helper-windows-x64.exe` (matching the exact filename in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md)).
- [ ] The workflow packages and validates `hero_damage_indicator.vpk` without requiring `C:\Reduced_CSDK_13` on the GitHub Actions runner, failing fast if the VPK is missing, corrupt, or fails CRC32 verification.
- [ ] The workflow generates `SHA256SUMS.txt` covering both `hdi-helper-windows-x64.exe` and `hero_damage_indicator.vpk` in standard `sha256sum` format and verifies `SHA256SUMS.txt` against the generated files before attaching release assets.
- [ ] Tag builds (`refs/tags/v*`) attach exactly 3 assets (`hdi-helper-windows-x64.exe`, `hero_damage_indicator.vpk`, `SHA256SUMS.txt`) to the GitHub Release; `workflow_dispatch` dry-runs upload workflow artifacts without publishing a GitHub Release.
- [ ] `tools/verify_release_bundle.py` and `tools/tests/test_release_bundle.py` pass locally and in `.github/workflows/ci.yml`, verifying checksum generation, mismatch detection, VPK integrity, and `release.yml` invariants.
- [ ] No secrets, hardcoded tokens, or non-loopback network endpoints are introduced anywhere in the workflow or validation scripts.

## Executable Test Plan

Follow the **Tier 1 (Automated-Only)** rules and the **3-Step Dual-Agent Implementer ↔ Fresh Verifier Protocol** in [TEST_PLAN.md](../../TEST_PLAN.md) and the release contract in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md):

1. **Automated Test Commands (Implementer & Fresh Verifier)**:
   ```bash
   cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   cd .. && python3 -m unittest discover -s tools/tests -v
   python3 tools/verify_release_bundle.py --check-workflow .github/workflows/release.yml
   ```
2. **Local Bundle Simulation Check**:
   - Create a temporary `dist/` directory in `/tmp` containing a dummy `hdi-helper-windows-x64.exe` and a packed `hero_damage_indicator.vpk` (from `tools/pack_vpk.py`), run `python3 tools/verify_release_bundle.py --generate-sums /tmp/hdi-dist` followed by `python3 tools/verify_release_bundle.py --verify-dist /tmp/hdi-dist`, and confirm exit code `0`.
   - Mutate 1 byte of the dummy `.exe` and confirm `--verify-dist` fails with a non-zero exit code and clear checksum mismatch error.
3. **Dual-Agent Protocol**:
   - **Step 1 (Implementer)**: Develops on `feat/HDI-012-github-actions-release-workflow`, runs all commands above, pushes, and opens a PR labeled `needs-verification`.
   - **Step 2 (Fresh Verifier, Read-Only)**: In a clean session, checks out the PR branch, executes the commands above, audits `.github/workflows/release.yml` for least-privilege permissions, exact 3-asset naming, and `workflow_dispatch` dry-run safety, and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
   - **Step 3 (User Merge Gate)**: After `PASS` and green CI, notify `borellif` for review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-002](./HDI-002-vpk-packer-builder-and-mock-bridge.md) — provides `tools/pack_vpk.py` and VPK v2 structure/CRC32 validation utilities reused by the release bundle verifier.
  - [HDI-011](./HDI-011-caster-status-window-and-auto-mode.md) — finalizes the `hdi-helper` Windows binary entrypoint, status window UX, and `auto` mode that `release.yml` compiles into `hdi-helper-windows-x64.exe`.
- **Blocks**:
  - [HDI-014](./HDI-014-hackathon-readme-and-reviewer-guide.md) — `README.md` documents the exact release artifact names, GitHub Actions build provenance, and `SHA256SUMS.txt` verification steps delivered here.
