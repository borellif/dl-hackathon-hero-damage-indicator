# Hackathon Sharing & Showcase Plan

Canonical sharing, documentation, and showcase specification for the hackathon repository (`https://github.com/borellif/dl-hackathon-hero-damage-indicator`, **Private / Proprietary — All Rights Reserved**). Every Showcase/README/Release Story in `docs/backlog/` references this document for its exact Acceptance Criteria.

---

## 1. Target Audiences & Tone

1. **Spectators & Professional Casters (Primary First-Impression Audience)**:
   - Need to understand what the mod does in 5 seconds, verify it is safe/local/VAC-safe in plain non-technical language, and install/run it in 2 zero-terminal steps.
2. **Hackathon Reviewers & Engineers (Secondary Evaluation Audience)**:
   - Need a 2-minute evaluation path (both *without* Deadlock installed and *with* Deadlock installed), clean 6-**Module** architecture links, and verifiable automated tests + build provenance.

Tone: clear, honest, layman-friendly where addressing **Casters** and security/privacy, concise and concrete everywhere else, using exact [GLOSSARY.md](../GLOSSARY.md) terms.

---

## 2. Top-Level `README.md` Structure (7 Sections)

The root `README.md` must follow this exact top-to-bottom structure:

1. **Hero Banner & 1-Line Pitch**
   - Project title, concise 1-sentence pitch (a VAC-safe **Spectator**-only **In-Game Mod** for Valve's *Deadlock* that lights up top-bar Hero portraits whenever a Hero takes **Hero Damage**), and inline embed of `docs/screenshots/hero-teamfight.gif` right at the top.
2. **Why It Exists & Visual Showcase**
   - Short problem statement: in chaotic 6v6 teamfights, **Spectators** and **Casters** can struggle to spot which Heroes are actively taking **Hero Damage** vs. trooper/creep chip damage.
   - Embedded visual gallery linking the assets in `docs/screenshots/` (`before-after-top-bar.png`, `layering-killstreak-lowhp.png`, `helper-status-window.png`) with crisp 1-line captions.
3. **2-Step Quick Start (Spectators & Casters)**
   - **Step 1 — Install the Mod (`.vpk`)**: Download `hero_damage_indicator.vpk` from the latest GitHub Release → open **Deadlock Mod Manager → Mods Library → Add Local Mod** → select the `.vpk` and enable it (zero uploads, zero manual `gameinfo.gi` edits).
   - **Step 2 — Run the Helper (`hdi-helper-windows-x64.exe`)**: Download `hdi-helper-windows-x64.exe` from the same Release and double-click it. A clean status window opens (`Waiting for Deadlock...`). Launch Deadlock and either watch a live match from the Watch tab (`auto` mode connects automatically) or open/drag-and-drop a `.dem` replay file onto `hdi-helper-windows-x64.exe`. Close the window when finished.
4. **Safety, Privacy & How the Local Server Works (Plain English)**
   - Prominent layman-friendly callout + simple **"What Talks to What?"** traffic table:
     - **Local Bridge (`127.0.0.1` only)**: The helper runs a tiny local-only server strictly on `127.0.0.1:18791` (your own PC). Nothing from the internet or your local network can connect in, Windows Firewall does not prompt for inbound access, and **zero** personal data, analytics, or telemetry is ever uploaded.
     - **Replay Mode = 100% Offline**: Watching saved `.dem` replays makes **zero** outbound internet requests of any kind.
     - **Live Spectate Mode = Read-Only Public Match Stream**: Makes only read-only HTTPS `GET` downloads of public spectate data from `api.deadlock-api.com` (to find the active match's broadcast URL) and Valve's `steamcontent.com` (the exact same Valve server Deadlock itself downloads the spectate stream from).
     - **VAC-Safe & Spectator-Only**: Zero memory reading, zero DLL injection, zero active-gameplay behavior (mod code only mounts inside the **Spectator** top bar `hud_spectate_bar.xml`).
     - **Verifiable Builds & SmartScreen Honesty**: Proprietary (**All Rights Reserved**, private repository; third-party `deadlock-api/deadlock-api` `haste` crate used under MIT); release binaries are compiled automatically by GitHub Actions (`windows-latest`) with published `SHA256SUMS.txt` checksums; explains honestly why Windows SmartScreen shows a one-time *"Windows protected your PC"* warning for unsigned indie `.exe` builds (click *More info → Run anyway*) and shows how to verify `SHA256SUMS.txt` locally.
5. **2-Minute Hackathon Reviewer Walkthrough**
   - **Without Deadlock installed (~2 min)**:
     1. Watch `docs/screenshots/hero-teamfight.gif` and inspect the before/after + layering captures.
     2. Skim the 6-**Module** architecture summary below, [ADR 0001](./adr/0001-spectator-only-in-game-mod.md), and [docs/TEST_PLAN.md](./TEST_PLAN.md).
     3. Run the automated test suite (`cd helper && cargo test` and `python3 -m unittest discover -s tools/tests`).
   - **With Deadlock installed (~2 min)**:
     1. Import `hero_damage_indicator.vpk` via Deadlock Mod Manager → Add Local Mod.
     2. Run `hdi-helper-windows-x64.exe` (or `cargo run` from WSL/Windows) and load any replay or Watch-tab match; verify highlights on enemy **Hero Damage** and zero highlights on troopers/creeps/active play.
6. **Architecture & Developer Setup**
   - Compact Mermaid diagram showing the 6 locked **Modules** (**Damage Decoder**, **Match Source** [`ReplayFileAdapter` / `LiveSourceTvAdapter`], **Highlight Engine**, **Hero Resolver**, **Bridge Server**, **Panorama Top-Bar Renderer**).
   - Direct links to [GLOSSARY.md](../GLOSSARY.md), [ADR 0001](./adr/0001-spectator-only-in-game-mod.md), [docs/TEST_PLAN.md](./TEST_PLAN.md), and [docs/backlog/](./backlog/README.md).
   - Developer commands for WSL-native Rust testing (`cargo fmt`, `clippy`, `cargo test`), building the `.vpk` (`tools/build_vpk.py`), and fast UI iteration (`tools/mock_bridge.py`).
7. **Scope, Limitations & Post-MVP Roadmap**
   - Explicitly notes MVP boundaries: **Spectator**-only, triggers on any **Hero Damage** (`>= 1` HP/shield), no active-gameplay support.
   - Lists post-MVP roadmap items: **Damage Source Color-Coding** (Primary Fire / Ability / Melee), configurable threshold/color settings UI, and GameBanana / Deadlock Mod Manager store publishing.

---

## 3. Showcase Visual Assets (`docs/screenshots/`)

All showcase media lives in `docs/screenshots/` and is referenced via relative links from `README.md`. Animated GIFs must stay **≤ 10 MB** so GitHub renders them inline reliably.

| Filename | Type | Required Content |
| --- | --- | --- |
| `docs/screenshots/hero-teamfight.gif` | Animated GIF (≤ 10 MB, 5–8s) | Real teamfight clip from `135966048.dem` showing multiple simultaneous `#FF5A00` **Portrait Highlights** lighting up on **Hero Damage** and fading smoothly over 0.25s. |
| `docs/screenshots/before-after-top-bar.png` | Static PNG | Side-by-side or stacked top-bar crop comparing stock Deadlock spectator HUD vs. modded HUD during active combat. |
| `docs/screenshots/layering-killstreak-lowhp.png` | Static PNG | Close-up top-bar crop showing the `#FF5A00` 4px circular ring cleanly above Kill Streak fire & low-health red glow (Hero face uncovered) and the `#FF5A00` `.SoulsValueContainer` fill with Kill Streak flames leaking below. |
| `docs/screenshots/helper-status-window.png` | Static PNG | Clean capture of the double-clicked `hdi-helper.exe` status window (`Watching live match` / `Loaded replay`) demonstrating zero-terminal usability for **Casters**. |

---

## 4. GitHub Release Bundle & License

- **Repository License & Visibility**: Proprietary — **All Rights Reserved** (`LICENSE` at repo root, `publish = false` in `helper/Cargo.toml`); private GitHub repository (`borellif/dl-hackathon-hero-damage-indicator`).
- **Tagged Release Workflow (`.github/workflows/release.yml`)**:
  - Builds native Windows `hdi-helper-windows-x64.exe` on `windows-latest`.
  - Attaches exactly these 3 release assets to every GitHub Release tag (`v*`):
    1. `hdi-helper-windows-x64.exe`
    2. `hero_damage_indicator.vpk`
    3. `SHA256SUMS.txt` (SHA-256 digests for both binaries, generated by GitHub Actions).
