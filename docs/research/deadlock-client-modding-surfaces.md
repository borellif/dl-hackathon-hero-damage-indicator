# Deadlock Client Modding Surfaces and Panorama UI Capabilities

**Ticket:** WF-001 ("Deadlock client modding surfaces and Panorama UI capabilities")  
**Purpose:** Establish what official and community client-side **In-Game Mod** surfaces exist for Valve's *Deadlock* (internal codename `citadel`, Source 2 engine), whether custom styling and JavaScript/TypeScript logic can run inside the top-bar Hero portrait HUD, what tooling exists to inspect/compile/package Panorama assets, and what remains unverified pending inspection of a local Deadlock installation.

---

## Executive Summary

1. **Client HUD mods are packaged as unsigned Source 2 VPK archives (`pak01_dir.vpk`–`pak99_dir.vpk`)** placed in `game/citadel/addons/` and mounted by adding `Game citadel/addons` to `SearchPaths` in `game/citadel/gameinfo.gi`. Deadlock has no official Steam Workshop integration yet; distribution relies on GameBanana and open-source mod managers (e.g., Deadlock Mod Manager).
2. **Deadlock's `gameinfo.gi` matchmaking check allows `FileSystem`/`SearchPaths` edits** while blocking `-tools` mode and edits to seven protected engine sections (`Engine2`, `MaterialSystem2`, `NetworkSystem`, `Particles`, `RenderSystem`, `SceneSystem`, `WorldRenderer`).
3. **Custom Panorama XML (`.vxml_c`), CSS (`.vcss_c`), and JavaScript (`.vjs_c`) all load and execute in client addons**, as proven by active open-source Deadlock UI mods (including top-bar/Spectator HUD mods and a live JS-driven chat translator). However, Valve has removed or restricted `$.AsyncWebRequest` in Deadlock Panorama, and **which exact combat/damage JS bindings or CSS states Deadlock exposes inside the top-bar Hero portrait HUD (`citadel_hud_top_bar` / `citadel_hud_top_bar_player`) is not verified from public sources and must be inspected locally.**
4. **Inspection and decompilation are mature** via **Source 2 Viewer** (`ValveResourceFormat`) and Deadlock's built-in **Panorama Debugger (`F6`)**, whereas **compilation** relies on Valve's `resourcecompiler.exe` via community-assembled Source 2 SDK toolkits (**CSDK**, adapted from Dota 2 / CS2 Workshop Tools) plus community build wrappers and `VPKEdit`/`vpkeditcli` for VPK packing.

---

## Part 1: Verified Primary-Source Facts

### 1. Packaging, Installation, and Loading of Client HUD Mods

