---
id: HDI-013
title: "Capture & Optimize Hackathon Showcase Visuals (docs/screenshots/)"
type: story
epic: EPIC-05
status: done
verification_tier: tier-2
branch: feat/HDI-013-capture-showcase-media
blocked_by: [HDI-011]
blocks: [HDI-014]
---

# HDI-013: Capture & Optimize Hackathon Showcase Visuals (`docs/screenshots/`)

## Context

Both **Spectators**/**Casters** evaluating the **In-Game Mod** in five seconds and hackathon reviewers inspecting the GitHub repository *without* Deadlock installed rely on concrete, unedited in-game visuals. [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) locks four specific media files under `docs/screenshots/` that must show real `#FF5A00` **Portrait Highlights** reacting to **Hero Damage** in the saved build-6895 replay (`135966048.dem`), confirm clean visual layering over Kill Streak fire and low-health states, and prove zero-terminal **Caster** usability via the helper status window.

Because GitHub stops rendering animated GIFs inline when they exceed 10 MB, the teamfight GIF must be cleanly cropped and palette-optimized to stay **≤ 10 MB** while remaining crisp and legible.

## Scope

### In Scope
- Capture, crop/optimize, and commit all four locked showcase assets in `docs/screenshots/`:
  1. `docs/screenshots/hero-teamfight.gif` — Animated GIF (**≤ 10 MB**, **5–8 seconds**) recorded from a real multi-Hero teamfight in `135966048.dem` showing multiple simultaneous `#FF5A00` **Portrait Highlights** lighting up on **Hero Damage** and fading smoothly over `0.25s`.
  2. `docs/screenshots/before-after-top-bar.png` — Static PNG presenting a clear side-by-side or stacked top-bar crop comparing stock Deadlock **Spectator** HUD vs. the modded HUD during active combat.
  3. `docs/screenshots/layering-killstreak-lowhp.png` — Static PNG close-up of the top bar demonstrating the `#FF5A00` 4px circular portrait ring rendering cleanly above Kill Streak fire and low-health red UI states (with the Hero portrait face completely uncovered) and the `#FF5A00` `.SoulsValueContainer` fill with Kill Streak flames leaking below.
  4. `docs/screenshots/helper-status-window.png` — Static PNG capture of the double-clicked `hdi-helper` status window showing active status (`Watching live match` or `Loaded replay`) to demonstrate zero-terminal usability for **Casters**.
- Add a lightweight automated verification test (`tools/tests/test_showcase_media.py`) that asserts:
  - All four exact file paths exist in `docs/screenshots/`.
  - `hero-teamfight.gif` has a valid GIF header (`GIF89a` or `GIF87a`), non-zero dimensions, and file size `<= 10 * 1024 * 1024` bytes (10 MB).
  - Each `.png` file has a valid PNG magic header (`\x89PNG\r\n\x1a\n`) and reasonable non-zero image dimensions.
  - No raw/uncompressed source recordings (`.mp4`, `.mkv`, `.avi`) or `.dem` replay files are committed to the repo.

### Out of Scope
- Writing or modifying root `README.md` (handled in `HDI-014`).
- Modifying Panorama CSS/JS/XML styling or Rust helper behavior (if a visual defect is discovered during capture, file a bug against `HDI-007` or `HDI-011` rather than silently patching in this media Story).
- Editing `.github/workflows/release.yml` (handled in `HDI-012`).
- Video hosting on external third-party platforms (all showcase visuals must live inside `docs/screenshots/` for durable GitHub rendering).

## Acceptance Criteria

- [ ] `docs/screenshots/hero-teamfight.gif` exists, is **5–8 seconds** long, is **≤ 10 MB**, and clearly shows multiple simultaneous `#FF5A00` **Portrait Highlights** activating on **Hero Damage** in `135966048.dem` and fading smoothly over `0.25s`.
- [ ] `docs/screenshots/before-after-top-bar.png` exists and clearly contrasts the stock Deadlock **Spectator** top bar against the modded top bar during active **Hero Damage**.
- [ ] `docs/screenshots/layering-killstreak-lowhp.png` exists and clearly shows the `#FF5A00` 4px circular ring above Kill Streak fire and low-health red effects (Hero face uncovered) plus the `#FF5A00` `.SoulsValueContainer` fill with Kill Streak flames visible below.
- [ ] `docs/screenshots/helper-status-window.png` exists and shows a clean capture of the double-clicked `hdi-helper` status window (`Watching live match` or `Loaded replay`) with no personal file paths, Steam credentials, or clutter leaked.
- [ ] `tools/tests/test_showcase_media.py` passes via `python3 -m unittest discover -s tools/tests -v` and enforces presence, valid image signatures, non-zero dimensions, and the `<= 10 MB` GIF size cap.
- [ ] Zero large raw video captures or `.dem` files are added to git history.

## Executable Test Plan

Follow the **Tier 2 (Automated + Local Windows Deadlock)** rules and the **3-Step Dual-Agent Implementer ↔ Fresh Verifier Protocol** in [TEST_PLAN.md](../../TEST_PLAN.md), alongside the asset table in [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md):

1. **Tier 1 Automated Checks (Implementer & Fresh Verifier)**:
   ```bash
   python3 -m unittest discover -s tools/tests -v
   ls -lh docs/screenshots/
   ```
   Verify `hero-teamfight.gif` is `<= 10 MB` and all four required filenames match [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) byte-for-byte.
2. **Tier 2 Local Windows Deadlock Capture & Visual Audit (with User)**:
   - Install the latest `hero_damage_indicator.vpk` via **Deadlock Mod Manager → Mods Library → Add Local Mod** on `C:\Program Files (x86)\Steam\steamapps\common\Deadlock`.
   - Launch `hdi-helper` (status window in `auto` mode or loaded with `135966048.dem`) and play `135966048.dem` in Deadlock **Spectator** replay mode.
   - Capture the 4 visual assets (confirming Scenario A & B visual fidelity from [TEST_PLAN.md](../../TEST_PLAN.md): circular `#FF5A00` ring above Kill Streak/low-health layers, uncovered Hero face, crisp `#SoulsValue` digits, smooth `0.25s` fade-out, zero trooper/creep false highlights).
   - Visually inspect all four committed files (Fresh Verifier reads/inspects the committed images directly and confirms GIF duration, legibility, layering accuracy, and privacy cleanliness).
3. **Dual-Agent Protocol**:
   - **Step 1 (Implementer)**: Works on `feat/HDI-013-capture-showcase-media` with the user for local Windows captures, optimizes the GIF to ≤ 10 MB, adds `tools/tests/test_showcase_media.py`, runs tests, pushes, and opens a PR labeled `needs-verification`.
   - **Step 2 (Fresh Verifier, Read-Only)**: In a clean session, checks out the PR branch, runs `unittest`, inspects all four images and GIF size/duration against [SHOWCASE_PLAN.md](../../SHOWCASE_PLAN.md) Section 3, checks for leaked personal info or stray media files, and posts a structured Verification Report (`PASS` / `CHANGES REQUESTED`).
   - **Step 3 (User Merge Gate)**: After `PASS`, green CI, and user visual sign-off, notify `borellif` for review and merge.

## Blocking Dependencies

- **Blocked By**:
  - [HDI-011](./HDI-011-caster-status-window-and-auto-mode.md) — delivers the finalized zero-terminal **Caster** status window and complete end-to-end replay/live visual behavior needed to record accurate showcase media.
- **Blocks**:
  - [HDI-014](./HDI-014-hackathon-readme-and-reviewer-guide.md) — `README.md` embeds all four `docs/screenshots/` assets inline and verifies their links automatically.
