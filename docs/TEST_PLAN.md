# Test Plan & Dual-Agent Verification Protocol

Canonical verification reference for the **Hero Damage Portrait Indicator** Deadlock **In-Game Mod** (`Option A`: Rust `hdi-helper` + thin Panorama VPK). Every Story in `docs/backlog/` links here for its verification rules.

---

## 1. Automated PR Test Gate (Required on Every Code / Script / CI PR)

Every pull request that adds or modifies code, build scripts, or CI workflows must pass all applicable automated checks locally and in GitHub Actions (`.github/workflows/ci.yml`):

### Rust Helper Crate (`helper/`)
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` — must include unit and integration tests for each touched **Module**:
  - **Highlight Engine (`src/engine.rs`)**:
    - 1.0s hold duration and timer reset on sustained **Hero Damage** / DoTs.
    - Configurable `min_damage` threshold (default `>= 1.0`).
    - Immediate clear on Hero death (`.Dead` bitmask).
    - Immediate clear on replay seek (forward and backward jumps).
    - Clean expiry on replay pause (stalled `#GameTime` clock).
    - `sync_offset_ms` clock shift behavior.
    - Uncapped simultaneous highlights across all 12 slots in teamfights.
    - Alive `.Disconnected` Heroes remain highlightable; pre-game clock stays inactive.
  - **Damage Decoder (`src/damage.rs`)**:
    - Synthetic `CCitadelUserMessageDamage` fixtures verifying every **Hero Damage** inclusion: enemy Hero HP hit, shield-only hit (float field `28` `damage_absorbed`), mixed shield+HP hit, Hero-owned summons/turrets, and Shiv Bloodletting deferred enemy-Hero damage.
    - Verifying every exclusion: troopers, jungle creeps, Sinner's Sacrifice, Guardians/Walkers/Patron/MidBoss/Sentries, self-damage (including Shiv self-replayed NPC bleeds), teammate events, sub-1/zero damage, post-death overkill, world/deleted entities.
    - Pause-accurate `#GameTime` formula (`effective_tick * tick_interval - m_flGameStartTime`) across single and multiple pauses.
  - **Hero Resolver (`src/heroes.rs`)**:
    - Parsing `citadel_gc_hero_names_*.txt` across multiple locales.
    - Case/whitespace normalization and built-in English fallback table.
    - Mid-match Hero swap / lane swap remapping against live `/heartbeat?heroes=...` slot order.
  - **Bridge Server (`src/bridge.rs`)**:
    - Localhost ephemeral-port (`127.0.0.1:0`) HTTP integration tests verifying `/heartbeat` clock/roster/dead updates, `/slot/{0..11}` returning `200 OK` with valid 1×1 PNG bytes when active and `404` when inactive, and `404` on out-of-range slots.
- **Local Real-Replay Smoke Test (`#[ignore]`)**:
  - `cargo test -- --ignored` runs locally in WSL against the saved build-6895 replay (`/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem`) to verify real parsing speed, zero decode errors, and expected **Hero Damage** event counts without committing a 394 MB `.dem` to GitHub.

### Python VPK Tooling (`tools/`)
- `python3 -m unittest discover -s tools/tests` — verifies VPK v2 header structure, directory entries, CRC32 checksums, and round-trip packing/extraction without requiring a local Deadlock installation in CI.

---

## 2. Two-Tier Verification Matrix

Stories in `docs/backlog/` declare either **Tier 1** or **Tier 2** verification:

| Tier | Applies To | Verification Scope |
| --- | --- | --- |
| **Tier 1 (Automated-Only)** | Pure Rust **Modules** (`engine`, `damage`, `heroes`, `bridge`, `config`), VPK packer unit tests, CI/Release workflows | Full automated test gate (`cargo fmt`, `clippy`, `cargo test`, `unittest`, plus `cargo test -- --ignored` where relevant). No Deadlock launch required. |
| **Tier 2 (Automated + Local Windows Deadlock)** | Panorama UI (`mod/panorama/`), `tools/build_vpk.py`, end-to-end replay sync, live SourceTV streaming | All Tier 1 automated checks **plus** the applicable local Windows Deadlock verification scenarios below (executed with the user launching Deadlock and confirming in-game behavior). |

### Tier 2 Local Windows Deadlock Verification Scenarios

Local installation: `C:\Program Files (x86)\Steam\steamapps\common\Deadlock` (VPK installed via **Deadlock Mod Manager → Mods Library → Add Local Mod**).