#### VPK Archive Packaging and Priority Rules
* Deadlock loads client-side **In-Game Mod** assets (HUD layouts, stylesheets, scripts, textures, sounds, models) from Source 2 Valve Pack (`.vpk`) archives placed in:
  ```text
  <SteamLibrary>/steamapps/common/Deadlock/game/citadel/addons/
  ```
  Sources: [deadlock-mod-manager/deadlock-mod-manager](https://github.com/deadlock-mod-manager/deadlock-mod-manager), [deadlockmods.app](https://deadlockmods.app/), [deadlockmodding.pages.dev](https://deadlockmodding.pages.dev/).
* Addon VPKs must follow the two-digit sequential directory-index naming convention: `pak01_dir.vpk`, `pak02_dir.vpk`, …, `pak99_dir.vpk`. Three-digit or arbitrarily named VPKs are ignored by the engine. Sources: [deadlockmods.app](https://deadlockmods.app/), [Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection).
* **Conflict precedence:** Lower-numbered archives take priority over higher-numbered ones (e.g., a file in `pak01_dir.vpk` overrides the same internal path in `pak02_dir.vpk` and overrides stock assets in `game/citadel/pak01_dir.vpk` when `citadel/addons` precedes `citadel` in `SearchPaths`). Source: [deadlockmods.app](https://deadlockmods.app/).

#### Mounting via `gameinfo.gi` and Valve's Matchmaking Integrity Gate
* Source 2 configures mounted directories via `game/citadel/gameinfo.gi` under `FileSystem { SearchPaths { ... } }`. Source: [Valve Developer Community — Gameinfo.gi](https://developer.valvesoftware.com/wiki/Gameinfo.gi).
* To mount client addons ahead of stock assets, modders and mod managers insert `Game citadel/addons` into `SearchPaths` while retaining `Mod citadel` and `Write citadel` (omitting `Mod`/`Write` can break default keybinding configs such as `user_keys_default`):
  ```text
  SearchPaths
  {
      Game_UILanguage    citadel_*LANGUAGE*
      Game_LowViolence   citadel_lv

      Game               citadel/addons
      Mod                citadel
      Write              citadel

      Game               citadel
      Game               core
  }
  ```
  Sources: [deadlock-mod-manager/deadlock-mod-manager](https://github.com/deadlock-mod-manager/deadlock-mod-manager), [deadlockmodding.pages.dev](https://deadlockmodding.pages.dev/), [deadlockmods.app](https://deadlockmods.app/).
* **Valve's `gameinfo.gi` matchmaking check (verified from game localization files):** Deadlock's `citadel_main_english.txt` (tracked in [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock)) contains the exact error string:
  > *"Unable to enter matchmaking while any party member is running Tools-mode, or has unsupported changes to the following sections of their 'gameinfo.gi': Engine2, MaterialSystem2, NetworkSystem, Particles, RenderSystem, SceneSystem, WorldRenderer"*
* Notably, `FileSystem` / `SearchPaths` is **not** in that restricted list, which allows `Game citadel/addons` VPK overrides to load during normal play and **Spectator** sessions without triggering the matchmaking block, provided the seven restricted engine sections remain unmodified and `-tools` mode is not active. Source: [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock).
* **Update / permission pitfalls:** Steam patches and file integrity checks routinely reset `gameinfo.gi` to stock (disabling mods until re-patched), and setting `gameinfo.gi` to read-only causes mod managers to fail with OS permission errors (`os error 5` / `os error 13`). Sources: [deadlock-mod-manager/deadlock-mod-manager](https://github.com/deadlock-mod-manager/deadlock-mod-manager), [deadlockmods.app](https://deadlockmods.app/).

#### Distribution Ecosystem (No Official Steam Workshop Yet)
* Deadlock currently has **no official in-game Steam Workshop** browser or Workshop Tools DLC. Source: [deadlockmods.app](https://deadlockmods.app/), [deadlockmodding.pages.dev](https://deadlockmodding.pages.dev/).
* Community distribution centers on GameBanana and open-source mod managers that automate `gameinfo.gi` patching, `pakNN_dir.vpk` numbering, profiles, and conflict detection:
  * **Deadlock Mod Manager** (`deadlock-mod-manager/deadlock-mod-manager`, cross-platform Tauri/React app): [GitHub](https://github.com/deadlock-mod-manager/deadlock-mod-manager) / [deadlockmods.app](https://deadlockmods.app/)
  * **Grimoire** (`Slush97/grimoire`): [GitHub](https://github.com/Slush97/grimoire)
  * **Simple Deadlock Mod Manager** (`jayyd-kit/simple-deadlock-mod-manager`): [GitHub](https://github.com/jayyd-kit/simple-deadlock-mod-manager)

---

### 2. Panorama UI Capabilities in Deadlock's Top-Bar HUD

#### Source 2 Panorama Architecture and Compiled Formats
* Deadlock's HUD and menus are built on Valve's **Panorama** UI framework (a panel tree styled with a custom CSS subset and scripted via V8 JavaScript/TypeScript). Sources: [Valve Developer Community — Panorama](https://developer.valvesoftware.com/wiki/Panorama), [Panorama/Styles](https://developer.valvesoftware.com/wiki/Panorama/Styles), [Panorama/Javascript](https://developer.valvesoftware.com/wiki/Panorama/Javascript).
* Source 2 does **not** load raw `.xml`, `.css`, or `.js` text files directly from mod VPKs at runtime; assets must be compiled into Valve Resource File (`_c`) binary containers:
  * `.xml` -> `.vxml_c` (compiled Panorama layout)
  * `.css` -> `.vcss_c` (compiled Panorama stylesheet)
  * `.js` -> `.vjs_c` (compiled Panorama JavaScript)
  * `.ts` -> `.vts_c` / `.vjs_c` (compiled Panorama TypeScript/JavaScript)
  Sources: [Valve Developer Community — Resource Compiler](https://developer.valvesoftware.com/wiki/Resource_Compiler), [source2.wiki](https://source2.wiki/), [ValveResourceFormat/ValveResourceFormat](https://github.com/ValveResourceFormat/ValveResourceFormat), [deadlockmodding.pages.dev](https://deadlockmodding.pages.dev/).
* **Resource container format & signing:** Source 2 `_c` files begin with a 16-byte VRF header (`FileSize`, `HeaderVersion`, `Version`, `BlockOffset`, `BlockCount`) followed by a FourCC block table (`RERL`, `REDI`, `DATA`, etc.). Individual compiled Panorama `_c` files do not carry a cryptographic signature that blocks client addon loading; VPK-level CRC32 entries and RSA signatures are an archive-level mechanism for official Valve pak files, whereas community `citadel/addons/pakNN_dir.vpk` files load unsigned. Furthermore, [ValveResourceFormat](https://github.com/ValveResourceFormat/ValveResourceFormat) specifically updated its Panorama parser to not reject Panorama resources whose internal CRC32 does not match. Sources: [s2v.app](https://s2v.app), [ValveResourceFormat/ValveResourceFormat](https://github.com/ValveResourceFormat/ValveResourceFormat), [source2.wiki](https://source2.wiki/).

#### Target Top-Bar HUD Files
* Deadlock's top HUD bar and per-player Hero portrait cards live in Panorama layout files under `panorama/layout/`:
  * `citadel_hud_top_bar.xml` (compiled: `citadel_hud_top_bar.vxml_c`)
  * `citadel_hud_top_bar_player.xml` (compiled: `citadel_hud_top_bar_player.vxml_c`)
* These exact paths are confirmed both by engine crash diagnostics on outdated HUD mods (`FATAL ERROR: Unable to find child '...' in layout file 'Panorama\layout\citadel_hud_top_bar.xml'`) and by open-source HUD mod repositories targeting `citadel_hud_top_bar.vxml_c` and `citadel_hud_top_bar_player`. Sources: [Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection), [Hantu-Raya/hp-colors-preset-builder](https://github.com/Hantu-Raya/hp-colors-preset-builder).

#### Can Client Mods Run Custom Panorama JavaScript (`.vjs_c`)?
* **Yes — custom Panorama XML, CSS, and compiled JavaScript (`.vjs_c`) all execute inside Deadlock client addons.** Primary open-source evidence:
  1. **[Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection)**: Explicitly describes its mods as folders of *"Panorama layouts, scripts and styles that compiles into one `pakNN_dir.vpk` for the game's addons folder"*, shipping complex dynamic UI mods including **Observer HUD** (a tournament **Spectator**/**Caster** HUD with custom top bar, team banners/logos, series scores, picks/bans, and interactive Escape-menu setup), **Buff Timer / Minimap Trackers**, **HP Colors**, and **ShowRank** (top-bar Hero portrait badges and rank display).
  2. **[c1375rick/BabelTower](https://github.com/c1375rick/BabelTower)**: An open-source real-time in-game chat translation mod for Deadlock that compiles custom Panorama JS (`.vjs_c`), CSS (`.vcss_c`), and a modified `chat.xml` (`.vxml_c`) into a `pak` addon, intercepting `oninputsubmit`, polling/manipulating Panorama UI panels, and communicating with a local Node.js bridge via a custom IPC channel (`BTIPC`).
  3. **[mntbliss/Deadlock-QoL-HUD-Mod](https://github.com/mntbliss/Deadlock-QoL-HUD-Mod)**: File-based HUD mod compiling custom CSS/config into `.vcss_c` and `.vxml_c` inside `game/citadel/addons/pak01_dir.vpk`.
  4. **[Predi-i/Deadlock-UI-Mods](https://github.com/Predi-i/Deadlock-UI-Mods)**: Open-source QoL UI mods compiled via [Predi-i/Deadlock-Mod-Compiler](https://github.com/Predi-i/Deadlock-Mod-Compiler).

#### Known Panorama JS Restrictions and Engineering Constraints
* **`$.AsyncWebRequest` restricted/removed:** While Source 2 Panorama historically exposed `$.AsyncWebRequest` for HTTP calls (documented on [Valve Developer Community — Panorama/Javascript](https://developer.valvesoftware.com/wiki/Panorama/Javascript)), Valve removed or locked down `$.AsyncWebRequest` in Deadlock Panorama (gated behind strict whitelists or launch parameters such as `-unrestrictedwebrequests`). This forced [c1375rick/BabelTower](https://github.com/c1375rick/BabelTower) to replace `$.AsyncWebRequest` with a local IPC workaround (`BTIPC`).
* **Standard Panorama JS primitives:** Source 2 Panorama exposes the V8 global `$` object (`$.GetContextPanel()`, `$.CreatePanel()`, `$.Schedule()`, `$.Msg()`, `$.RegisterEventHandler()`, `$.RegisterForUnhandledEvent()`) and `GameEvents` in Source 2 games (primarily documented for Dota 2). Sources: [Valve Developer Community — Panorama/Overview/Javascript](https://developer.valvesoftware.com/wiki/Panorama/Overview/Javascript), [Panorama/Javascript](https://developer.valvesoftware.com/wiki/Panorama/Javascript). *Important caveat: which specific `GameEvents` or Citadel-native JS bindings Deadlock actually exposes is **not** confirmed from public docs — see Part 2.*
* **Full-file override fragility and mod collisions:** Because VPK overrides replace entire compiled `.vxml_c` / `.vcss_c` files:
  * Any Valve patch that adds or renames a child panel ID expected by C++ in `citadel_hud_top_bar.xml` causes a fatal crash until the mod's XML is rebased against the updated stock layout.
  * Two HUD mods that both override `citadel_hud_top_bar.vxml_c` cannot coexist unless manually merged (e.g., Hantu-Raya's dedicated ShowRank + Top Bar Plus merge tools). Source: [Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection).
* **Distinct server-side modding frameworks (out of scope for client-only live spectating):** Tools like **[paralin/modlock](https://github.com/paralin/modlock)** run custom game logic on servers via WebAssembly and protobufs for custom game modes; they are not a client-side **In-Game Mod** surface for spectating official/live matches.

---

### 3. Existing Tooling for Inspecting, Decompiling, Compiling, and Packing

| Stage | Tool | Primary Source | Role & Caveats |
| :--- | :--- | :--- | :--- |
| **VPK Browse & `_c` Decompile** | **Source 2 Viewer** (`ValveResourceFormat` / `Source2Viewer-CLI`) | [GitHub](https://github.com/ValveResourceFormat/ValveResourceFormat), [CLI Guide](https://github.com/ValveResourceFormat/ValveResourceFormat/blob/master/docs/guides/command-line.md), [s2v.app](https://s2v.app) | Primary tool to open `game/citadel/pak01_dir.vpk` and decompile `.vxml_c`, `.vcss_c`, `.vjs_c`, `.vts_c` back to readable `.xml`/`.css`/`.js`/`.ts` (`-e "vjs_c,vxml_c,vcss_c,vts_c" -d`). |
| **Live In-Game UI Inspection** | **Panorama Debugger (`F6`)** | Built into Deadlock client ([Valve Developer Community — Panorama](https://developer.valvesoftware.com/wiki/Panorama)) | Press `F6` in-game to inspect the live panel DOM tree, active CSS classes, computed styles, and layout file paths. Known client quirk: `F6` sometimes fails to dismiss cleanly without restarting. |
| **Depot & Schema Tracking** | **GameTracking-Deadlock** | [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock) | Automated GitHub mirror of Deadlock localization strings, protobufs, schemas, and depot diffs. Does not mirror all raw decompiled `.xml` layout files directly. |
| **Asset Compilation (`_c`)** | **`resourcecompiler.exe` + CSDK** | [Valve Developer Community — Resource Compiler](https://developer.valvesoftware.com/wiki/Resource_Compiler), [source2.wiki](https://source2.wiki/), [deadlockmodding.pages.dev](https://deadlockmodding.pages.dev/) | Valve's native Source 2 compiler (`game/bin/win64/resourcecompiler.exe`). Because Deadlock has no official Workshop Tools DLC yet, modders use community-assembled **CSDK** packages (e.g., CSDK 12/13 / Reduced CSDK adapted from Dota 2 / CS2 Workshop Tools). |
| **Compilation Wrappers** | **Predi's Deadlock Mod Compiler**, **S2QC**, custom repo scripts | [Predi-i/Deadlock-Mod-Compiler](https://github.com/Predi-i/Deadlock-Mod-Compiler), [Hantu-Raya `build_hud_3d_heroes.ps1`](https://github.com/Hantu-Raya/Deadlock-mods-collection/blob/main/build_hud_3d_heroes.ps1), [mntbliss/Deadlock-QoL-HUD-Mod](https://github.com/mntbliss/Deadlock-QoL-HUD-Mod) | PowerShell / Bun pipelines automating `resourcecompiler.exe` invocation, MD5 incremental caching, and VPK packaging. |
| **VPK Packing** | **VPKEdit (`vpkeditcli`)** | [craftablescience/VPKEdit](https://github.com/craftablescience/VPKEdit) | Used by Deadlock mod build scripts (e.g., `Hantu-Raya/Deadlock-mods-collection`) to pack compiled `_c` directory trees into `pakNN_dir.vpk`. **Caveat:** VPKEdit's own README notes it does *not* parse/preview Source 2 `_c` resource types and directs users to Source 2 Viewer for inspecting Source 2 assets. |
| **Mod Installation & Load Order** | **Deadlock Mod Manager** (and Grimoire / Simple DMM) | [deadlock-mod-manager/deadlock-mod-manager](https://github.com/deadlock-mod-manager/deadlock-mod-manager), [Slush97/grimoire](https://github.com/Slush97/grimoire), [jayyd-kit/simple-deadlock-mod-manager](https://github.com/jayyd-kit/simple-deadlock-mod-manager) | Manages `gameinfo.gi` patching, `pak01_dir.vpk`–`pak99_dir.vpk` ordering, profiles, and one-click GameBanana installs. |

---

## Part 2: Unverified / Unknown Items (Require Local Deadlock Install Inspection)

The following critical facts **cannot be verified solely from public documentation or GitHub summaries** and **must be checked directly against a local Deadlock Steam installation** before WF-004 can issue a final architectural verdict:

1. **Exact DOM structure and native CSS states of `citadel_hud_top_bar` / `citadel_hud_top_bar_player`:**
   * Does Deadlock's C++ `CitadelHudTopBarPlayer` panel already toggle any built-in damage or combat CSS classes (e.g., `.TakingDamage`, `.Damaged`, `.InCombat`) or animate a damage-trail bar on top-bar Hero portraits?
   * Which exact child panels, IDs, and health/shield progress bar attributes exist inside `citadel_hud_top_bar.vxml_c` and `citadel_hud_top_bar_player.vxml_c` in the current patch?
2. **Exact Panorama JavaScript API surface exposed inside Deadlock's live client (and Spectator / replay mode):**
   * Does Deadlock ship any stock `.vjs_c` / `.vts_c` scripts inside `game/citadel/pak01_dir.vpk`, and what global JS objects/namespaces (beyond `$`) exist in its V8 context?
   * Most critically for **Hero Damage** and **Damage Source Color-Coding** (cross-cutting with WF-002): Does Deadlock's Panorama JS runtime expose `GameEvents.Subscribe(...)` or any `Citadel*` JS API with **Hero Damage** events (victim, attacker, **Primary Fire Damage** vs. **Ability Damage**)? Or is Panorama JS blind to combat events and limited to polling DOM health-bar values (which cannot distinguish Hero Damage from trooper/creep/objective damage or distinguish Primary Fire Damage from Ability Damage)?
3. **Current-patch execution of custom `.vjs_c` scripts in `citadel/addons`:**
   * Deadlock patches frequently. Confirm with a minimal hello-world `.vxml_c` + `.vjs_c` addon that custom JavaScript still executes without error in (a) sandbox/practice, (b) replay playback, (c) live **Spectator** view, and (d) live matchmaking.
   * Confirm whether `$.AsyncWebRequest` is completely removed or only restricted in the current patch, and if a local companion bridge (like Babel Tower's `BTIPC`) is needed if Panorama JS lacks native Hero Damage data.
4. **Stock `game/citadel/gameinfo.gi` in the current patch:**
   * Verify the exact `SearchPaths` block and confirm Valve has not added `FileSystem` or Panorama script validation rules in recent patches.
5. **Compilation workflow on Linux (developer workstation constraint):**
   * `resourcecompiler.exe` and CSDK/Predi/Hantu-Raya build scripts are Windows-based (`.exe` + PowerShell). Verify locally whether Deadlock's install ships any Linux/Windows compiler binaries under `game/bin/`, whether `resourcecompiler.exe` from Dota 2 / CS2 / CSDK works cleanly under Wine/Proton on Linux, or whether `.vxml_c` / `.vcss_c` / `.vjs_c` VRF resource containers can be generated directly cross-platform (e.g., via a lightweight script wrapping UTF-8 payloads in the VRF container format, if Deadlock's Panorama loader accepts uncompressed/un-precompiled VRF `DATA` blocks).

### Recommended Local Inspection Commands

Once a local Deadlock install (`<DEADLOCK_DIR>/game/citadel/`) is available:

```bash
# 1. Extract and decompile all Panorama UI files (layouts, styles, scripts) from Deadlock's base VPK
Source2Viewer-CLI -i "<DEADLOCK_DIR>/game/citadel/pak01_dir.vpk" \
  -e "vxml_c,vcss_c,vjs_c,vts_c" \
  -o "./scratch/decompiled_panorama" \
  -d

# 2. Locate all top-bar and script files
find ./scratch/decompiled_panorama -iname "*top_bar*" -o -name "*.js" -o -name "*.ts"

# 3. Inspect stock gameinfo.gi
cat "<DEADLOCK_DIR>/game/citadel/gameinfo.gi"
```

And in-game (practice/replay/**Spectator** mode):
* Press **`F6`** to open the **Panorama Debugger**, click a top-bar Hero portrait, and inspect the live panel class list, child health/shield bars, and bound layout/CSS files while a Hero takes **Primary Fire Damage**, **Ability Damage**, and trooper/objective damage.
