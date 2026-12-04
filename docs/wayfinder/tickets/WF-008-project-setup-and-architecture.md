---
id: WF-008
title: "Project setup, build architecture, and module seams"
parent: MAP
label: wayfinder:grilling
status: closed
assignee: borellif
blocked_by: [WF-005, WF-006]
blocks: [WF-009, WF-010]
---

## Blocked by

- [Local Deadlock Panorama and helper-bridge prototype probe](./WF-005-local-panorama-bridge-probe.md)
- [Local replay and SourceTV haste hero-damage prototype probe](./WF-006-local-haste-hero-damage-probe.md)

## Blocks

- [Test plan and dual-agent verification protocol](./WF-009-test-plan-and-dual-agent-verification.md)
- [Hackathon sharing and showcase plan](./WF-010-hackathon-sharing-and-showcase-plan.md)

## Question

Using the verified results of the local Panorama/bridge probe and the `haste` hero-damage probe (and applying `codebase-design` deep-module vocabulary), lock the implementation architecture for the repository:

1. **Final architecture**: Confirm Pure **In-Game Mod** vs. **In-Game Mod + Helper App** (Option A), and define the exact module seams (e.g., damage-event decoder/filter, tick-sync/stream reader, local bridge transport, Panorama top-bar renderer, VPK build/packaging script).
2. **Repository & toolchain layout**: Define the directory structure, language/runtime choices, Windows/WSL build workflow (including how `resourcecompiler.exe` and `VPKEdit` are invoked and how `gameinfo.gi` setup is handled safely), and local developer iteration loop.
3. **Downstream planning readiness**: Confirm what information is now clear enough to graduate the **Test Plan & Dual-Agent Verification Protocol**, **Hackathon Sharing & Showcase Plan**, and **Agent-Ready JIRA Backlog (`docs/backlog/`)** into concrete tickets.

## Resolution

Locked the **Option A** implementation architecture (**In-Game Mod** Panorama VPK + Rust `hdi-helper` app), repository layout, **Caster**-friendly UX & trust model, build/release pipeline, and PR + unit-testing engineering rules:

### 1. Locked 6-Module Deep Architecture (`codebase-design` vocabulary)

1. **Damage Decoder** (`helper/src/damage.rs`)
   - **Interface**: Decodes `deadlock-api/deadlock-api` `haste` (`rev = 602b7a26`, `features = ["async"]`) + `valveprotos` (`prost 0.14`) packets and emits `(game_time_sec, victim_hero_id, damage_total)`.
   - **Implementation**: Hides `CDemoClassInfo` serializer lookup, entity `m_iTeamNum` / `m_nHeroID` tracking, pause-accurate `#GameTime` calculation (`effective_tick * tick_interval - m_flGameStartTime`), and the exact **Hero Damage** predicate (`CCitadelPlayerPawn` enemy → enemy, `entindex_attacker != entindex_victim`, `health_lost + damage_absorbed >= min_damage`, including Hero-owned summons/turrets and Shiv deferred enemy-Hero damage; zero NPC/self/teammate false positives).
2. **Match Source** (`helper/src/source/`) — real **Seam** with two concrete **Adapters**:
   - `ReplayFileAdapter`: Pre-indexes a local `.dem` replay (~9s) into a sorted `Vec<(f32, HeroDamageEvent)>` for O(log n) lookup across forward/backward seeks, pauses, and `demo_timescale`. Also supports a fast opening-snapshot scan for matching local `replays/*.dem` files in `auto` mode.
   - `LiveSourceTvAdapter`: Auto-discovers the active spectated match via public `api.deadlock-api.com` (`/v1/matches/active` + `/v1/matches/live/urls`, matching the 12-hero `/heartbeat` roster, with optional `console.log` fallback) and streams Valve's 3-second SourceTV CDN fragments (`steamcontent.com/tv/...`) into a rolling ~30-second `game_time_sec` ring buffer. Because Deadlock's own **Spectator** client buffers the same 3-second Valve stream behind the CDN edge, events for `#GameTime` are normally decoded *before* those ticks render on screen (enabling real-time on-screen sync rather than a 3-second lag; exact lead/lag to be empirically measured and tuned via `sync_offset_ms`).
3. **Highlight Engine** (`helper/src/engine.rs`)
   - **Interface**: Pure, I/O-free state machine (zero HTTP, zero threads, zero `haste`). Accepts `(heartbeat_clock, roster_hero_ids, dead_mask, damage_events, config)` and returns the 12-slot active mask.
   - **Implementation**: Owns the **1.0s** hold timer (reset on each hit), sub-second clock interpolation anchored on `#GameTime` transitions, immediate clear on `.Dead` or replay seek, clean expiry on replay pause, `sync_offset_ms` adjustment, and `min_damage` / `hold_ms` thresholds. Directly unit-testable in milliseconds with synthetic timelines.
4. **Hero Resolver** (`helper/src/heroes.rs`)
   - **Interface**: Maps `m_nHeroID` ↔ displayed Hero names reported by Panorama `/heartbeat?heroes=...`.
   - **Implementation**: Parses Deadlock's local `citadel_gc_hero_names_*.txt` files across all bundled client locales (for non-English client support) with a built-in English fallback table for portable runs and unit tests.
