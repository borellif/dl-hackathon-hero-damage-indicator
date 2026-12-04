---
id: HDI-007
title: "Spectator-Only Panorama Top-Bar Highlight Mod (mod/panorama/)"
type: story
epic: EPIC-03
status: todo
verification_tier: tier-2
branch: "feat/HDI-007-panorama-spectator-hud-mod"
blocked_by:
  - HDI-002
blocks:
  - HDI-008
---

# HDI-007: Spectator-Only Panorama Top-Bar Highlight Mod (`mod/panorama/`)

## Context

In [WF-005](../../wayfinder/tickets/WF-005-local-panorama-bridge-probe.md), we proved that stock Deadlock Panorama exposes no native **Hero Damage** state on `CitadelHudTopBarPlayer` and has removed `$.AsyncWebRequest`, but supports a zero-certificate localhost bridge via hidden `<Image>` panels (`Image.SetImage` + `ImageLoaded`) injected cleanly from `hud_spectate_bar.xml` without touching `citadel_hud_top_bar*.xml`.

In [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md), we locked the exact **Portrait Highlight** styling and layering so **Spectators** and **Casters** immediately spot active engagements without obscuring Hero faces, HP bars, respawn timers, Rejuvenator indicators, or ultimate icons.

This Story implements **Module 6 — Panorama Top-Bar Renderer** (`mod/panorama/`) from [WF-008](../../wayfinder/tickets/WF-008-project-setup-and-architecture.md) and verifies it end-to-end against `tools/build_vpk.py` and `tools/mock_bridge.py` (built in [HDI-002](./HDI-002-vpk-packer-builder-and-mock-bridge.md)).

## Scope

### In Scope

- `mod/panorama/layout/hud_spectate_bar.xml`:
  - Minimal override of stock `hud_spectate_bar.xml` that includes `hdi_bridge.js` and keeps all stock **Spectator** bar controls intact.
  - Never overrides `citadel_hud_top_bar*.xml`.
- `mod/panorama/layout/custom/hdi_highlight.xml`:
  - Reusable highlight overlay markup dynamically attached via `BLoadLayout` onto each `CitadelHudTopBarPlayer` card under `#TopBar` → `#TeamFriendly` / `#TeamEnemy` → `#PlayersContainer`.
- `mod/panorama/styles/custom/hdi_highlight.css`:
  - **Circular Portrait Ring**: Solid **4px** `#FF5A00` circular border around `#HeroImageArea`, leaving the Hero portrait face completely uncovered.
  - **Soul Box Fill**: Fills `.SoulsValueContainer` with `#FF5A00` while `.HdiActive` is applied, keeping `#SoulsValue` digits crisp and readable while preserving the Rejuvenator 3px gold bottom bar, health bar, and `#StatusRow` icons.
  - **Kill Streak & Low-Health Layering**: Renders the 4px `#FF5A00` circular ring **above** Kill Streak particles (`#KillStreakContainer`) and the followed Hero's `.healthLow` low-health overlay (`.HeroContentsCoinBackground`); takes over the Kill Streak mint-teal soul box fill while letting Kill Streak flames (`z-index: -1`) leak below; cleanly restores stock team and Kill Streak styling once cleared.
  - **Motion**: Steady appearance while `.HdiActive` is set (zero pulsing), followed by a smooth **0.25s** opacity/color fade-out transition when `.HdiActive` is removed.
- `mod/panorama/scripts/custom/hdi_bridge.js`:
  - **Spectator-Only Guard**: Checks HUD root classes (`spec_mode`, `TeamSpectator`, `replay_playback`) before initializing panels, polling timers, or network calls. If not in **Spectator** or replay mode, remains 100% inert (zero DOM changes, zero `127.0.0.1:18791` requests).
  - **Downlink (100ms / 10 Hz)**: 12 hidden 2×2 `<Image>` panels polling `http://127.0.0.1:18791/slot/{0..11}?t={seq}`; `ImageLoaded` (`200 OK`) applies `.HdiActive` to the corresponding top-bar card, while `404` / load error removes `.HdiActive`.
  - **Uplink (250ms / 4 Hz)**: 13th hidden `<Image>` panel requesting `http://127.0.0.1:18791/heartbeat?clock=<#GameTime>&slots=<n>&heroes=<csv>&dead=<mask>&t=<seq>`, reporting:
    - Live `#GameTime` text (URL-encoded).
    - Exact left-to-right 12-hero display-name CSV read live from `#TopBar` player cards (reflecting mid-match Hero/lane swaps).
    - 12-bit `.Dead` bitmask (`bit i = 1` when slot `i` has `.Dead`), also suppressing `.HdiActive` immediately on `.Dead` cards in the UI.
  - Safe handling when the helper app is offline (silent retries without error spam or HUD glitches) and clean re-attachment if top-bar player panels rebuild.

### Out of Scope

- Rust `hdi-helper` backend, `haste` decoding, or live SourceTV ingestion ([HDI-008](./HDI-008-match-source-seam-and-replay-adapter.md), [HDI-009](./HDI-009-live-sourcetv-adapter.md)).
- Any override of `citadel_hud_top_bar*.xml` or active-play HUD modification.
- **Damage Source Color-Coding** (**Primary Fire Damage** vs. **Ability Damage** colors) or configurable color pickers.

## Acceptance Criteria

