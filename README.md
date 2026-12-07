# Deadlock Hero Damage Indicator

A VAC-safe, **Spectator**-only **In-Game Mod** for Valve's *Deadlock* that applies a vivid **Portrait Highlight** to top-bar Hero portraits whenever a Hero takes **Hero Damage** — helping **Spectators** and **Casters** spot fights across the map immediately.

[![License: Proprietary — All Rights Reserved](https://img.shields.io/badge/License-All%20Rights%20Reserved-334155.svg)](./LICENSE)

![Hero Damage Indicator in a 6v6 Deadlock teamfight](docs/screenshots/hero-teamfight.gif)

---

## Why It Exists & Visual Showcase

In chaotic 6v6 *Deadlock* teamfights, health bars in the top HUD constantly tick down from lane troopers, jungle creeps, and objectives. **Spectators** and **Casters** often miss who is actually trading **Hero Damage** across lanes until a Hero is already dead.

**Deadlock Hero Damage Indicator** solves this cleanly inside the game's own **Spectator** HUD:

- **Triggers only on real Hero Damage** (`>= 1` HP or shield damage by default, configurable from `1–100 HP` in 5 HP steps, from an opposing Hero, Hero-owned summon/turret, or deferred Hero damage). Troopers, jungle creeps, objectives, teammates, and self-damage never trigger a **Portrait Highlight**.
- **Layered cleanly behind the portrait**: The default bordered translucent **Spectate Wedge** (or optional **Circle Ring**) sits above the stock coin background and behind `#HeroBadge` and `#Health`, keeping Hero faces, Kill Streak particles, low-health indicators, and Soul counts readable.
- **Customizable in-game (`ESC` menu)**: Open **Hero Damage Indicator Settings** directly from Deadlock's Escape Menu — in live spectate, replay playback, Hideout, or Hero Testing — to switch between **Spectate Wedge** (default) and **Circle Ring**, pick any color via the HSV Color Wheel or `#RRGGBB` hex input, tune Brightness, Opacity, Hold Time, Fade-Out Time, and Minimum Hero Damage (`1–100 HP`), and save your preferences across sessions in a local `hdi_settings.toml`.

### Visual Gallery

| Before vs. After (Top Bar) |
| :---: |
| ![Stock Deadlock spectator top bar compared with modded Hero Damage Portrait Highlights](docs/screenshots/before-after-top-bar.png) |
| *Stock Deadlock top bar vs. modded **Spectator** top bar during active **Hero Damage**.* |

| Optional Style: Circle Ring (Teamfight Clip) |
| :---: |
| ![Optional Circle Ring style during a 6v6 Deadlock teamfight](docs/screenshots/hero-teamfight-circle.gif) |
| *Switch between the default **Spectate Wedge** and the optional **Circle Ring** style live from **ESC → Hero Damage Indicator Settings**.* |

| HUD Layering Close-Up (Wedge & Circle) | Zero-Terminal Helper Window |
| :---: | :---: |
| ![Close-up of Spectate Wedge and Circle Ring layering with Kill Streak and Critical HP visuals](docs/screenshots/layering-killstreak-lowhp.png) | ![hdi-helper Windows status window](docs/screenshots/helper-status-window.png) |
| *Both **Spectate Wedge** and **Circle Ring** sit cleanly behind Hero faces, Kill Streak flames, Critical HP badges, and Soul counts.* | *Double-click `hdi-helper-windows-x64.exe` — no command prompt or manual configuration needed.* |

| Escape Menu Entry (`ESC`) | In-Game Settings Modal |
| :---: | :---: |
| ![Hero Damage Indicator Settings entry in Deadlock's Escape Menu](docs/screenshots/escape-menu-entry.png) | ![Hero Damage Indicator Settings modal with Color Wheel, Hex input, style toggle, and timers](docs/screenshots/settings-modal.png) |
| *Press `ESC` in Hideout, Hero Testing, replay, or live spectate to open settings without leaving Deadlock.* | *Live preview, HSV Color Wheel + `#RRGGBB` hex entry, **Spectate Wedge** / **Circle Ring** toggle, opacity, and hold/fade timers.* |

---

## 2-Step Quick Start (Spectators & Casters)

No terminal commands, no `gameinfo.gi` edits, and no OBS setup required. Download both files from the latest [GitHub Release](https://github.com/borellif/dl-hackathon-hero-damage-indicator/releases):

### Step 1 — Install the In-Game Mod (`hero_damage_indicator.vpk`)

1. Download `hero_damage_indicator.vpk` from the latest Release.
2. Open **Deadlock Mod Manager** → **Mods Library** → **Add Local Mod**.
3. Select `hero_damage_indicator.vpk` and toggle it **Enabled**.

### Step 2 — Run the Helper (`hdi-helper-windows-x64.exe`)

1. Download `hdi-helper-windows-x64.exe` from the same Release and double-click it.
2. A compact status window opens showing `Waiting for Deadlock...`.
3. Launch Deadlock and spectate any match:
   - **Live Spectate (`auto` mode)**: Open any live match from Deadlock's **Watch** tab — the helper automatically detects the match roster and syncs with your **Spectator** clock.
   - **Replay Playback (100% Offline)**: Open any saved `.dem` replay in Deadlock (or drag-and-drop a `.dem` file onto `hdi-helper-windows-x64.exe`).
4. *(Optional)* Press **`ESC`** in Hideout, Hero Testing, replay, or live spectate and click **Hero Damage Indicator Settings** (right below *Player Feedback*) to customize shape (**Spectate Wedge** / **Circle Ring**), color, opacity, hold/fade timing, and minimum **Hero Damage** threshold (`1–100 HP`).
5. Close the helper window when you are done.

---

## Why Does It Need a Companion `.exe`? (Safety, Privacy & Local Server)

> **Plain-English Summary:** Deadlock's in-game HUD engine (Panorama) does **not** expose raw combat-log damage events (who damaged whom) to UI scripts. To know whether a Hero lost HP to an enemy Hero instead of a lane trooper — **without** ever reading game memory or injecting a DLL — `hdi-helper-windows-x64.exe` decodes Valve's official **Spectator** replay/broadcast stream and sends a tiny yes/no signal for each of the 12 top-bar portraits to your game on your own PC (`127.0.0.1:18791`).

### What Talks to What?

| Component / Mode | Address / Destination | Direction | What Is Sent or Received |
| --- | --- | --- | --- |
| **Local Bridge** (Helper ↔ Game HUD) | `127.0.0.1:18791` (this PC only) | Local loopback only | Game clock, 12 Hero names, dead bitmask, active **Portrait Highlight** slots, and local visual settings. **Zero** LAN or internet exposure; no inbound Windows Firewall prompt. |
| **Replay Mode** (`.dem` files) | *None* | **100% Offline** | Reads only your local `.dem` replay file from disk. Makes **zero** outbound internet requests. |
| **Live Spectate Mode** (Watch tab) | `api.deadlock-api.com` & Valve's `steamcontent.com` | Read-only HTTPS `GET` | Looks up the public SourceTV broadcast URL for the live match you are spectating and downloads the exact same public spectate stream Deadlock itself fetches. **Zero** uploads, telemetry, or analytics. |
| **Settings Persistence** | Local `hdi_settings.toml` next to the `.exe` | Local disk only | Stores your chosen color, opacity, shape, hold/fade timers, and minimum **Hero Damage** threshold on your own PC. |

### VAC-Safe & Spectator-Only Guarantees

- **Zero memory reading, zero DLL injection, zero active-gameplay hooks**: The helper never opens a handle to `deadlock.exe` or touches game memory.
- **Strictly Spectator-only**: The **In-Game Mod** mounts only inside `hud_spectate_bar.xml` and guards all bridge polling behind Deadlock's **Spectator** / replay root classes (`spec_mode`, `TeamSpectator`, `replay_playback`). In live gameplay matches it remains 100% inert (settings can also be previewed/configured in Hideout and Hero Testing).

### Verifiable Builds & Windows SmartScreen

- **Automated GitHub Actions Provenance**: Every release binary (`hdi-helper-windows-x64.exe` and `hero_damage_indicator.vpk`) is built automatically on GitHub's hosted `windows-latest` runner by [`.github/workflows/release.yml`](.github/workflows/release.yml) alongside a published `SHA256SUMS.txt`.
- **Why Windows SmartScreen Appears**: Because this is an unsigned indie hackathon `.exe` (no paid EV code-signing certificate), Windows Defender SmartScreen will show a one-time *"Windows protected your PC"* prompt the first time you run it. Click **More info → Run anyway** after verifying the checksum below.
- **Verify `SHA256SUMS.txt` Locally**:

  ```powershell
  # PowerShell (Windows)
  Get-FileHash .\hdi-helper-windows-x64.exe, .\hero_damage_indicator.vpk -Algorithm SHA256
  Get-Content .\SHA256SUMS.txt
  ```

  ```bash
  # Bash / WSL / Linux
  sha256sum -c SHA256SUMS.txt
  ```

---

## 2-Minute Hackathon Reviewer Walkthrough

### Option A — Without Deadlock Installed (~2 min)

1. **Inspect the Showcase Visuals**: Watch [hero-teamfight.gif](docs/screenshots/hero-teamfight.gif) at the top of this page and review the before/after, HUD layering, and helper window captures in [`docs/screenshots/`](docs/screenshots/).
2. **Review Architecture & Decisions**: Skim the 6-module diagram below, [ADR 0001 — Spectator-Only In-Game Mod](docs/adr/0001-spectator-only-in-game-mod.md), and [docs/TEST_PLAN.md](docs/TEST_PLAN.md).
3. **Run the Full Automated Test Suite**:

   ```bash
   cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   ```

   ```bash
   python3 -W error -m unittest discover -s tools/tests -v
   ```

   *(All 90 Rust unit tests and 50+ Python tooling/mod/release/media/README tests run completely offline without Deadlock installed.)*

### Option B — With Deadlock Installed (~2 min)

1. Import `hero_damage_indicator.vpk` (from [GitHub Releases](https://github.com/borellif/dl-hackathon-hero-damage-indicator/releases) or built locally via `tools/build_vpk.py`) in **Deadlock Mod Manager → Mods Library → Add Local Mod** and enable it.
2. Launch `hdi-helper-windows-x64.exe` (or run `cargo run --manifest-path helper/Cargo.toml`).
3. Open any saved replay or Watch-tab live match in Deadlock and verify:
   - **Portrait Highlights** appear on opposing **Hero Damage** (and refresh cleanly during sustained fights).
   - Lane troopers, jungle creeps, and objectives produce **zero** highlights.
   - Press **`ESC` → Hero Damage Indicator Settings** to toggle **Spectate Wedge** / **Circle Ring**, pick a color, and test live hold & fade.
   - Enter an active play match or tutorial and confirm the mod stays 100% inert.

---

## Architecture & Developer Setup

The project is split into 6 focused modules across a Rust companion helper (`helper/`) and a lightweight Source 2 Panorama **In-Game Mod** (`mod/panorama/`):

```mermaid
flowchart LR
    MS["Match Source\n(ReplayFileAdapter / LiveSourceTvAdapter)"] --> DD["Damage Decoder\n(haste protobuf parser)"]
    DD --> HE["Highlight Engine\n(12-slot hold, seek, death clear)"]
    HR["Hero Resolver\n(localization + slot remap)"] --> HE
    BS["Bridge Server\n(127.0.0.1:18791 HTTP PNG)"] <--> HE
    BS <-->|"GET /heartbeat, /slot/0..11, /settings"| PT["Panorama Top-Bar Renderer\n(hud_spectate_bar + ESC Settings)"]
```

### Canonical Project Documentation

- [GLOSSARY.md](GLOSSARY.md) — Ubiquitous domain terminology
- [docs/adr/0001-spectator-only-in-game-mod.md](docs/adr/0001-spectator-only-in-game-mod.md) — Core architectural decision & VAC-safety guardrails
- [docs/adr/0002-tech-stack-and-rust-helper.md](docs/adr/0002-tech-stack-and-rust-helper.md) — Tech stack & Rust companion helper rationale
- [docs/TEST_PLAN.md](docs/TEST_PLAN.md) — Automated & live-client verification tiers
- [docs/SHOWCASE_PLAN.md](docs/SHOWCASE_PLAN.md) — Showcase & release bundle specification
- [docs/backlog/README.md](docs/backlog/README.md) — Full epic & story backlog (`EPIC-01` through `EPIC-05`)

### Developer Loop Commands

```bash
# 1. Rust formatting, lints, and unit tests (WSL / Linux / Windows)
cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

# 2. Python tooling, mod structure, VPK, release, and README checks
python3 -W error -m unittest discover -s tools/tests -v

# 3. Compile Panorama assets and pack hero_damage_indicator.vpk (requires Source 2 resourcecompiler.exe)
python3 tools/build_vpk.py --compiler /path/to/resourcecompiler.exe --output dist/hero_damage_indicator.vpk

# 4. Fast Panorama UI iteration without running a Deadlock match
python3 tools/mock_bridge.py --rotate
```

---

## Scope, Limitations & Post-MVP Roadmap

### MVP Boundaries

- **Spectator-only**: Designed strictly for live **Spectators**, **Casters**, and replay playback. Active gameplay is intentionally unsupported.
- **Unified Hero Damage trigger**: Any opposing **Hero Damage** (`>= 1` HP or shield) activates the **Portrait Highlight**; non-Hero sources (troopers, creeps, objectives, self, teammates) are excluded.

### Post-MVP Roadmap

- **Damage Source Color-Coding**: Distinct **Portrait Highlight** styling for **Primary Fire Damage** vs. **Ability Damage** vs. melee damage.
- **Storefront Publishing**: Official listing on GameBanana and the Deadlock Mod Manager catalog once out of hackathon private review.

### License & Attribution

- **License**: Proprietary — **All Rights Reserved**. See [LICENSE](LICENSE) for details (`publish = false` in `helper/Cargo.toml`).
- **Third-Party Attribution**: Source 2 replay and broadcast protobuf decoding uses the [`haste`](https://github.com/deadlock-api/deadlock-api) crate by `deadlock-api`, licensed under the MIT License.
