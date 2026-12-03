# Deadlock Hero Damage Event & Source Data Availability

**Ticket:** WF-002 (blocks [WF-004: Feasibility verdict and architectural direction](../wayfinder/tickets/WF-004-feasibility-verdict.md))  
**Scope:** Primary-source investigation into what live match, HUD, network, and external telemetry data Valve's *Deadlock* exposes for detecting **Hero Damage**, distinguishing **Primary Fire Damage** from **Ability Damage** (and specific abilities), and driving either an **In-Game Mod** or an **External Overlay** in **Spectator** view vs. active gameplay.

---

## Executive Summary

1. **At the Source 2 network / replay layer, full Hero Damage & source attribution data exists.** Deadlock's protobuf user message `CCitadelUserMessage_Damage` (`k_EUserMsg_Damage`, ID `300`) carries `entindex_attacker`, `entindex_victim`, `attacker_class`, `victim_class`, `entindex_inflictor`, `entindex_ability`, `ability_id`, `citadel_type` (`ECitadelDamageType`: bullet, ability, melee), `damage`, `health_lost`, `damage_absorbed`, and post-damage HP/shield pools — sufficient to isolate **Hero Damage** (HP + shield damage from another Hero, excluding troopers, jungle creeps, objectives, and self-damage) and support **Damage Source Color-Coding**.
2. **Deadlock has no official Game State Integration (GSI) and no client-accessible combat log file.** Unlike CS2 and Dota 2, Valve has not implemented `gamestate_integration` HTTP JSON pushes for Deadlock, and `citadel_combatlog_file` is a server-side (`sv`) / `devonly` ConVar unavailable to clients or **Spectators** on official servers.
3. **Deadlock's Panorama UI supports compiled custom JS (`.vjs_c`), but its client JS bindings are locked down compared to Dota 2 Custom Games.** While `citadel_hud_top_bar.xml` and `citadel_hud_top_bar_player.xml` control top-bar hero portraits and community mods run custom `.vjs_c` scripts, Deadlock's `client.dll` does not expose Dota 2's open `Entities`/`Players` JS singletons; whether Panorama JS can directly read `CCitadelUserMessage_Damage` or top-bar damage-source state natively is unverified and requires inspecting a local Deadlock install.
4. **Live SourceTV HTTP broadcast streaming (`haste` + `deadlock-api`) is the strongest verified non-invasive telemetry channel for Spectators and Casters.** Valve's Source 2 broadcast infrastructure serves live spectate fragments over HTTP (`steamcontent.com/tv/...` or custom server `tv_broadcast_url` via `hltv-relay`), which the Rust `haste` parser decodes into `CCitadelUserMessage_Damage` events across all 12 heroes. This can drive either an **External Overlay** (OBS Browser Source) or a localhost-bridged **In-Game Mod** (a pattern already proven in community Deadlock HUD mods).
5. **Spectator view has full-map visibility; active gameplay is Fog-of-War restricted.** Standard SourceTV broadcasts and `.dem` replays include global damage events for all heroes across the map, whereas active gameplay clients receive only server-permitted visibility within Fog of War and PVS.

---

## 1. Deadlock Panorama UI & Top-Bar HUD Surface

### 1.1 Native Top-Bar Files & Structure

