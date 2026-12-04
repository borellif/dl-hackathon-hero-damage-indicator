---
id: HDI-004
title: "Multi-Locale Hero Resolver (helper/src/heroes.rs)"
type: story
epic: EPIC-02
status: todo
verification_tier: tier-1
branch: feat/HDI-004-hero-resolver
blocked_by: [HDI-001]
blocks: [HDI-008]
---

# HDI-004: Multi-Locale Hero Resolver (`helper/src/heroes.rs`)

## Context

In [WF-006](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md), empirical replay analysis proved that `m_nAssignedLane` resets mid-match and players swap lanes/Heroes, so top-bar portrait slots cannot be inferred statically from entity indices. Instead, Panorama streams the live left-to-right 12-Hero display-name roster via `/heartbeat?heroes=...`, and `hdi-helper` maps each `m_nHeroID` emitted by `haste` to its live slot index using the **Hero Resolver** **Module** locked in [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md). Because **Spectators** and **Casters** may run Deadlock in non-English locales, this **Module** loads all bundled `citadel_gc_hero_names_*.txt` localization files from the local Deadlock install while keeping a built-in English fallback table for portable runs and CI unit tests.

Authoritative references:
- [GLOSSARY.md](../../../GLOSSARY.md)
- [ADR 0001: Spectator-Only In-Game Mod Architecture](../../adr/0001-spectator-only-in-game-mod.md)
- [WF-006: Local replay and SourceTV haste hero-damage prototype probe](../../wayfinder/tickets/WF-006-local-haste-hero-damage-probe.md)
- [WF-008: Project setup, build architecture, and module seams](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md)
- [TEST_PLAN.md](../../TEST_PLAN.md)

## Scope

### In Scope
- `helper/src/heroes.rs` (exported via `pub mod heroes;` in `helper/src/lib.rs`):
  - **KeyValues localization parser**:
    - Parses Valve KeyValues (`"Tokens" { ... }`) format from `game/citadel/resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_<lang>.txt` across all locale files in that directory (handles UTF-8 BOM, UTF-16 LE BOM common in Valve localization files, comments `//`, and quoted key/value pairs).
    - Maps internal `hero_*` keys (e.g., `hero_atlas` → `"Abrams"`, localized equivalents) to canonical Deadlock `m_nHeroID` values.
  - **Built-in English fallback table & `hero_id` mapping**:
    - Includes a complete built-in `m_nHeroID <-> internal hero_* key <-> English display name` table covering Deadlock's current playable Hero roster (including build `6895` Heroes) so `HeroResolver::with_builtin_fallback()` works cleanly in CI and when no Deadlock directory is configured.
    - `HeroResolver::from_deadlock_dir(deadlock_dir: Option<&Path>)` merges all discovered `citadel_gc_hero_names_*.txt` files on top of the built-in fallback table without failing if the directory is missing or unreadable (logging a clean warning and continuing with fallback).
  - **Normalization & live roster resolution API**:
    - Normalizes display names (trimming whitespace, collapsing internal spaces, case-folding Unicode strings, stripping zero-width/control characters) before lookup.
    - `resolve_name(&self, displayed_name: &str) -> Option<u32>` returns `m_nHeroID` across any loaded locale or internal `hero_*` token.
    - `resolve_roster(&self, hero_names: &[&str]) -> [Option<u32>; 12]` converts a live `/heartbeat?heroes=...` CSV roster into the 12-slot `[Option<u32>; 12]` array consumed directly by **Highlight Engine** (`engine.rs`), seamlessly reflecting mid-match Hero swaps and lane swaps.
    - `display_name(&self, hero_id: u32) -> Option<&str>` returns the canonical English display name for human-readable status/debug logs.
- Comprehensive unit tests in `helper/src/heroes.rs` matching [TEST_PLAN.md](../../TEST_PLAN.md).

### Out of Scope
- Auto-detecting Steam library folders across Windows registry/VDFs (optional helper belongs in CLI/config bootstrap or `HDI-008` / `HDI-011`, while `heroes.rs` cleanly accepts `Option<&Path>`).
- Decoding `haste` packets or reading entity `m_nHeroID` properties (`HDI-005`).
- HTTP parsing of `/heartbeat` query strings (`HDI-006`) or slot timing logic (`HDI-003`).
- Any network calls (e.g., fetching hero lists from remote APIs at startup — keep `heroes.rs` 100% offline/local).

