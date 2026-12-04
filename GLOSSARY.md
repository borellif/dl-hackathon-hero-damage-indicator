# Deadlock Hero Damage Indicator

A Deadlock mod that highlights hero portraits in the top HUD bar whenever a hero receives damage from another hero, helping spectators and casters spot fights immediately.

## Language

**Hero Damage**:
Any HP or shield damage dealt by one Hero (including Hero-owned summons/turrets and deferred Hero damage) to an opposing Hero, excluding damage from troopers, jungle creeps, objectives, teammates, or self-damage.
_Avoid_: Attack, hit, combat damage

**Primary Fire Damage**:
**Hero Damage** dealt specifically by a Hero's primary weapon fire (M1), as distinct from **Ability Damage**.
_Avoid_: M1 damage, bullet damage, basic attack

**Ability Damage**:
**Hero Damage** dealt by a Hero's active or passive ability rather than **Primary Fire Damage**.
_Avoid_: Spell damage, spirit damage

**Portrait Highlight**:
A visual indicator applied to a Hero's portrait in the top HUD bar when that Hero takes qualifying **Hero Damage**.
_Avoid_: Flash, glow, indicator box

**Damage Source Color-Coding**:
Distinct visual styling on a **Portrait Highlight** that distinguishes **Primary Fire Damage** from **Ability Damage** (or specific abilities).
_Avoid_: Damage colors, tinting

**Spectator**:
Anyone watching a Deadlock match in-game via live spectate or replay playback, encompassing both **Casters** and casual viewers.
_Avoid_: Viewer, observer

**Caster**:
A **Spectator** commentating on a competitive or professional Deadlock match.
_Avoid_: Broadcaster, commentator

**In-Game Mod**:
A client-side Deadlock modification that alters the game's own HUD directly (in **Spectator** view and/or active gameplay), as opposed to an **External Overlay**.
_Avoid_: Client hack, plugin

**External Overlay**:
An out-of-process display layer (such as an OBS browser source or companion app) driven by external match data rather than modifying Deadlock's in-game HUD.
_Avoid_: OBS widget, companion HUD
