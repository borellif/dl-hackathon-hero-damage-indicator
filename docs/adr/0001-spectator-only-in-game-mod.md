# Spectator-Only In-Game Mod Architecture (Option A)

We are building a **Spectator**-only **In-Game Mod** for Deadlock that triggers a **Portrait Highlight** on the top HUD bar whenever a Hero takes **Hero Damage** (any enemy-hero damage, excluding troopers, creeps, objectives, and self-damage), using a VAC-safe out-of-process `haste` SourceTV/replay helper app bridged to a thin Panorama VPK addon unless local Deadlock inspection reveals native Panorama Hero Damage bindings.

## Considered Options

- **External Overlay (OBS Browser Source / transparent window)**: Rejected because aligning an external overlay across different monitor sizes, resolutions, HUD scales, and OBS setups is too finicky for general **Spectators** and does not meet the goal of a true Deadlock mod.
- **Active-gameplay support**: Rejected because Deadlock's active match client is Fog-of-War restricted and a Hero-only **Portrait Highlight** during live play would leak hidden enemy ambushes (e.g., jungle ganks), violating fair-play boundaries.
- **Memory reading / DLL injection**: Rejected unconditionally due to permanent VAC / Game Ban risk.
- **Damage Source Color-Coding (Primary Fire vs. Ability / specific ability)**: Deferred out of scope to keep the hackathon MVP focused on reliable **Hero Damage** detection.

## Consequences

- Requires verifying Panorama VPK compilation (`resourcecompiler.exe` on Windows) and Panorama-to-localhost bridge mechanics on the local Deadlock install (`C:\Program Files (x86)\Steam\steamapps\common\Deadlock`) before locking build architecture and implementation Stories.
- Valve patches can reset `gameinfo.gi` or update `citadel_hud_top_bar*.xml`, so the build/install workflow must keep stock layout rebasing and `gameinfo.gi` setup clean and documented.