5. **Bridge Server** (`helper/src/bridge.rs`)
   - **Interface**: Localhost HTTP server bound strictly to `127.0.0.1:<port>` (default `18791`).
   - **Implementation**: Serves the proven zero-certificate `Image.SetImage`/`ImageLoaded` protocol — `/heartbeat?clock=<#GameTime>&slots=<n>&heroes=<csv>&dead=<mask>&t=<seq>` uplink and `/slot/{0..11}?t=<seq>` downlink (`200 OK` 1×1 PNG when active, `404` when inactive).
6. **Panorama Top-Bar Renderer** (`mod/panorama/`)
   - **Interface**: Overrides only `hud_spectate_bar.xml` (never `citadel_hud_top_bar*.xml`), strictly gated on **Spectator** HUD root classes (`spec_mode`, `TeamSpectator`, `replay_playback`).
   - **Implementation**: `hdi_bridge.js` + `hdi_highlight.xml` + `hdi_highlight.css` poll `/slot/{0..11}` at **100ms (10 Hz)** and send `/heartbeat` every **250ms (4 Hz)**, dynamically attaching the `#FF5A00` 4px circular portrait ring (above Kill Streak fire & low-health layers, face uncovered) and `#FF5A00` `.SoulsValueContainer` fill (letting Kill Streak flames leak below) with a **0.25s** fade-out.
- **Shared Configuration (`helper/src/config.rs`)**: Single `Config` struct (`min_damage = 1.0`, `hold_ms = 1000`, `sync_offset_ms = 0`, `port = 18791`, `deadlock_dir = None`) loadable from CLI flags or an optional `hdi.toml` file (ready for post-MVP app settings without building a settings UI in MVP).

### 2. Caster-Friendly UX & Trust Model

- **Zero-terminal launch**: Users download the `.vpk` (installed via **Deadlock Mod Manager → Mods Library → Add Local Mod**, zero upload, zero manual `gameinfo.gi` edits) and double-click a single standalone `hdi-helper.exe` (no Rust/Python/web server install).
- **Clean status window & `auto` mode**: Double-clicking `hdi-helper.exe` opens a clear live status window (`Waiting for Deadlock...` → `Watching live match` / `Loaded replay`; close window to stop). Default `auto` mode auto-detects live matches via `api.deadlock-api.com` or auto-matches local `replays/*.dem` (newest first via fast opening scan). Drag-and-drop of a `.dem` onto `hdi-helper.exe` and explicit CLI overrides (`--replay`, `--broadcast`) are also supported.
- **Transparent network & security guarantees (to be stated in layman's terms in `README.md`)**:
  - Local server listens strictly on `127.0.0.1` (no external PC can connect in; zero Windows Firewall prompt; zero uploads or telemetry).
  - **Replay mode**: 100% offline (zero outbound internet traffic).
  - **Live Spectate mode**: Only read-only HTTPS GET downloads of public match data from `api.deadlock-api.com` and Valve's `steamcontent.com` (the exact same Valve server Deadlock itself uses to spectate).
  - 100% open-source public GitHub repo; release `hdi-helper.exe` compiled exclusively by **GitHub Actions** with published **SHA-256 checksums**, an honest note about the one-time unsigned Windows SmartScreen prompt, and a 1-command "Build from source yourself" path.

### 3. Repository Layout, Build Pipeline & Engineering Workflow

```text
dl-hackathon-hero-damage-indicator/
├── helper/                  # Rust crate (hdi-helper): damage, source, engine, heroes, bridge, config, build.rs
├── mod/                     # Panorama source: panorama/layout/, styles/, scripts/
├── tools/                   # build_vpk.py, pack_vpk.py, mock_bridge.py
├── .github/workflows/       # ci.yml (fmt/clippy/test/build) & release.yml (windows-latest .exe + .vpk + SHA-256)
├── docs/
│   ├── adr/                 # Architecture Decision Records
│   ├── backlog/             # Agent-ready Epics, Spikes, Stories
│   ├── screenshots/         # Mod screenshots & GIFs linked from README.md
│   └── wayfinder/           # Wayfinder map & decision tickets
├── GLOSSARY.md
└── README.md
```

- **Build & dev loop**: Develop and run `cargo test` / `cargo run` natively in **WSL** (`rustc 1.100.1`, `protoc-bin-vendored` in `build.rs` so zero system `protoc` is needed; WSL2 localhost forwarding reaches Windows Deadlock directly). **GitHub Actions** (`windows-latest`) compiles the native Windows `hdi-helper.exe` for releases. `tools/build_vpk.py` compiles `mod/panorama/` via `C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe` (using WSL non-UNC CWD + `< /dev/null`) and packs a single DMM-ready `.vpk`. `tools/mock_bridge.py` supports fast Panorama visual iteration without running `haste`.
- **PR & Unit-Testing Rule (standing workflow constraint)**: All new **code, script, and CI changes** must be developed on feature branches with **unit tests** wherever possible and opened as **PRs** for user review and merge. Wayfinder planning doc updates continue committing directly to `main`.

### 4. Graduated Downstream Tickets

Graduated all three remaining items from `## Not yet specified` in [MAP.md](../MAP.md):
- [Test plan and dual-agent verification protocol](./WF-009-test-plan-and-dual-agent-verification.md) (`wayfinder:grilling`, unblocked now)
- [Hackathon sharing and showcase plan](./WF-010-hackathon-sharing-and-showcase-plan.md) (`wayfinder:grilling`, unblocked now)
- [Agent-ready JIRA backlog in docs/backlog/](./WF-011-agent-ready-jira-backlog.md) (`wayfinder:task`, blocked by both above)