## Acceptance Criteria

- [ ] `helper/src/heroes.rs` parses Valve `citadel_gc_hero_names_*.txt` localization files (including UTF-8 and UTF-16 LE BOM encodings and `//` comments) across multiple locales.
- [ ] Built-in fallback table maps Deadlock's playable Hero roster (`m_nHeroID` ↔ `hero_*` key ↔ English display name) with zero external file requirement.
- [ ] `resolve_name` handles case differences, extra whitespace, punctuation/diacritics/non-ASCII localized names, and direct internal `hero_*` keys cleanly.
- [ ] `resolve_roster` maps a 12-name live `/heartbeat?heroes=...` sequence to `[Option<u32>; 12]`, updating slot assignments cleanly when Heroes swap lanes or Heroes mid-match, and returning `None` for unknown/empty slots without panicking.
- [ ] Missing or non-existent `deadlock_dir` degrades gracefully to the built-in English fallback table.
- [ ] All automated Tier 1 unit tests pass locally and in GitHub Actions with zero `clippy` warnings.
- [ ] Changes are submitted on branch `feat/HDI-004-hero-resolver` as a GitHub PR labeled `needs-verification`, verified with `PASS` by a fresh Verifier Agent, and merged only by the user (`borellif`).

## Executable Test Plan

### Verification Tier
**Tier 1 (Automated-Only)** — No local Windows Deadlock launch required (uses synthetic temporary fixture files in unit tests).

### Exact Commands
```bash
cd helper
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test heroes::
cargo test
```

### Explicit Unit Test Cases (`helper/src/heroes.rs`, matching [TEST_PLAN.md](../../TEST_PLAN.md))
1. `parses_multi_locale_keyvalues_files`: Writes temporary `citadel_gc_hero_names_english.txt` (UTF-8), `citadel_gc_hero_names_spanish.txt` (UTF-8 BOM), and `citadel_gc_hero_names_japanese.txt` (UTF-16 LE BOM) fixtures and verifies localized names from all three resolve to the exact same `m_nHeroID`.
2. `normalizes_case_and_whitespace`: Confirms `"  abrams "`, `"ABRAMS"`, `"Mo  &  Krill"`, and `"hero_atlas"` resolve identically to their expected `m_nHeroID`.
3. `builtin_english_fallback_without_deadlock_dir`: Constructs `HeroResolver::from_deadlock_dir(None)` and verifies core Deadlock Heroes resolve cleanly without touching disk.
4. `mid_match_hero_and_lane_swap_remapping`: Resolves an initial 12-Hero `/heartbeat` roster, then resolves an updated roster with swapped slots/Heroes, verifying every `m_nHeroID` moves to its new exact top-bar slot index.
5. `handles_unknown_empty_and_overlong_rosters_safely`: Unknown Hero names produce `None` in that slot, fewer than 12 names pad remaining slots with `None`, and >12 names truncate cleanly without panicking.

### Dual-Agent Verification Protocol
Follow the 3-step **Implementer → Fresh Verifier → User Merge Gate** lifecycle in [TEST_PLAN.md](../../TEST_PLAN.md#3-dual-agent-implementer--fresh-verifier-protocol):
1. **Implementer Agent**: Builds on `feat/HDI-004-hero-resolver`, runs all commands above, opens PR labeled `needs-verification`.
2. **Fresh Verifier Agent** (clean context, read-only): Checks out the PR branch, runs every command above independently, audits KeyValues parsing edge cases (UTF-16 LE BOM, escaping, non-ASCII locales) and zero network/I/O surprises, and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
3. **User Merge Gate**: After Verifier `PASS` and green CI, notify `borellif` to review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-001: Rust Helper Crate Scaffold, Shared Config, MIT License & GitHub Actions CI](./HDI-001-workspace-scaffold-config-and-ci.md)
- **Blocks**:
  - [HDI-008: Match Source Seam & Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