1. **Scenario A — Panorama Visual & UX Checklist (fast via `tools/mock_bridge.py` + `135966048.dem`)**
   - [ ] **Circular Portrait Ring**: Vivid flame orange (`#FF5A00`) **4px** solid circular border around `#HeroImageArea`; Hero portrait face remains completely uncovered.
   - [ ] **Soul Box Fill**: `.SoulsValueContainer` turns `#FF5A00` while active; `#SoulsValue` digits stay crisp and readable; Rejuvenator 3px gold bottom bar, health bar, and `#StatusRow` icons stay intact.
   - [ ] **Kill Streak ("on fire") Layering**: Orange circular ring renders **above** Kill Streak particles; orange soul box takes over Kill Streak mint-teal fill while Kill Streak flames continue leaking below; stock styling restores cleanly after fade-out.
   - [ ] **Low-Health Layering**: Followed Hero with `.healthLow` red flash shows orange circular ring **above** red low-health glow; steady (no pulsing/flashing).
   - [ ] **Timing & Death Clear**: Steady **1.0s** hold (reset on continuous hits), smooth **0.25s** fade-out, immediate clear on `.Dead`.
   - [ ] **Spectator-Only Inertness**: Launch into an active-play bot match / sandbox as a player (non-**Spectator**) and confirm **zero** localhost bridge requests and **zero** top-bar UI modifications.

2. **Scenario B — Full Local Replay Sync (`135966048.dem`, 39m07s)**
   - [ ] **`auto` detection & explicit `--replay`**: Helper starts via `auto` mode (and via explicit `--replay` / `.dem` drag-and-drop) and indexes cleanly.
   - [ ] **True Positives**: Highlights trigger accurately on enemy Hero HP hits, shield-only hits, Hero-owned summons/turrets, and Shiv Bloodletting deferred enemy-Hero damage.
   - [ ] **Zero False Positives**: Lane troopers, jungle creeps, Sinner's Sacrifice, Guardians/Walkers/Patron, self-damage, and teammate heals/buffs trigger **no** highlights.
   - [ ] **Teamfights & Swaps**: 3+ simultaneous Heroes highlight independently with no cap; mid-match Hero/lane swaps keep highlights mapped to the exact right top-bar portraits.
   - [ ] **Pause & Seek**: Pausing lets highlights expire cleanly rather than sticking; seeking forward/backward clears active highlights immediately and re-syncs cleanly at the new `#GameTime`.

3. **Scenario C — Live SourceTV Spectate (Public Watch Tab)**
   - [ ] **Zero-Config Discovery**: Double-clicking/running `hdi-helper` in `auto` mode matches the active 12-hero match on `api.deadlock-api.com` and connects to Valve's `steamcontent.com` SourceTV broadcast with zero `-condebug` and zero CLI flags.
   - [ ] **Empirical Lead/Lag Measurement**: Observe live combat hits vs. **Portrait Highlight** onset on screen, record measured offset in milliseconds, and lock the default `sync_offset_ms` in `Config` so on-screen visual sync is tight.

---

## 3. Dual-Agent Implementer ↔ Fresh Verifier Protocol

No agent grades its own work. Every code, script, or CI Story follows this strict 3-step lifecycle:

### Step 1 — Implementer Agent
1. Claims one Story from `docs/backlog/` (only after all its `blocked_by` Stories are merged).
2. Creates a feature branch: `feat/<story-id>-<short-slug>` from latest `main`.
3. Implements the Story strictly within its scoped **Modules** and **Seams**, writing unit tests for all new/changed logic.
4. Runs all required automated tests (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `unittest`).
5. Pushes the branch and opens a GitHub **PR** labeled `needs-verification` summarizing: changed files, Story link, Acceptance Criteria checklist, and automated test results.

### Step 2 — Fresh Verifier Agent (Read-Only, Clean Context)
1. Runs in a **separate agent session with a fresh context window** (no shared conversation history with the Implementer).
2. Reads only: the Story specification (Context, Scope, Acceptance Criteria, Executable Test Plan), `GLOSSARY.md`, `docs/TEST_PLAN.md`, and the PR branch/diff.
3. **Never edits code on the PR branch.**
4. Independently checks out the PR branch and runs every command in the Story's Executable Test Plan (Tier 1 automated checks + Tier 2 local Windows Deadlock walkthrough with the user when applicable).
5. Audits the diff for:
   - Complete fulfillment of every Acceptance Criterion.
   - Adherence to locked 6-**Module** **Seams** and `codebase-design` depth.
   - Strict **Spectator**-only / VAC-safe boundaries (zero memory reading, zero active-play activation, `127.0.0.1`-only server bind).
   - Adequate unit test coverage (not brittle mocks or skipped assertions).
6. Posts a structured **Verification Report** on the PR:
   - **Verdict**: `PASS` or `CHANGES REQUESTED`
   - **Commands Run & Results** (verbatim pass/fail summary)
   - **Acceptance Criteria Matrix** (item-by-item PASS/FAIL)
   - **Findings** (exact file/line + repro steps if `CHANGES REQUESTED`)
7. If `CHANGES REQUESTED`, hands back to the Implementer to push fixes, then re-verifies cleanly.

### Step 3 — User Merge Gate
- Once the Verifier posts **`PASS`**, GitHub Actions CI is green, and any Tier 2 in-game checks are signed off, notify the user (`borellif`) that the PR is ready for review and merge.
- Only the user merges PRs into `main`.
