# Deadlock Hero Damage Indicator

A VAC-safe, spectator-only mod for Valve's *Deadlock* that highlights top-bar hero portraits whenever a hero takes damage from an opposing hero, making it easier for spectators and casters to spot fights across the map.

[![License: Proprietary - All Rights Reserved](https://img.shields.io/badge/License-All%20Rights%20Reserved-334155.svg)](./LICENSE)

![Hero Damage Indicator in a 6v6 Deadlock teamfight](docs/screenshots/hero-teamfight.gif)

---

## Why It Exists & Visual Showcase

In 6v6 *Deadlock* matches, top-bar health bars constantly tick down from lane troopers, jungle creeps, and objectives. Spectators and casters can easily miss who is actually trading hero damage across lanes until someone is already dead.

Deadlock Hero Damage Indicator highlights only real hero-vs-hero damage inside the spectator HUD:

- **Hero damage only**: Triggers on damage (`>= 1` HP or shield by default, configurable from `1-100 HP` in 5 HP steps) dealt by an opposing hero, hero-owned summon/turret, or deferred hero damage. Troopers, jungle creeps, objectives, teammates, and self-damage are ignored.
- **Layered behind the portrait**: The default bordered translucent Spectate Wedge (or optional Circle Ring) sits above the stock coin background and behind `#HeroBadge` and `#Health`, keeping hero faces, kill streak particles, low-health indicators, and soul counts readable.
- **In-game settings (`ESC` menu)**: Open **Hero Damage Indicator Settings** from Deadlock's Escape menu (in live spectate, replay playback, Hideout, or Hero Testing) to switch between Spectate Wedge and Circle Ring, pick any color via the HSV color wheel or `#RRGGBB` hex input, adjust brightness, opacity, hold time, fade-out time, and minimum hero damage (`1-100 HP`), and save your settings to a local `hdi_settings.toml`.

### Visual Gallery

| Before vs. After (Top Bar) |
| :---: |
| ![Stock Deadlock spectator top bar compared with modded Hero Damage Portrait Highlights](docs/screenshots/before-after-top-bar.png) |
| *Stock Deadlock top bar vs. modded spectator top bar during active hero damage.* |

| Optional Style: Circle Ring (Teamfight Clip) |
| :---: |
| ![Optional Circle Ring style during a 6v6 Deadlock teamfight](docs/screenshots/hero-teamfight-circle.gif) |
| *Switch between the default Spectate Wedge and the optional Circle Ring style from ESC → Hero Damage Indicator Settings.* |

| HUD Layering Close-Up (Wedge & Circle) | Helper Status Window |
| :---: | :---: |
| ![Close-up of Spectate Wedge and Circle Ring layering with Kill Streak and Critical HP visuals](docs/screenshots/layering-killstreak-lowhp.png) | ![hdi-helper Windows status window](docs/screenshots/helper-status-window.png) |
| *Both Spectate Wedge and Circle Ring sit behind hero faces, kill streak flames, critical HP badges, and soul counts.* | *Double-click `hdi-helper-windows-x64.exe` with no terminal or manual setup required.* |

| Escape Menu Entry (`ESC`) | In-Game Settings Modal |
| :---: | :---: |
| ![Hero Damage Indicator Settings entry in Deadlock's Escape Menu](docs/screenshots/escape-menu-entry.png) | ![Hero Damage Indicator Settings modal with Color Wheel, Hex input, style toggle, and timers](docs/screenshots/settings-modal.png) |
| *Press `ESC` in Hideout, Hero Testing, replay, or live spectate to open settings without leaving Deadlock.* | *Live preview, HSV color wheel + `#RRGGBB` hex entry, Spectate Wedge / Circle Ring toggle, opacity, and hold/fade timers.* |

---

## 2-Step Quick Start (Spectators & Casters)

No terminal commands, no `gameinfo.gi` edits, and no OBS setup required. Download both files from the latest [GitHub Release](https://github.com/borellif/dl-hackathon-hero-damage-indicator/releases):

### Step 1: Install the Mod (`hero_damage_indicator.vpk`)

1. Download `hero_damage_indicator.vpk` from the latest Release.
2. Open **Deadlock Mod Manager** → **Mods Library** → **Add Local Mod**.
3. Select `hero_damage_indicator.vpk` and enable it.

### Step 2: Run the Helper (`hdi-helper-windows-x64.exe`)

1. Download `hdi-helper-windows-x64.exe` from the same Release and double-click it.
2. A compact status window opens showing `Waiting for Deadlock...`.
3. Launch Deadlock and spectate any match:
   - **Live Spectate (`auto` mode)**: Open any live match from Deadlock's **Watch** tab. The helper detects the match roster and syncs with your spectator clock automatically.
   - **Replay Playback (Offline)**: Open any saved `.dem` replay in Deadlock, or drag-and-drop a `.dem` file onto `hdi-helper-windows-x64.exe`.
4. *(Optional)* Press `ESC` in Hideout, Hero Testing, replay, or live spectate and click **Hero Damage Indicator Settings** (below *Player Feedback*) to customize shape, color, opacity, hold/fade timing, and minimum damage (`1-100 HP`).
5. Close the helper window when you are done.

---

## Why Does It Need a Companion `.exe`? (Safety, Privacy & Local Server)

Deadlock's HUD engine (Panorama) does not expose raw combat-log damage events (who damaged whom) to UI scripts. Rather than reading game memory or injecting a DLL, `hdi-helper-windows-x64.exe` decodes Valve's spectator replay/broadcast stream and sends a simple yes/no signal for each of the 12 top-bar portraits over `127.0.0.1:18791`.

### What Talks to What?

| Component / Mode | Address / Destination | Direction | What Is Sent or Received |
| --- | --- | --- | --- |
| **Local Bridge** (Helper ↔ Game HUD) | `127.0.0.1:18791` (this PC only) | Local loopback only | Game clock, 12 hero names, dead bitmask, active highlight slots, and local visual settings. No LAN or internet exposure, and no inbound Windows Firewall prompt. |
| **Replay Mode** (`.dem` files) | *None* | Offline | Reads only your local `.dem` replay file from disk. Makes zero outbound network requests. |
| **Live Spectate Mode** (Watch tab) | `api.deadlock-api.com` & Valve's `steamcontent.com` | Read-only HTTPS `GET` | Looks up the public SourceTV broadcast URL for the live match you are spectating and fetches the same public spectate stream Deadlock uses. No uploads, telemetry, or analytics. |
| **Settings Persistence** | Local `hdi_settings.toml` next to the `.exe` | Local disk only | Stores your chosen color, opacity, shape, hold/fade timers, and minimum hero damage threshold on your PC. |

### VAC-Safe & Spectator-Only Guarantees

- **No memory reading, DLL injection, or active-gameplay hooks**: The helper never opens a handle to `deadlock.exe` or touches game memory.
- **Spectator-only**: The mod mounts only inside `hud_spectate_bar.xml` and gates all bridge polling behind Deadlock's spectator/replay root classes (`spec_mode`, `TeamSpectator`, `replay_playback`). In live gameplay matches it stays inert (settings can also be previewed and configured in Hideout and Hero Testing).

### Verifiable Builds & Windows SmartScreen

- **GitHub Actions Builds**: Every release (`hdi-helper-windows-x64.exe` and `hero_damage_indicator.vpk`) is built on GitHub's hosted `windows-latest` runner by [`.github/workflows/release.yml`](.github/workflows/release.yml) alongside a published `SHA256SUMS.txt`.
- **Windows SmartScreen**: Because this is an unsigned `.exe` without a paid EV code-signing certificate, Windows Defender SmartScreen will show a one-time *"Windows protected your PC"* prompt on first launch. Click **More info → Run anyway** after verifying the checksum below.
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

### Option A: Without Deadlock Installed (~2 min)

1. **Inspect the Showcase Visuals**: Watch [hero-teamfight.gif](docs/screenshots/hero-teamfight.gif) above and browse the captures in [`docs/screenshots/`](docs/screenshots/).
2. **Review Architecture & Decisions**: Skim the diagram below, [ADR 0001: Spectator-Only In-Game Mod](docs/adr/0001-spectator-only-in-game-mod.md), and [docs/TEST_PLAN.md](docs/TEST_PLAN.md).
3. **Run the Automated Test Suite**:

   ```bash
   cd helper && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   ```

   ```bash
   python3 -W error -m unittest discover -s tools/tests -v
   ```

   *(All Rust and Python tests run offline without Deadlock installed.)*

### Option B: With Deadlock Installed (~2 min)

1. Import `hero_damage_indicator.vpk` (from [GitHub Releases](https://github.com/borellif/dl-hackathon-hero-damage-indicator/releases) or built locally via `tools/build_vpk.py`) in **Deadlock Mod Manager → Mods Library → Add Local Mod** and enable it.
2. Launch `hdi-helper-windows-x64.exe` (or run `cargo run --manifest-path helper/Cargo.toml`).
3. Open any saved replay or Watch-tab live match in Deadlock and verify:
   - Portrait highlights appear on opposing hero damage and refresh during sustained fights.
   - Lane troopers, jungle creeps, and objectives do not trigger highlights.
   - Press `ESC` → **Hero Damage Indicator Settings** to toggle Spectate Wedge / Circle Ring, pick a color, and test hold and fade timing.
   - Enter an active play match or tutorial and confirm the mod stays inert.

---

## Architecture & Developer Setup

The codebase is split between a Rust companion helper (`helper/`) and a Source 2 Panorama mod (`mod/panorama/`):

```mermaid
flowchart LR
    MS["Match Source\n(ReplayFileAdapter / LiveSourceTvAdapter)"] --> DD["Damage Decoder\n(haste protobuf parser)"]
    DD --> HE["Highlight Engine\n(12-slot hold, seek, death clear)"]
    HR["Hero Resolver\n(localization + slot remap)"] --> HE
    BS["Bridge Server\n(127.0.0.1:18791 HTTP PNG)"] <--> HE
    BS <-->|"GET /heartbeat, /slot/0..11, /settings"| PT["Panorama Top-Bar Renderer\n(hud_spectate_bar + ESC Settings)"]
```

### Project Documentation

- [GLOSSARY.md](GLOSSARY.md): Domain terminology
- [docs/adr/0001-spectator-only-in-game-mod.md](docs/adr/0001-spectator-only-in-game-mod.md): Spectator-only architecture and VAC-safety guardrails
- [docs/adr/0002-tech-stack-and-rust-helper.md](docs/adr/0002-tech-stack-and-rust-helper.md): Tech stack and Rust helper rationale
- [docs/TEST_PLAN.md](docs/TEST_PLAN.md): Automated and live-client verification tiers
- [docs/SHOWCASE_PLAN.md](docs/SHOWCASE_PLAN.md): Showcase and release bundle specification
- [docs/backlog/README.md](docs/backlog/README.md): Project epics and stories

### Developer Commands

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

### Current Scope

- **Spectator-only**: Built for live spectators, casters, and replay playback. Active gameplay is intentionally unsupported.
- **Unified hero damage trigger**: Any opposing hero damage (`>= 1` HP or shield) activates the portrait highlight; non-hero sources (troopers, creeps, objectives, self, teammates) are excluded.

### Roadmap

- **Damage source color-coding**: Distinct highlight styling for primary fire vs. ability vs. melee damage.
- **Storefront publishing**: Listing on GameBanana and the Deadlock Mod Manager catalog.

### License & Attribution

- **License**: Proprietary — **All Rights Reserved**. See [LICENSE](LICENSE) for details (`publish = false` in `helper/Cargo.toml`).
- **Third-Party Attribution**: Source 2 replay and broadcast protobuf decoding uses the [`haste`](https://github.com/deadlock-api/deadlock-api) crate by `deadlock-api`, licensed under the MIT License.