- [ ] `mod/panorama/` contains only the 4 scoped source files: `layout/hud_spectate_bar.xml`, `layout/custom/hdi_highlight.xml`, `styles/custom/hdi_highlight.css`, and `scripts/custom/hdi_bridge.js` (no `citadel_hud_top_bar*.xml` overrides), and `mod/compiled/panorama/` contains the 4 matching compiled outputs (`.vxml_c`, `.vcss_c`, `.vjs_c`) produced by `tools/build_vpk.py` for deterministic CI release packing in [HDI-012](./HDI-012-github-actions-release-workflow.md).
- [ ] `python3 tools/build_vpk.py` compiles all 4 Panorama resources via `resourcecompiler.exe` with `0 failed`, updates `mod/compiled/panorama/`, and outputs a valid `dist/hero_damage_indicator.vpk` verified by `tools/tests` / VPK listing.
- [ ] In **Spectator** / replay mode (`135966048.dem` with `tools/mock_bridge.py`), `/heartbeat` arrives ~4 times/sec with accurate `#GameTime`, 12-hero left-to-right CSV, and `.Dead` bitmask; `/slot/{0..11}` polls at ~100ms.
- [ ] Every item in **Scenario A — Panorama Visual & UX Checklist** ([TEST_PLAN.md](../../TEST_PLAN.md)) passes in local Windows Deadlock:
  - 4px `#FF5A00` circular ring around `#HeroImageArea` with Hero face completely uncovered.
  - `#FF5A00` `.SoulsValueContainer` fill with crisp `#SoulsValue` digits; Rejuvenator bar, health bar, and `#StatusRow` intact.
  - Ring renders above Kill Streak particles and `.healthLow` overlay; Kill Streak flames leak below soul box; stock styling restores cleanly after fade-out.
  - Steady hold while active, smooth 0.25s fade-out, immediate clear on `.Dead`.
  - Active-play bot match / sandbox produces **zero** localhost requests in `tools/mock_bridge.py` logs and **zero** top-bar UI modifications.
- [ ] Any helper/validation tests added for `mod/panorama/` structure/packaging pass in `python3 -m unittest discover -s tools/tests`.
- [ ] Implemented on branch `feat/HDI-007-panorama-spectator-hud-mod`, opened as a GitHub PR labeled `needs-verification`, verified `PASS` by a Fresh Verifier agent, and merged exclusively by the user.

## Executable Test Plan

### 1. Tier 1 Automated Checks

Run from the repository root in WSL:

```bash
python3 -m unittest discover -s tools/tests
python3 tools/build_vpk.py
```

If `node` is installed in WSL, also run a syntax check on the Panorama script:

```bash
node --check mod/panorama/scripts/custom/hdi_bridge.js
```

Verify the built VPK contains the compiled `.vxml_c`, `.vcss_c`, and `.vjs_c` entries and **zero** `citadel_hud_top_bar` files:

```bash
python3 tools/pack_vpk.py --list dist/hero_damage_indicator.vpk
```

### 2. Tier 2 Local Windows Deadlock Verification (Scenario A)

Follow **Scenario A — Panorama Visual & UX Checklist** in [TEST_PLAN.md](../../TEST_PLAN.md):

1. Start the mock localhost bridge in WSL:
   ```bash
   python3 tools/mock_bridge.py --port 18791
   ```
2. Install the newly built VPK in Windows **Deadlock Mod Manager → Mods Library → Add Local Mod** (do not upload).
3. Launch Deadlock on Windows and load saved replay `135966048.dem`.
4. Confirm in `mock_bridge.py` stdout that `/heartbeat` logs `#GameTime`, all 12 Heroes in top-bar order, and `.Dead` bitmask changes when Heroes die.
5. Visually inspect active **Portrait Highlights** across:
   - Normal Hero portraits (both Amber Hand and Sapphire Flame teams).
   - A Hero on a Kill Streak ("on fire") — verify ring above particles, orange soul box fill, Kill Streak flames still visible below, and clean restoration on fade-out.
   - A followed Hero with `.healthLow` — verify steady `#FF5A00` ring renders cleanly above `.healthLow` red styling with no pulsing.
   - A Hero dying (`.Dead`) — verify immediate clear.
   - Uncapped simultaneous slots (e.g., 3+ slots enabled at once via `mock_bridge.py`).
6. Leave the replay, start an active-play bot match or sandbox as a player (non-**Spectator**), and confirm `mock_bridge.py` logs **zero** incoming `/heartbeat` or `/slot/*` requests and the top bar is completely unmodified.

### 3. Dual-Agent Verification Protocol

Follow Section 3 of [TEST_PLAN.md](../../TEST_PLAN.md):

1. **Implementer**: Complete implementation on `feat/HDI-007-panorama-spectator-hud-mod`, run Tier 1 checks + local VPK build, push branch, and open PR labeled `needs-verification`.
2. **Fresh Verifier (read-only, clean context)**: Audit diff for strict **Spectator**-only guards, `hud_spectate_bar.xml`-only override discipline, and [WF-007](../../wayfinder/tickets/WF-007-portrait-highlight-ux.md) CSS fidelity; independently run Tier 1 checks and walk through Scenario A in local Windows Deadlock with the user; post a structured Verification Report (`PASS` or `CHANGES REQUESTED`).
3. **User Merge Gate**: Only the user (`borellif`) merges the PR into `main` after Verifier `PASS`, green CI, and Scenario A sign-off.

## Blocking Dependencies

- **Blocked by**:
  - [HDI-002: VPK Packer, Panorama Build Script & Mock Bridge](./HDI-002-vpk-packer-builder-and-mock-bridge.md)
- **Blocks**:
  - [HDI-008: Match Source Seam & Local Replay Adapter](./HDI-008-match-source-seam-and-replay-adapter.md)
