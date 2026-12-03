# Deadlock VAC, `sv_pure`, and Modding Policy Implications (WF-003)

> **Ticket:** [WF-003](../wayfinder/tickets/WF-003-vac-and-modding-policy.md)  
> **Blocks:** [WF-004 — Feasibility verdict and architectural direction](../wayfinder/tickets/WF-004-feasibility-verdict.md)  
> **Purpose:** Establish concrete Valve Anti-Cheat (VAC), `sv_pure` / file-consistency, and matchmaking / tournament policy constraints for implementing a Deadlock **Portrait Highlight** and **Damage Source Color-Coding** feature for **Spectators**, **Casters**, and optionally active players.

---

## Executive Summary

1. **Memory reading, DLL injection, and process hooks are a hard NO.** Official Valve policies ([Steam Support VAC FAQ](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74), [Valve Dota 2 Anti-Cheat Announcement](https://www.dota2.com/newsentry/3677788723152833273)) explicitly treat live client memory reading and binary/DLL modification as bannable cheating, with permanent, non-appealable bans—even for read-only third-party apps and professional players.
2. **Purely out-of-process External Overlays carry the lowest ban risk (zero to negligible),** provided they consume official or passive disk/HTTP interfaces (GSI, `-condebug`, or `.dem` replays) rather than reading process memory. However, **native Game State Integration (GSI) does not currently exist in Deadlock**, and `.dem` replay parsing is post-match rather than live.
3. **Client VPK In-Game Mods (`gameinfo.gi` + `citadel/addons`) are currently tolerated in practice for visual/UI and Spectator HUD mods, but carry structural fragility and future policy risk.** Valve has no official Deadlock modding policy, routinely overwrites `gameinfo.gi` on patches, has already restricted `gameinfo.gi` `ConVars` overrides in matchmaking, and has Source 2 precedents (Dota 2 removing `-override_vpk`; CS2 enforcing signed VPKs) showing it can lock down client overrides without warning.
4. **Client Panorama JavaScript (`.vjs_c`) overrides sit in a higher-risk gray zone than pure CSS/XML/asset swaps.** While sandboxed inside Panorama without DLL injection, script overrides are explicitly flagged for caution by Steam Support, break frequently on patches (causing fatal startup crashes), and cross into cheating / tournament disqualification territory if they expose hidden or unfair gameplay information during active play.
5. **Spectator/Caster vs. active-player scope is a critical policy boundary.** Showing map-wide **Hero Damage** and **Damage Source Color-Coding** on the top HUD bar is benign and valuable for **Spectators** and **Casters** in custom lobbies or replays, but in active matchmaking it risks violating fair-play rules (and GameBanana/tournament policies) if it surfaces non-obvious combat or ability information across the map.

---

## 1. Concrete VAC & Policy Risk Profile by Approach

| Approach | Mechanism | Observed VAC / Game Ban Risk | Kick / Disconnect / Breakage Risk | Policy / Fair-Play Constraints |
| :--- | :--- | :--- | :--- | :--- |
| **a. Client VPK Overrides (`gameinfo.gi` / `citadel/addons` — Assets, Panorama CSS & XML)** | Mount `citadel/addons` in `game/citadel/gameinfo.gi`; ship `.vpk` overrides for UI layout/styling/textures | **Low (current observed)**; **Medium (future policy risk)** — no official Valve allowlist | **High operational churn** — patches reset `gameinfo.gi`; outdated XML causes fatal startup crashes; `ConVars` edits block matchmaking | Cosmetic/UI overrides tolerated today; GameBanana & Valve forbid unfair competitive advantages |
| **b. Client Panorama JavaScript (`.vjs_c` / `panorama/scripts`)** | Decompile/recompile Source 2 `.vjs_c` scripts inside `citadel/addons` VPK | **Low-to-Medium (current)**; **Medium-to-High (if active-play advantage or Valve locks scripts)** | **High** — frequent Panorama API/file changes break compiled `.vjs_c`; vulnerable to future VPK signature / `sv_pure` enforcement | Steam Support advises caution with scripts; any hidden-state surfacing or automation risks bans and GameBanana removal |
| **c. Out-of-Process GSI / `-condebug` Console Logs / `.dem` Replays** | Native HTTP push (GSI, *unavailable in Deadlock*), passive `console.log` tailing (`-condebug`), or offline `.dem` file parsing | **Zero** (GSI & `.dem`) to **Negligible** (`-condebug` passive text read) | **Low** (no client file tampering); console log schema/availability may change without notice | Fully compliant when no memory is read; GSI (where Valve supports it) is explicitly perspective-scoped for fairness |
| **d. Memory Reading / DLL Injection / Hooks** | `ReadProcessMemory`, injected `.dll`, DirectX/Panorama hooks, external memory scanners | **Critical / Unacceptable** — permanent VAC and/or Game Ban | **High** — Trusted Mode / VAC authentication errors; `-insecure` blocks all VAC-secured servers | Strictly prohibited under Steam Subscriber Agreement & Valve's Source 2 anti-cheat policy (zero tolerance, including pros) |

### 1a. Client VPK Overrides (`gameinfo.gi` / `citadel/addons`) for Assets, Panorama CSS & XML

- **How it works:** Deadlock (Source 2) reads search paths from `steamapps/common/Deadlock/game/citadel/gameinfo.gi`. Modders and tools like [Deadlock Mod Manager](https://deadlockmods.app/) ([GitHub](https://github.com/deadlock-mod-manager/deadlock-mod-manager)) add `Game citadel/addons` to `SearchPaths` and place `.vpk` archives (e.g., `pak01_dir.vpk`) in `game/citadel/addons/` to override stock assets and Panorama UI layouts/styles.
- **Official Valve VAC stance:** According to the [Steam Support VAC FAQ](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74), VAC targets identifiable cheat signatures and modifications to core executable files or DLLs designed to grant an unfair advantage. Steam advises users to *"use caution when installing any game modifications like scripts or custom skins, and only download custom content from trusted sources,"* warning that attackers can disguise cheats as custom content. Separately, the [Steam Support "Disconnected by VAC" FAQ](https://help.steampowered.com/en/faqs/view/22C0-03D0-AE4B-04E8) states that *"modifying game files and/or in-game textures"* can trigger session disconnects preventing entry to secure servers (which is a kick/block rather than a permanent VAC ban, resolved by removing custom files and verifying integrity).
- **Deadlock community & tooling evidence:** [Deadlock Mod Manager](https://deadlockmods.app/) documents that Valve has published **no official modding policy** for Deadlock, that purely client-side cosmetic/UI `.vpk` overrides do not patch the game executable and have no known VAC ban reports solely for cosmetic use, and that **all mods are used at the user's own risk** because Valve can change enforcement at any time.
- **Hidden policy risk (Historical Source 2 Precedent):** Valve has previously tolerated VPK/loose-file overrides during early lifecycles only to lock them down once abused:
  - In **Dota 2 (2015)**, Valve disabled `-override_vpk` in matchmaking after players replaced map assets for competitive advantage (e.g., turning trees into pumpkins), replacing it with a heavily restricted `-enable_addons` whitelist (HUDs, icons, voice lines, minimap—blocking models/materials/particles).
  - In **Counter-Strike 2**, Valve enforces cryptographically signed VPKs (`pak01_dir.vpk`) and pure-server validation; modified archives trigger `"Pure server: file does not match the server's file"` kicks or VAC verification errors.

### 1b. Client Panorama JavaScript / Script Modifications (`.vjs_c`)

- **How it works:** Source 2's [Panorama UI framework](https://developer.valvesoftware.com/wiki/Panorama) uses XML layouts, CSS styling, and client-side JavaScript ([VDC: Panorama/Javascript](https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript)). In Deadlock, shipped scripts are compiled into binary `.vjs_c` files under `panorama/scripts/`. Modders decompile `.vjs_c` files (e.g., via Source 2 Viewer), edit logic, recompile, and pack them into `citadel/addons` VPKs.
- **VAC & enforcement profile:**
  - Because `.vjs_c` executes inside the engine's own Panorama JavaScript runtime rather than injecting an external DLL or modifying binaries, purely visual HUD script overrides (such as custom **Spectator** HUDs hosted on [GameBanana's Deadlock Hub](https://gamebanana.com/games/20948)) have not been documented to trigger signature-based VAC bans on their own.
  - **However, `.vjs_c` carries meaningfully higher risk than pure CSS/XML:**
    1. [Steam Support VAC FAQ](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74) explicitly calls out *"scripts"* as modifications requiring caution.
    2. Under the [Steam Subscriber Agreement (SSA)](https://store.steampowered.com/subscriber_agreement/), Valve may restrict or terminate accounts for cheats, automation, or unauthorized modifications granting an unfair advantage. Any Panorama script that exposes restricted telemetry, tracks hidden timers/resources, or automates player actions violates both Valve's rules and [GameBanana Deadlock Rules](https://gamebanana.com/games/20948).
    3. Compiled `.vjs_c` overrides are brittle: routine Deadlock UI patches change Panorama panels and bindings, causing `FATAL ERROR` startup crashes until mods are recompiled.
    4. If Valve introduces VPK signature verification or `sv_pure`-style script whitelisting in Deadlock, `.vjs_c` overrides will be the first layer blocked in matchmaking.

### 1c. Out-of-Process GSI / Console Log Parsing / Replay File Reading

- **Game State Integration (GSI):**
  - Officially built by Valve into CS:GO/CS2 ([VDC: CS:GO Game State Integration](https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Game_State_Integration)) and Dota 2 (`-gamestateintegration`), pushing JSON snapshots over HTTP POST to a local receiver.
  - **VAC risk: Zero.** Because GSI is a first-party, perspective-scoped API (active players only receive local player state; **Spectators** receive full match state), it is Valve's canonical safe pattern for **External Overlays**.
  - **Deadlock status:** **Not currently implemented in Deadlock** (as of verified community/forum tracking on [forums.playdeadlock.com](https://forums.playdeadlock.com/)). It cannot be relied on today unless Valve ships it in a future update.
- **Console Log Parsing (`-condebug` -> `console.log`):**
  - Uses Source 2's built-in `-condebug` launch parameter ([VDC: Command Line Options](https://developer.valvesoftware.com/wiki/Command_Line_Options)) to flush developer console output to a local text file, which an out-of-process **External Overlay** can tail.
  - **VAC risk: Negligible / effectively zero.** No process injection, no memory reading, and no binary or VPK modification. Community tools (including [Deadlock Mod Manager](https://deadlockmods.app/)) use `-condebug` without VAC issues.
  - **Constraint:** Limited strictly to whatever diagnostic lines the vanilla client chooses to print to console (Valve can alter or suppress log lines at any time).
- **Replay File (`.dem`) Reading:**
  - Deadlock saves downloaded match replays locally as Source 2 `.dem` files in `game/citadel/replays/`. Open-source parsers (e.g., `demofile-net` adaptations) parse `.dem` files entirely out-of-process.
  - **VAC risk: Zero.** Static file I/O on disk never touches the running game process or secure servers.
  - **Constraint:** Post-match / recorded replay analysis only—cannot drive a live **Spectator** HUD unless the game writes a readable live stream to disk (unverified for live matchmaking spectating).

### 1d. Memory Reading / DLL Injection / Hooks

- **VAC & Game Ban Risk: Critical / Unacceptable.**
- **Primary Valve enforcement precedents:**
  1. **Steam Support VAC Policy:** [VAC System FAQ](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74) explicitly states that modifications targeting core executables or DLLs trigger **permanent, non-negotiable VAC bans** that Steam Support cannot remove. [Disconnected by VAC FAQ](https://help.steampowered.com/en/faqs/view/22C0-03D0-AE4B-04E8) explicitly lists DLL injectors and Cheat Engine as conflicting/prohibited software.
  2. **Valve Source 2 Memory-Reading Policy (Dota 2, Feb 2023):** In [*Cheaters Will Never Be Welcome in Dota*](https://www.dota2.com/newsentry/3677788723152833273), Valve deployed a client-side memory honeypot and permanently banned **40,000+ accounts**, declaring unequivocally:
     > *"If you are running any application that reads data from the Dota client as you're playing games, your account can be permanently banned from playing Dota."*
     Valve explicitly stated this applies to **all players, including professionals** competing in Valve-sponsored events.
  3. **Valve Source 2 Third-Party Hook Enforcement (Dota 2 Overplus, Feb 2024):** Valve issued a second massive permanent ban wave targeting Overplus users (including high-MMR and pro accounts) for memory-reading / client-hooking features and skin-changing, in sharp contrast to compliant Overwolf apps that only consume official public APIs.
  4. **Counter-Strike Trusted Mode:** Per [Steam Support: Trusted Mode](https://help.steampowered.com/en/faqs/view/09A0-4879-4353-EF95), Valve actively blocks unsigned third-party DLL injections by default; bypassing injection restrictions results in a VAC ban.
  5. **`-insecure` Does Not Rescue Live Use:** Passing `-insecure` disables VAC ([VDC: Valve Anti-Cheat](https://developer.valvesoftware.com/wiki/Valve_Anti-Cheat); [VDC: Command Line Options](https://developer.valvesoftware.com/wiki/Command_Line_Options)), which **blocks connection to VAC-secured matchmaking and live broadcast servers**. It is only usable for offline/local development or offline `.dem` replay inspection.

---

## 2. `sv_pure`, File Consistency, and Valve's Deadlock Modding History

### How Source / Source 2 File Consistency Works

According to the [Valve Developer Wiki: Pure Servers](https://developer.valvesoftware.com/wiki/Pure_Servers):
- `sv_pure 0`: No file consistency enforcement; clients may load custom local files/VPKs.
- `sv_pure 1`: Enforces a server-defined `pure_server_whitelist.txt`, requiring core assets `from_steam` unless explicitly whitelisted.
- `sv_pure 2`: Strictest mode; ignores custom whitelists and forces all core assets from official Steam archives.

In Source 2 titles, Valve combines server-side asset integrity with signed VPK archives and backend client configuration validation rather than relying solely on legacy Source 1 `sv_pure` cvars.

### Deadlock Enforcement Across Modes

| Context | File Consistency / `sv_pure` Behavior in Deadlock | Practical Impact on Mods |
| :--- | :--- | :--- |
| **Matchmaking (Standard / Ranked)** | Backend integrity checks validate `gameinfo.gi` `ConVars` and reject `-insecure` clients. Modified `ConVars` (FOV, aspect ratio, shadow/lighting removal) trigger matchmaking/queue blocks. | `citadel/addons` `SearchPaths` for visual/UI VPKs currently still load, **but** any `ConVars` tampering or malformed `gameinfo.gi` blocks queuing, and patches regularly reset `gameinfo.gi`. |
| **Private / Custom Lobbies** | Hosted through Deadlock's custom match flow (`Play -> Custom Match` / `private_lobby_create`) with dedicated **Spectator** slots. | Community tournaments routinely run custom Spectator HUD VPK mods (`citadel/addons`) in custom lobby **Spectator** slots without disconnects. (Valve-hosted lobbies still run Valve server validation; `-insecure` cannot join VAC-secured Valve servers.) |
| **Live Spectating** | Connects to Valve's live match broadcast infrastructure (SourceTV/CitadelTV model). | Client-side `citadel/addons` VPK HUD overrides currently load while spectating live matches; `-insecure` blocks connecting to secure servers. |
| **Replay Playback (`.dem`)** | Plays locally from downloaded `.dem` files in `game/citadel/replays/`; no matchmaking server enforces `sv_pure`. | Lowest server-enforcement friction; local client VPK overrides work cleanly, and `-insecure` can be used for offline tooling. **Warning:** Running memory readers/injectors *without* `-insecure` still exposes the Steam session to VAC. |

### History of Valve Restrictions & Anti-Cheat Updates in Deadlock

1. **September 26, 2024 ("09-26-2024 Update"):** On the official [Deadlock Forums](https://forums.playdeadlock.com/), Valve introduced Deadlock's *"initial Anti-Cheat detection system"* (including the mid-match "turn cheater into a frog" or instant-ban-and-nullify mechanic) set initially to conservative detection while Valve developed a more extensive *"v2"* anti-cheat system.
2. **Ongoing Anti-Cheat Iterations (2024–2026):** Subsequent major Deadlock updates (including the *City Never Sleeps* update noted on [forums.playdeadlock.com](https://forums.playdeadlock.com/)) include backend *"Improved anti-cheat"* changes, though Valve does not disclose detection internals. Deadlock ([AppID 1422450](https://store.steampowered.com/app/1422450/Deadlock/), [SteamDB](https://steamdb.info/app/1422450/)) remains in early development with iterative anti-cheat deployment.
3. **`gameinfo.gi` `ConVars` Crackdown & Patch Resets:** Players previously injected custom `ConVars` into `gameinfo.gi` to alter FOV, aspect ratios, lighting/shadows, character outlines, and experimental health bars. Valve implemented integrity checks blocking modified `ConVars` in matchmaking ([forums.playdeadlock.com](https://forums.playdeadlock.com/)). Furthermore, Deadlock patches routinely overwrite `gameinfo.gi`, stripping custom `SearchPaths` until re-applied.
4. **What Valve Has *Not* Blocked Yet:** As of verified documentation from [Deadlock Mod Manager](https://deadlockmods.app/) and [GameBanana](https://gamebanana.com/games/20948), Valve has **not** globally disabled `citadel/addons` VPK loading for client-side cosmetic/UI mods, nor has it published a formal written modding ban or whitelist policy for Deadlock.

---

## 3. Practical Implications: Spectators & Casters vs. Active Players

### For Spectators and Professional Casters

- **Zero Tolerance for Account Ban Risk:** Professional **Casters** and tournament producers operate on real, often public/partnered Steam accounts. Under Valve's [VAC policy](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74) and [Dota 2 anti-cheat precedent](https://www.dota2.com/newsentry/3677788723152833273), **any architecture involving memory reading, DLL injection, or process hooks is disqualified**—a single false positive or policy sweep causes an irreversible ban.
- **Broadcast Reliability Risk (Patch Fragility):** Because Deadlock patches frequently overwrite `gameinfo.gi` and change Panorama XML/JS internals, an **In-Game Mod** using `citadel/addons` VPK overrides carries **live broadcast crash risk** (`FATAL ERROR` on startup after a hotfix) or silent deactivation mid-event. Any **In-Game Mod** intended for **Casters** must be trivial to disable/revert cleanly (vanilla toggle) before a broadcast.
- **Tournament Precedent & Organizer Approval:** Community tournaments (e.g., [Death Slam Events](https://dse.gg/), Deadlock Fight Night, Deadlock Night Shift) already use custom **Spectator** HUD VPK mods (team logos, series trackers, CC/status indicators, mid-boss timers) in custom lobby spectator slots because Valve's native spectator HUD is still maturing. Even so, **Casters** should disclose any **In-Game Mod** to tournament organizers and avoid modifying `ConVars` or running unauthorized scripts.
- **Why an External Overlay Is Policy-Optimal (If Data Exists):** An out-of-process **External Overlay** fed by passive data (future official GSI, `-condebug`, or `.dem` replay parsing) completely eliminates both VAC risk and game-crash risk on broadcast machines. Its only constraint is data availability (investigated in WF-001/WF-002).

### For Active Players (Optional Gameplay Mode)

- **Competitive Integrity & Fair-Play Boundary:**
  - Highlighting a hero's top-bar portrait whenever that hero takes **Hero Damage**—especially with **Damage Source Color-Coding** distinguishing **Primary Fire Damage** from **Ability Damage**—provides real-time situational awareness of off-screen fights and ability usage.
  - On [GameBanana](https://gamebanana.com/games/20948), Deadlock section rules prohibit HUD mods that surface hidden or restricted information or grant an unfair competitive advantage over the default UI.
  - Competitive tournament rulesets (e.g., [Death Slam Events](https://dse.gg/)) strictly prohibit third-party competitive-advantage software, macros, and unauthorized gameplay modifications for competing players. Using a non-standard combat-awareness HUD mod during an official tournament match risks **disqualification** unless explicitly approved by the organizer.
  - Valve's [Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/) and [Dota 2 anti-cheat precedent](https://www.dota2.com/newsentry/3677788723152833273) establish that Valve enforces aggressively against mods that cross from cosmetics into gameplay advantage.
- **Design Constraint:** If an **In-Game Mod** architecture is chosen, it should be **scoped to Spectator / replay mode by default** (or strictly limited to information already visibly rendered on the stock active-player HUD) and must never surface fog-of-war or hidden enemy telemetry during active gameplay.

---

## 4. Verified Primary-Source Facts vs. Unknowns

### Verified Primary-Source Facts

- **VAC permanence & scope:** VAC bans are permanent, non-negotiable, and cannot be removed by Steam Support; VAC targets cheat signatures and executable/DLL modifications; Steam advises caution with scripts and custom skins ([Steam Support VAC FAQ](https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74)).
- **Game file modification disconnects:** Modifying game files/textures can trigger the non-ban *"Disconnected by VAC: You cannot play on secure servers"* error; DLL injectors and Cheat Engine conflict with VAC ([Steam Support Disconnected by VAC FAQ](https://help.steampowered.com/en/faqs/view/22C0-03D0-AE4B-04E8)).
- **Trusted Mode / DLL injection:** Valve blocks unsigned third-party DLL injection in Counter-Strike Trusted Mode and issues VAC bans for tampering that bypasses injection blocks ([Steam Support Trusted Mode FAQ](https://help.steampowered.com/en/faqs/view/09A0-4879-4353-EF95)).
- **Source 2 memory reading = permanent ban:** Valve permanently banned 40,000+ Dota 2 accounts via a memory-reading honeypot and stated that running *any* application that reads data from the client during games—including by pros—can result in a permanent ban ([Dota 2 Official Blog, Feb 2023](https://www.dota2.com/newsentry/3677788723152833273)).
- **Steam Subscriber Agreement authority:** Valve retains contractual authority to restrict or terminate accounts for cheats, automation, or unauthorized third-party modifications ([Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/)).
- **`sv_pure` & `-insecure` mechanics:** Source `sv_pure` (`0`/`1`/`2`) enforces server file whitelists ([VDC: Pure Servers](https://developer.valvesoftware.com/wiki/Pure_Servers)); `-insecure` disables VAC and prevents joining VAC-secured servers ([VDC: Valve Anti-Cheat](https://developer.valvesoftware.com/wiki/Valve_Anti-Cheat); [VDC: Command Line Options](https://developer.valvesoftware.com/wiki/Command_Line_Options)).
- **GSI architecture & absence in Deadlock:** Valve's GSI pushes perspective-scoped JSON via HTTP POST in CS/Dota 2 ([VDC: CS:GO GSI](https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Game_State_Integration)), but Deadlock does not currently ship native GSI ([forums.playdeadlock.com](https://forums.playdeadlock.com/)).
- **Deadlock anti-cheat rollout & `gameinfo.gi` behavior:** Valve added Deadlock's initial anti-cheat system on September 26, 2024 with ongoing backend updates ([forums.playdeadlock.com](https://forums.playdeadlock.com/)), routinely overwrites `gameinfo.gi` on patches, and restricts modified `ConVars` in `gameinfo.gi` during matchmaking.
- **No formal Valve Deadlock modding policy:** Both [Deadlock Mod Manager](https://deadlockmods.app/) ([GitHub](https://github.com/deadlock-mod-manager/deadlock-mod-manager)) and [GameBanana](https://gamebanana.com/games/20948) confirm Valve has no written Deadlock modding policy; client-side cosmetic/UI VPK mods via `citadel/addons` are widely used without confirmed VAC bans, while unfair-advantage mods are prohibited by GameBanana and used at user risk.

### Explicit Unknowns & Empirical Gaps

1. **Deadlock "v2" Anti-Cheat Internals & Future VPK Lockdown:** Valve does not disclose what Deadlock's evolving backend anti-cheat inspects. It is **unknown** whether Valve scans `citadel/addons` VPKs / compiled `.vjs_c` scripts today, or whether Valve will deprecate `gameinfo.gi` `SearchPaths` overrides (matching Dota 2's 2015 `-override_vpk` removal or CS2's signed-VPK enforcement) prior to Deadlock's full release.
2. **Exact Server-Side `sv_pure` / File-Consistency Configuration in Deadlock:** Valve has not published Deadlock's server-side whitelist or exact `sv_pure` enforcement rules across matchmaking, Valve-hosted custom lobbies, and live spectating servers. Differences between matchmaking and live spectating beyond `ConVars` validation require direct empirical testing on a live client.
3. **Future Official Deadlock GSI / Broadcast API:** It is **unknown** whether or when Valve plans to ship native Game State Integration (GSI) or an official observer/broadcast API for Deadlock.
4. **Future Valve-Sponsored Deadlock Tournament Broadcast Rules:** Because Deadlock is still in early development, no official Valve Major/esports broadcast rulebook exists yet; official policy on **Caster** Panorama VPK mods vs. **External Overlays** in Valve-run events is **unknown**.
5. **Active-Player Client Data Exposure (Overlap with WF-001/WF-002):** Whether Deadlock's Panorama UI or console log receives enemy **Hero Damage** / damage-source events across the map during active gameplay (versus only in **Spectator**/replay mode) is an empirical client question—and directly determines whether enabling an **In-Game Mod** during active play would surface restricted information and violate fair-play rules.

---

## 5. Hard Design Constraints for WF-004

To keep **Spectators**, **Casters**, and players safe from VAC bans, matchmaking blocks, and tournament disqualification, any recommended architecture in [WF-004](../wayfinder/tickets/WF-004-feasibility-verdict.md) MUST satisfy:

1. **No Memory Reading, DLL Injection, or Process Hooks:** Hard red line across all modes (including read-only overlays and offline-unless-`-insecure` workarounds that could accidentally be left running in live sessions).
2. **No `gameinfo.gi` `ConVars` Tampering:** If an **In-Game Mod** uses `gameinfo.gi`, it may only mount a standard `citadel/addons` search path (never modify `ConVars`), and must clearly document patch-reset recovery and clean vanilla restoration.
3. **Spectator-First Fairness Scope:** Default to **Spectator** (live spectate + replay) mode; never surface hidden or fog-of-war enemy **Hero Damage** / **Ability Damage** data to active players.
4. **Prefer Out-of-Process Data Sources Where Viable:** If an out-of-process **External Overlay** (via `-condebug`, `.dem` replay parsing, or future official GSI) can deliver sufficient live **Hero Damage** fidelity, it eliminates both VAC/policy risk and patch-induced game crashes for **Casters**. If live fidelity requires an **In-Game Mod** (Panorama XML/CSS/JS VPK), treat it explicitly as "use at your own risk, Spectator-only recommended, expect patch maintenance, and disclose to tournament organizers."

---

## Primary Source Index

- Steam Support — *Valve Anti-Cheat (VAC) System*: https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74
- Steam Support — *Disconnected by VAC: You cannot play on secure servers*: https://help.steampowered.com/en/faqs/view/22C0-03D0-AE4B-04E8
- Steam Support — *Counter-Strike Trusted Mode*: https://help.steampowered.com/en/faqs/view/09A0-4879-4353-EF95
- Valve — *Steam Subscriber Agreement*: https://store.steampowered.com/subscriber_agreement/
- Valve Official Dota 2 Blog — *Cheaters Will Never Be Welcome in Dota* (Feb 2023): https://www.dota2.com/newsentry/3677788723152833273
- Valve Developer Wiki — *Pure Servers (`sv_pure`)*: https://developer.valvesoftware.com/wiki/Pure_Servers
- Valve Developer Wiki — *Valve Anti-Cheat*: https://developer.valvesoftware.com/wiki/Valve_Anti-Cheat
- Valve Developer Wiki — *Panorama*: https://developer.valvesoftware.com/wiki/Panorama
- Valve Developer Wiki — *Dota 2 Workshop Tools / Panorama / Javascript*: https://developer.valvesoftware.com/wiki/Dota_2_Workshop_Tools/Panorama/Javascript
- Valve Developer Wiki — *Counter-Strike: Global Offensive Game State Integration*: https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Game_State_Integration
- Valve Developer Wiki — *Command Line Options*: https://developer.valvesoftware.com/wiki/Command_Line_Options
- Valve — *Deadlock Official Forums (Patch Notes / Changelogs, incl. 09-26-2024 Anti-Cheat Update)*: https://forums.playdeadlock.com/
- Valve — *Deadlock Steam Store Page (AppID 1422450)*: https://store.steampowered.com/app/1422450/Deadlock/
- SteamDB — *Deadlock (AppID 1422450)*: https://steamdb.info/app/1422450/
- Deadlock Mod Manager — *Official Docs & Open-Source Repository*: https://deadlockmods.app/ and https://github.com/deadlock-mod-manager/deadlock-mod-manager
- GameBanana — *Deadlock Hub & Rules (Game ID 20948)*: https://gamebanana.com/games/20948
- Death Slam Events — *Community Deadlock Tournament Ruleset*: https://dse.gg/