Deadlock runs on Valve's Source 2 **Panorama UI** framework, compiling XML layouts, CSS stylesheets, and JavaScript logic into binary `.vxml_c`, `.vcss_c`, and `.vjs_c` assets inside the game's VPK archives ([Valve Developer Wiki — Panorama](https://developer.valvesoftware.com/wiki/Panorama); [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock)).

Verified primary-source layout files governing the top HUD bar:
- `panorama/layout/citadel_hud_top_bar.xml` — Top-level container for team rosters, match clock, and objective meters (e.g., `IdolCashInMeter`, `IdolCashInMeterTeam1`, `IdolCashInMeterTeam2`, `KothInCashMeter`), frequently surfaced in game layout logs after patches ([SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock); [mntbliss/Deadlock-QoL-HUD-Mod](https://github.com/mntbliss/Deadlock-QoL-HUD-Mod)).
- `panorama/layout/citadel_hud_top_bar_player.xml` (and companion styles) — Individual hero portrait/player card slots within the top bar, targeted by community HUD and observer mods ([Predi-i/Deadlock-UI-Mods](https://github.com/Predi-i/Deadlock-UI-Mods); [Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection)).
- `citadel_hud_damage_report` (damage recap / summary panel) — Displays attacker and damage-category breakdowns (bullet, ability, melee, shields/mitigation) fed by C++ (`CTakeDamageInfo` and user messages) for the local or followed hero ([Deadworks Schema DB](https://deadworks.net/); [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock)).

### 1.2 Panorama JavaScript Execution & API Boundaries

- **Custom JS is executable in Deadlock HUD mods:** Community projects such as [Predi-i/Deadlock-UI-Mods](https://github.com/Predi-i/Deadlock-UI-Mods) and [Kashiwardian/Deadlock-Observer-Mod](https://github.com/Kashiwardian/Deadlock-Observer-Mod) ship custom Panorama XML, CSS, and JavaScript compiled to `.vjs_c` via Source 2 resource compilers and loaded through VPK addons.
- **Core Source 2 `$` Panorama APIs:** Panorama runs on V8 and provides core `$` utilities (`$.GetContextPanel()`, `$.Schedule()`, `$.Msg()`, `$.RegisterEventHandler()`, `$.RegisterForUnhandledEvent()`) documented in the [Valve Developer Wiki — Panorama JavaScript API](https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript/API).
- **Critical distinction vs. Dota 2 Custom Games:** Extensive global JS objects documented on Valve's wiki (`GameEvents`, `Entities`, `Players`, `CustomNetTables`) belong to **Dota 2's Custom Games** `client.dll` bindings ([Valve Developer Wiki — Panorama JavaScript API](https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript/API)). Deadlock (`citadel` branch) exposes its own locked-down `client.dll` UI bindings tailored to its official HUD and menus rather than a 1:1 Dota 2 `Entities`/`Players` modding API.
- **Localhost HTTP bridge pattern exists in the wild:** Community HUD mod *Threat HUD* combines a `.vpk` Panorama JS mod with an external local companion process (`ThreatHudBridge.exe`), where Panorama JS polls `localhost` over HTTP for JSON state parsed from delayed Valve broadcast streams and updates HUD DOM elements without memory reading or DLL injection ([Threat HUD on GameBanana](https://gamebanana.com/)).
- **Unverified native top-bar damage bindings:** No public primary-source dump confirms whether `citadel_hud_top_bar_player` natively receives a per-portrait damage CSS class (or whether any native class distinguishes **Hero Damage** from trooper/creep damage, or **Primary Fire Damage** from **Ability Damage**). This must be verified on a local Deadlock install (see [Section 6](#6-verified-facts-vs-unknowns-requiring-local-install-inspection)).

---

## 2. Hero Damage Detection & Damage-Source Attribution (Protobuf & Engine Schemas)

### 2.1 `CCitadelUserMessage_Damage` (`k_EUserMsg_Damage`, ID `300`)

At the Source 2 network and replay layer, Deadlock emits dedicated damage user messages defined in [`deadlock/citadel_usermessages.proto`](https://github.com/SteamTracking/Protobufs/blob/master/deadlock/citadel_usermessages.proto) and mirrored in compiled client/server schemas ([SteamTracking/GameTracking-Deadlock `DumpSource2/schemas/client/CitadelUserMessageIds.h`](https://github.com/SteamTracking/GameTracking-Deadlock); [Deadworks](https://deadworks.net/); [`s2replay` Go protobuf bindings](https://github.com/paralin/s2replay)).

Key verified fields of `CCitadelUserMessage_Damage`:

| Field | Role for WF-002 Requirements |
|---|---|
| `entindex_victim` / `victim_class` | Identifies the damaged entity (filter to Hero pawns only). |
| `entindex_attacker` / `attacker_class` | Identifies the damage dealer (filter to Hero pawns only; check `entindex_attacker != entindex_victim` to exclude self-damage, and exclude troopers, jungle creeps, and objectives). |
| `entindex_inflictor` / `entindex_attacking_object` | Identifies intermediate projectiles, turrets, hazards, or spawned entities applying the damage. |
| `entindex_ability` / `ability_id` | Identifies the exact ability or item responsible when damage comes from an active/passive ability or item; `ability_id` resolves to an internal ability token name. |
| `citadel_type` | Deadlock-specific damage category corresponding to `ECitadelDamageType` (weapon/bullet vs. ability vs. melee). |
| `type` / `flags` | Source 2 engine `DamageTypes_t` and `TakeDamageFlags_t` bitmasks (e.g., critical hits, evasion/special flags). |
| `damage` / `pre_damage` / `health_lost` / `damage_absorbed` | Tracks raw damage, post-mitigation damage, HP lost, and shield/barrier absorption — directly matching our **Hero Damage** definition ("any HP or shield damage"). |
| `victim_health_new` / `victim_health_max` / `victim_shield_new` / `victim_shield_max` | Post-event victim HP and shield state. |
| `hitgroup_id` / `hits` / `origin` / `damage_direction` | Hitgroup (e.g., headshot), multi-hit count, and spatial origin/direction. |

Related network messages in the same protobuf suite:
- `CCitadelUserMessage_BulletHit` (ID `323`) — Per-shot bullet hit registration (`shotid`, hitgroup) ([Deadworks](https://deadworks.net/)).
- `CCitadelUserMsg_HeroKilled` (ID `319`) — Hero elimination event (`entindex_victim`, attacker, assisters) ([Deadworks](https://deadworks.net/)).
- `CMsgFireBullets` (`GE_FireBullets` in `citadel_gameevents.proto`) — Weapon discharge telemetry (`userid`/shooter, `ability`/`entindex_ability`, `origin`, `angles`, `spread`) ([SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs); [s2v.app](https://s2v.app/)).

### 2.2 Server/Client Engine Damage Pipeline (`CTakeDamageInfo` & `ECitadelDamageType`)

Under the hood, Deadlock's C++ damage pipeline constructs `CTakeDamageInfo` with `m_hAttacker`, `m_hInflictor`, `m_hAbility`, `m_flDamage`, `m_flPreResistDamage`, `m_flAfterBuffDamage`, `m_bitsDamageType` (`DamageTypes_t`), `m_nDamageFlags` (`TakeDamageFlags_t`), and `m_eCitadelDamageType` (`ECitadelDamageType`) ([s2v.app](https://s2v.app/); [Deadworks](https://deadworks.net/)).

Verified `ECitadelDamageType` members in Deadlock's Source 2 schemas ([s2v.app](https://s2v.app/); [Deadworks](https://deadworks.net/)):
- `CITADEL_DAMAGETYPE_BULLET` — Weapon/bullet damage definitions (`CCitadelWeaponInfo.m_eDamageType`).
- `CITADEL_DAMAGETYPE_ABILITY` — Ability-sourced damage (VData / active & passive abilities).
- `CITADEL_DAMAGETYPE_MELEE` — Melee damage.

### 2.3 Answering the Classification Questions

1. **Can we detect Hero Damage specifically from another Hero (excluding troopers, jungle creeps, objectives, and self-damage)?**
   - **Yes, at the `CCitadelUserMessage_Damage` layer.** By cross-referencing `entindex_attacker` and `entindex_victim` against the active entity table (Hero pawn entities vs. trooper/neutral/objective NPCs, or inspecting `attacker_class`/`victim_class`), requiring `entindex_attacker != entindex_victim`, and checking `(health_lost > 0 || damage_absorbed > 0 || damage > 0)`, every **Hero Damage** instance (both HP and shield) is cleanly isolated.
   - **Not confirmed inside standalone Panorama JS** without either native C++ bindings (to be checked locally) or an external parser feeding the UI.

2. **Can we distinguish Primary Fire Damage vs. Ability Damage (and specific abilities)?**
   - **Yes, at the `CCitadelUserMessage_Damage` layer.** Combining `citadel_type` (`CITADEL_DAMAGETYPE_BULLET` vs. `CITADEL_DAMAGETYPE_ABILITY` vs. `CITADEL_DAMAGETYPE_MELEE`) with `entindex_ability` and `ability_id` separates weapon fire from abilities and identifies the exact ability/item token.
   - **Nuance to verify on a real replay:** Some hero abilities deal bullet-typed damage or modify primary weapon shots, and active/passive items populate `entindex_ability`/`ability_id`. Confirming how `citadel_type` and `ability_id` behave for edge cases (weapon-empowering abilities, gun-damage items, melee, DoT ticks, turrets/summons) requires inspecting live `.dem` replay output.

---

## 3. External Data Channels for an External Overlay (or Hybrid Mod)

| Mechanism | Available in Deadlock? | Can Power Real-Time Hero Damage? | Primary-Source Details & Constraints |
|---|---|---|---|
| **Official Game State Integration (GSI)** | **No** | No | Valve has not implemented `cfg/gamestate_integration/` HTTP JSON telemetry for Deadlock (unlike CS2 and Dota 2) ([Deadlock Forums / playdeadlock.com](https://forums.playdeadlock.com/)). |
| **Combat Log File (`citadel_combatlog_file`)** | **Server/Dev only** | No (on Valve servers) | `citadel_combatlog_file` is flagged server-side (`sv`) and `devonly` ([s2v.app](https://s2v.app/); [SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock)). Clients and **Spectators** on official Valve servers cannot enable it. Client `condebug` / `con_logfile` capture console text, but standard client console output does not emit structured all-hero damage logs. |
| **Live SourceTV / HLTV HTTP Broadcast + `haste`** | **Yes** | **Yes (for Spectators / Casters)** | Source 2 streams live spectate fragments over HTTP (`steamcontent.com/tv/...` on Valve servers, or `tv_broadcast 1` + `tv_broadcast_url` into [`deadlock-api/hltv-relay`](https://github.com/deadlock-api/hltv-relay) on custom servers). [`haste`](https://github.com/blukai/haste) (also maintained inside [`deadlock-api/deadlock-api`](https://github.com/deadlock-api/deadlock-api)) supports `features = ["broadcast", "deadlock"]` to decode live HTTP streams and `.dem` replays, including `CCitadelUserMessage_Damage`. |
| **Deadlock Community REST API (`deadlock-api.com`)** | **Yes (metadata & stream URLs)** | Indirectly (bootstraps stream URL) | [`https://api.deadlock-api.com/docs`](https://api.deadlock-api.com/docs) exposes `GET /v1/matches/active` and `GET /v1/matches/live/urls` to discover active matches and live spectate broadcast URLs (mirroring Steam GC `CMsgClientToGCSpectate*` / `GetActiveMatches` `broadcast_url` fields in [`SteamTracking/Protobufs`](https://github.com/SteamTracking/Protobufs)). Does not stream tick-by-tick damage over REST itself; pair the broadcast URL with `haste`. |
| **Existing Tournament / Caster HUD Ecosystem** | **Yes (layout/OBS)** | Layout base only | Projects like [`Kashiwardian/Deadlock-Observer-Mod`](https://github.com/Kashiwardian/Deadlock-Observer-Mod) and [`cravvnn/deadlock-citadelcast`](https://github.com/cravvnn/deadlock-citadelcast) combine Panorama top-bar layout overrides (e.g., shifting the top bar down by ~55px for OBS alignment) with OBS Browser Source graphics. None currently wire live `CCitadelUserMessage_Damage` parsing into top-bar **Portrait Highlights**. |
| **Localhost Companion Bridge + Panorama JS** | **Proven pattern** | **Yes (with broadcast sync)** | Proven by *Threat HUD* (`ThreatHudBridge.exe` + Panorama `.vpk` JS querying `localhost`), allowing a Rust/`haste` broadcast parser to drive either an **External Overlay** (OBS Browser Source) or an **In-Game Mod** (native top-bar **Portrait Highlights**) without memory reading or DLL injection. |

### Timing & Synchronization Constraint for Broadcast Streaming

- **Official Valve matchmaking live spectate** enforces a mandatory server-side anti-ghosting delay (typically several minutes behind live players; community bridge tools note ~60–90+ seconds to several minutes depending on mode).
- For an **active player**, a broadcast-stream pipeline is unusable for real-time combat indicators due to that delay.
- For a **Spectator** or **Caster** watching live spectate (or replaying a `.dem` file), the in-game client is *already* consuming that exact delayed SourceTV broadcast (or `.dem` file). Synchronizing the `haste` parser's tick clock with the Spectator's playback tick (or running a custom tournament server with `tv_delay 0` + `hltv-relay`) makes real-time-aligned **Portrait Highlights** and **Damage Source Color-Coding** technically viable.

---

## 4. Spectator View vs. Active Gameplay Differences

| Dimension | Active Gameplay | Spectator View (Live Spectate & Replays) |
|---|---|---|
| **Fog of War & PVS** | Strict server-side visibility culling. Enemy health bars and network damage events for enemies out of line-of-sight/vision are suppressed to prevent wallhacks. | Standard SourceTV broadcasts and `.dem` replays record globally (`tv_transmitall 1` model), transmitting entity state and `CCitadelUserMessage_Damage` for **all 12 heroes** regardless of team vision (unless explicitly locked to single-team fog). |
| **Top-Bar Health Visibility** | Shows team composition, alive/dead status, respawn timers, and allied health; enemy floating/detailed health obeys line-of-sight rules. | Persistent top-bar status, health pools, ultimate readiness, and souls for both teams simultaneously. |
| **SourceTV Broadcast Alignment** | Delayed by minutes relative to what the live player sees on screen — unsuitable for live play and potentially problematic competitively if used to infer off-screen state. | Aligned to the exact broadcast/replay stream the **Spectator** or **Caster** is watching (and `tv_delay` is configurable on custom dedicated servers). |
| **Practical Feasibility** | Severely limited: cannot detect unseen enemy-vs-ally or hidden-source damage cleanly, and risks crossing Valve's competitive-fairness boundary if surfacing non-vanilla tactical telemetry. | High feasibility: full 12-hero `CCitadelUserMessage_Damage` visibility via SourceTV/replay stream, directly matching our primary **Spectator** / **Caster** audience. |

---

## 5. Implications for Architecture (Input to WF-004)

Two viable data-driven paths emerge for **Spectators** and **Casters** (pending local-install verification of Path A):

1. **Path A — Pure In-Game Panorama Mod (Unverified — depends on local install check):** Only viable if Deadlock's `client.dll` natively exposes either (a) a per-portrait Hero-damage event/class on `citadel_hud_top_bar_player`, or (b) a Panorama JS event hook that receives attacker + damage-type/ability info for all 12 heroes in **Spectator** view. Based on Deadlock's locked-down Panorama JS globals, pure Panorama is **unlikely** to expose attacker/ability source data for all 12 top-bar portraits natively.
2. **Path B — `haste` SourceTV / Replay Stream Parser -> Localhost Daemon -> External Overlay (OBS Browser Source) OR Panorama JS Top-Bar Mod (Verified data availability):**
   - Data availability is **100% confirmed** in `CCitadelUserMessage_Damage` (`citadel_usermessages.proto`).
   - Supports strict **Hero Damage** filtering (HP + shield, Hero attacker -> Hero victim, no creeps/troopers/objectives/self-damage) AND **Damage Source Color-Coding** (**Primary Fire Damage** vs. **Ability Damage** and even per-ability IDs).
   - Works cleanly for **Spectator** live broadcasts (`steamcontent.com/tv/...` or custom server `hltv-relay`) and local `.dem` replays, with zero memory reading or process injection.
   - Main engineering challenge to validate: cleanly discovering the active Spectator's match/broadcast URL (or local `.dem` file) and keeping the external parser's tick synchronized with the Spectator client's current playback tick (especially during replay scrubbing/pausing).

---

## 6. Verified Facts vs. Unknowns Requiring Local Install Inspection

### Verified from Primary Sources
- `CCitadelUserMessage_Damage` (`k_EUserMsg_Damage`, ID `300`) exists in `deadlock/citadel_usermessages.proto` with attacker, victim, inflictor, ability, damage type (`citadel_type`), HP lost, and shield absorption fields.
- `ECitadelDamageType` defines `CITADEL_DAMAGETYPE_BULLET`, `CITADEL_DAMAGETYPE_ABILITY`, and `CITADEL_DAMAGETYPE_MELEE` in Deadlock's Source 2 schemas.
- Deadlock has **no** official Game State Integration (GSI), and `citadel_combatlog_file` is server-side (`sv`) / `devonly`.
- Deadlock's top bar is built with Panorama XML/CSS (`panorama/layout/citadel_hud_top_bar.xml`, `citadel_hud_top_bar_player.xml`), and Deadlock HUD mods can compile and execute custom `.vjs_c` scripts (including `localhost` HTTP polling via companion bridges).
- Live SourceTV HTTP broadcasts (`steamcontent.com/tv/...` and `deadlock-api/hltv-relay`) and `.dem` replays can be parsed with `haste` (`features = ["broadcast", "deadlock"]`), and `api.deadlock-api.com` exposes `/v1/matches/active` and `/v1/matches/live/urls`.
- Replays and standard SourceTV streams contain full-map `CCitadelUserMessage_Damage` events for all 12 heroes, unlike Fog-of-War-restricted active gameplay.

### Concrete Unknowns Requiring Local Deadlock Install Inspection

Run these checks against a local Deadlock Steam installation before finalizing WF-004:

1. **Exact Panorama JS globals & events exposed by Deadlock's current `client.dll`:**
   - *How to check:* Launch Deadlock with `-dev -console`, open the console (`F7`), and run `cl_panorama_script_help` (or `cl_panorama_script_help_2`) and `dump_panorama_events` (plus `con_logfile` / `condump` to save output).
   - *Question answered:* Does Deadlock's Panorama JS expose any damage event, entity health reader, or `Citadel*` JS API that reports attacker and damage source for all 12 heroes in **Spectator** view?
2. **Exact XML/CSS/JS of `citadel_hud_top_bar` and `citadel_hud_top_bar_player`:**
   - *How to check:* Open `game/citadel/pak01_dir.vpk` with [Source 2 Viewer (VRF)](https://valveresourceformat.github.io/) and decompile `panorama/layout/citadel_hud_top_bar*.vxml_c`, companion `.vcss_c`, and any `.vjs_c` scripts; also inspect live in a replay with `-dev` + `F6` (Panorama Inspector) while a hero takes **Hero Damage** vs. trooper damage.
   - *Question answered:* What exact CSS classes, panel IDs, and data bindings exist on top-bar portraits today (e.g., is there already a damage/health-drop class, or only health bar width)?
3. **Whether `$.AsyncWebRequest` (or `fetch`) to `http://127.0.0.1` currently works inside Deadlock HUD `.vjs_c` scripts:**
   - *How to check:* Test a minimal `.vjs_c` HUD script calling a local HTTP server in a local replay/sandbox match.
   - *Question answered:* Can a `haste` localhost daemon push **Portrait Highlight** events directly into the native in-game top bar, or must we use an **External Overlay** (OBS Browser Source)?
4. **Exact `CCitadelUserMessage_Damage` field values for edge cases in a real Deadlock `.dem` replay:**
   - *How to check:* Parse a local Deadlock `.dem` replay with `haste` and print `CCitadelUserMessage_Damage` rows alongside resolved attacker/victim entity class names and ability tokens.
   - *Question answered:*
     - What exact `attacker_class`/`victim_class` values (or entity class names like `CCitadelPlayerPawn`) identify Heroes vs. troopers, jungle creeps, turrets/McGinnis summons, and objectives?
     - How do `citadel_type`, `entindex_ability`, and `ability_id` distinguish **Primary Fire Damage** from weapon-empowering abilities, gun-damage items (e.g., Toxic Bullets, Ricochet), and **Ability Damage**?
     - Does a live client in **active gameplay** receive `CCitadelUserMessage_Damage` for teammates taking damage off-screen, or only for local-hero/in-PVS interactions?
5. **How a Spectator client obtains the active match's SourceTV broadcast URL & playback tick:**
   - *How to check:* Watch a live match in-game with `-console` open and inspect `[HLTV Broadcast]` console lines (confirming whether the exact `steamcontent.com/tv/...` URL and current tick/fragment number are logged to console or readable via `con_logfile` / local HTTP cache).
   - *Question answered:* How can an external `haste` daemon auto-attach to whatever live match a **Spectator** or **Caster** opens and stay frame-synchronized with the in-game camera?

---

## Primary Sources Cited

- **Valve Protobuf Definitions (`citadel_usermessages.proto`, `citadel_gameevents.proto`, `citadel_gcmessages*.proto`):** [https://github.com/SteamTracking/Protobufs/blob/master/deadlock/citadel_usermessages.proto](https://github.com/SteamTracking/Protobufs/blob/master/deadlock/citadel_usermessages.proto) and [https://github.com/SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs)
- **Valve Deadlock Schema & File Tracking (`CitadelUserMessageIds.h`, ConVars, Panorama layouts):** [https://github.com/SteamTracking/GameTracking-Deadlock](https://github.com/SteamTracking/GameTracking-Deadlock)
- **Deadlock Engine Schemas & ConVars (`CTakeDamageInfo`, `ECitadelDamageType`, `citadel_combatlog_file`):** [https://s2v.app/](https://s2v.app/) and [https://deadworks.net/](https://deadworks.net/)
- **Valve Source 2 Panorama Documentation:** [https://developer.valvesoftware.com/wiki/Panorama](https://developer.valvesoftware.com/wiki/Panorama) and [https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript/API](https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript/API)
- **Source 2 Demo & Live Broadcast Parsers (`haste`, `hltv-relay`, `s2replay`, `deadlock-api`):**
  - [https://github.com/blukai/haste](https://github.com/blukai/haste)
  - [https://github.com/deadlock-api/deadlock-api](https://github.com/deadlock-api/deadlock-api)
  - [https://github.com/deadlock-api/hltv-relay](https://github.com/deadlock-api/hltv-relay)
  - [https://api.deadlock-api.com/docs](https://api.deadlock-api.com/docs)
  - [https://github.com/paralin/s2replay](https://github.com/paralin/s2replay)
- **Deadlock Panorama HUD & Observer Mod Reference Repositories:**
  - [https://github.com/Predi-i/Deadlock-UI-Mods](https://github.com/Predi-i/Deadlock-UI-Mods)
  - [https://github.com/mntbliss/Deadlock-QoL-HUD-Mod](https://github.com/mntbliss/Deadlock-QoL-HUD-Mod)
  - [https://github.com/Kashiwardian/Deadlock-Observer-Mod](https://github.com/Kashiwardian/Deadlock-Observer-Mod)
  - [https://github.com/Hantu-Raya/Deadlock-mods-collection](https://github.com/Hantu-Raya/Deadlock-mods-collection)
  - [https://github.com/cravvnn/deadlock-citadelcast](https://github.com/cravvnn/deadlock-citadelcast)
