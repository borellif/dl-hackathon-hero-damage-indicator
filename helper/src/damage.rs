//! Hero-vs-hero damage decoder and pause-accurate match clock.
//!
//! This module encapsulates all `haste` and `valveprotos` replay/broadcast
//! parsing behind a deep interface emitting [`HeroDamageEvent`] records and
//! discovered `(hero_id, team)` roster metadata.
//!
//! Both synchronous `.dem` replay parsing ([`haste::parser::Visitor`]) and
//! asynchronous SourceTV broadcast streaming ([`haste::parser::AsyncVisitor`])
//! are supported by [`DamageDecoder`].

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::path::Path;

use haste::demofile::{DemoFile, DemoHeaderError};
use haste::demostream::CmdHeader;
use haste::entities::{DeltaHeader, Entity, fkey_from_path};
use haste::fieldvalue::FieldValue;
use haste::fxhash;
use haste::parser::{AsyncVisitor, Context, ParseError, Parser, ParserError, Visitor};
use prost::Message as _;
use valveprotos::common::{CDemoClassInfo, CnetMsgTick, EDemoCommands, NetMessages};
use valveprotos::deadlock::{CCitadelUserMessageDamage, CitadelUserMessageIds};

const PLAYER_PAWN_SERIALIZER: &str = "CCitadelPlayerPawn";
const GAME_RULES_PROXY_SERIALIZER: &str = "CCitadelGameRulesProxy";

/// Team ID for Amber Hand (`m_iTeamNum == 2`).
pub const TEAM_AMBER: u8 = 2;

/// Team ID for Sapphire Flame (`m_iTeamNum == 3`).
pub const TEAM_SAPPHIRE: u8 = 3;

/// Default minimum **Hero Damage** threshold in HP + shield points.
pub const DEFAULT_MIN_DAMAGE: f32 = 1.0;

/// Default Deadlock build 6712+ tick interval (`1 / 64` seconds).
pub const DEFAULT_TICK_INTERVAL: f32 = 1.0 / 64.0;

const fn is_player_team(team: u8) -> bool {
    matches!(team, TEAM_AMBER | TEAM_SAPPHIRE)
}

const PLAYER_PAWN_HASH: u64 = fxhash::hash_bytes(PLAYER_PAWN_SERIALIZER.as_bytes());
const GAME_RULES_PROXY_HASH: u64 = fxhash::hash_bytes(GAME_RULES_PROXY_SERIALIZER.as_bytes());

const TEAM_HASH: u64 = fxhash::hash_bytes(b"m_iTeamNum");
const PAWN_HERO_ID_HASH: u64 =
    fkey_from_path(&["m_CCitadelHeroComponent", "m_spawnedHero", "m_nHeroID"]);

const GAME_START_TIME_HASH: u64 = fkey_from_path(&["m_pGameRules", "m_flGameStartTime"]);
const GAME_PAUSED_HASH: u64 = fkey_from_path(&["m_pGameRules", "m_bGamePaused"]);
const PAUSE_START_TICK_HASH: u64 = fkey_from_path(&["m_pGameRules", "m_nPauseStartTick"]);
const TOTAL_PAUSED_TICKS_HASH: u64 = fkey_from_path(&["m_pGameRules", "m_nTotalPausedTicks"]);

/// A single qualifying **Hero Damage** event decoded from a Deadlock replay or
/// SourceTV broadcast stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroDamageEvent {
    /// Pause-accurate match clock (`#GameTime`) in seconds at the time of the **Hero Damage** event.
    pub game_time_sec: f32,
    /// Victim's spawned Hero ID (`CCitadelPlayerPawn.m_CCitadelHeroComponent.m_spawnedHero.m_nHeroID`).
    pub victim_hero_id: u32,
    /// Total effective damage dealt (`health_lost as f32 + damage_absorbed`).
    pub damage_total: f32,
}

/// Diagnostic counters collected while decoding a replay or broadcast stream.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DamageStats {
    /// Total `CCitadelUserMessageDamage` packets observed (qualifying + excluded).
    pub total_damage_messages: u64,
    /// Protobuf decode errors encountered on class info, net tick, or damage messages.
    pub decode_errors: u64,
    /// Total emitted qualifying **Hero Damage** events.
    pub qualifying_events: u64,
    /// Qualifying events with `health_lost > 0` and `damage_absorbed == 0.0`.
    pub hp_only_events: u64,
    /// Qualifying events with `health_lost == 0` and `damage_absorbed > 0.0`.
    pub shield_only_events: u64,
    /// Qualifying events with `health_lost > 0` and `damage_absorbed > 0.0`.
    pub mixed_shield_hp_events: u64,
}

/// Visitor error returned by [`DamageDecoder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DamageDecoderError {
    /// Sentinel returned when a roster scan has discovered the requested number of heroes.
    RosterComplete,
}

impl fmt::Display for DamageDecoderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RosterComplete => write!(f, "target hero roster discovered"),
        }
    }
}

impl std::error::Error for DamageDecoderError {}

/// Errors returned when parsing a local `.dem` replay via [`DamageDecoder`].
#[derive(Debug)]
pub enum ParseDemoError {
    Io(io::Error),
    Header(DemoHeaderError),
    Parse(ParseError),
}

impl fmt::Display for ParseDemoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error reading demo: {err}"),
            Self::Header(err) => write!(f, "invalid demo header: {err}"),
            Self::Parse(err) => write!(f, "demo parse error: {err}"),
        }
    }
}

impl std::error::Error for ParseDemoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Header(err) => Some(err),
            Self::Parse(err) => Some(err),
        }
    }
}

impl From<io::Error> for ParseDemoError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<DemoHeaderError> for ParseDemoError {
    fn from(err: DemoHeaderError) -> Self {
        Self::Header(err)
    }
}

impl From<ParseError> for ParseDemoError {
    fn from(err: ParseError) -> Self {
        Self::Parse(err)
    }
}

/// Tracked metadata for a live Source 2 entity needed for **Hero Damage** filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EntityMetadata {
    serializer_name: String,
    team: Option<u8>,
    hero_id: Option<u32>,
}

impl EntityMetadata {
    /// Creates metadata for an entity with the given serializer name, team, and optional Hero ID.
    fn new(serializer_name: impl Into<String>, team: Option<u8>, hero_id: Option<u32>) -> Self {
        Self {
            serializer_name: serializer_name.into(),
            team,
            hero_id,
        }
    }

    #[cfg(test)]
    fn player_pawn(team: u8, hero_id: u32) -> Self {
        Self::new(PLAYER_PAWN_SERIALIZER, Some(team), Some(hero_id))
    }

    #[cfg(test)]
    fn npc(serializer_name: impl Into<String>, team: Option<u8>) -> Self {
        Self::new(serializer_name, team, None)
    }
}

/// Partial update of `CCitadelGameRulesProxy.m_pGameRules` clock fields.
///
/// Fields left as `None` preserve their previous values on [`MatchClock`].
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct GameRulesUpdate {
    pub game_start_time: Option<f32>,
    pub paused: Option<bool>,
    pub pause_start_tick: Option<i32>,
    pub total_paused_ticks: Option<i32>,
}

/// Pause-accurate Deadlock `#GameTime` clock reconstructed from `CnetMsgTick`,
/// `CSVCMsg_ServerInfo.tick_interval`, and `CCitadelGameRulesProxy.m_pGameRules`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchClock {
    net_tick: i64,
    tick_interval: f32,
    game_start_time: f32,
    paused: bool,
    pause_start_tick: i64,
    total_paused_ticks: i64,
}

impl Default for MatchClock {
    fn default() -> Self {
        Self::new(DEFAULT_TICK_INTERVAL)
    }
}

impl MatchClock {
    /// Creates a new [`MatchClock`] with the given tick interval (falling back to
    /// [`DEFAULT_TICK_INTERVAL`] if non-positive or non-finite).
    #[must_use]
    pub fn new(tick_interval: f32) -> Self {
        let valid_interval = if tick_interval > 0.0 && tick_interval.is_finite() {
            tick_interval
        } else {
            DEFAULT_TICK_INTERVAL
        };
        Self {
            net_tick: 0,
            tick_interval: valid_interval,
            game_start_time: 0.0,
            paused: false,
            pause_start_tick: 0,
            total_paused_ticks: 0,
        }
    }

    /// Updates `tick_interval` when `CSVCMsg_ServerInfo` supplies a valid positive interval.
    pub fn set_tick_interval(&mut self, tick_interval: f32) {
        if tick_interval > 0.0 && tick_interval.is_finite() {
            self.tick_interval = tick_interval;
        }
    }

    /// Updates the current server simulation tick from `CnetMsgTick.tick`.
    pub fn set_net_tick(&mut self, tick: u32) {
        self.net_tick = i64::from(tick);
    }

    /// Applies updated `CCitadelGameRulesProxy.m_pGameRules` clock fields.
    ///
    /// Fields passed as `None` leave their previous values intact.
    pub fn update_game_rules(&mut self, update: GameRulesUpdate) {
        if let Some(start_time) = update.game_start_time
            && start_time.is_finite()
        {
            self.game_start_time = start_time;
        }
        if let Some(is_paused) = update.paused {
            self.paused = is_paused;
        }
        if let Some(start_tick) = update.pause_start_tick {
            self.pause_start_tick = i64::from(start_tick);
        }
        if let Some(paused_ticks) = update.total_paused_ticks {
            self.total_paused_ticks = i64::from(paused_ticks);
        }
    }

    /// Returns the pause-adjusted effective tick:
    ///
    /// `if paused && pause_start_tick > 0 { pause_start_tick - total_paused_ticks } else { net_tick - total_paused_ticks }`
    #[must_use]
    pub const fn effective_tick(&self) -> i64 {
        if self.paused && self.pause_start_tick > 0 {
            self.pause_start_tick - self.total_paused_ticks
        } else {
            self.net_tick - self.total_paused_ticks
        }
    }

    /// Computes pause-accurate `#GameTime` in seconds:
    ///
    /// `effective_tick as f32 * tick_interval - m_flGameStartTime`
    #[must_use]
    pub fn game_time_sec(&self) -> f32 {
        self.effective_tick() as f32 * self.tick_interval - self.game_start_time
    }

    #[must_use]
    pub const fn net_tick(&self) -> i64 {
        self.net_tick
    }

    #[must_use]
    pub const fn tick_interval(&self) -> f32 {
        self.tick_interval
    }

    #[must_use]
    pub const fn game_start_time(&self) -> f32 {
        self.game_start_time
    }

    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    #[must_use]
    pub const fn pause_start_tick(&self) -> i64 {
        self.pause_start_tick
    }

    #[must_use]
    pub const fn total_paused_ticks(&self) -> i64 {
        self.total_paused_ticks
    }
}

/// Evaluates a single [`CCitadelUserMessageDamage`] against live entity metadata
/// using the locked **Hero Damage** predicate.
///
/// A damage message qualifies if and only if:
/// - Both `entindex_victim` and `entindex_attacker` resolve to tracked `CCitadelPlayerPawn` entities,
/// - `entindex_attacker != entindex_victim`,
/// - Both pawns belong to valid, opposing player teams (`TEAM_AMBER` vs `TEAM_SAPPHIRE`),
/// - The victim pawn has a valid spawned `hero_id` (`> 0`),
/// - `health_lost as f32 + damage_absorbed` (float field `28`) is finite, `> 0.0`, and `>= min_damage`.
#[must_use]
fn evaluate_damage_event(
    msg: &CCitadelUserMessageDamage,
    entities: &HashMap<i32, EntityMetadata>,
    game_time_sec: f32,
    min_damage: f32,
) -> Option<HeroDamageEvent> {
    let attacker_idx = msg.entindex_attacker();
    let victim_idx = msg.entindex_victim();
    if attacker_idx < 0 || victim_idx < 0 || attacker_idx == victim_idx {
        return None;
    }

    let victim = entities.get(&victim_idx)?;
    let attacker = entities.get(&attacker_idx)?;

    if victim.serializer_name != PLAYER_PAWN_SERIALIZER
        || attacker.serializer_name != PLAYER_PAWN_SERIALIZER
    {
        return None;
    }

    let attacker_team = attacker.team.filter(|&team| is_player_team(team))?;
    let victim_team = victim.team.filter(|&team| is_player_team(team))?;
    if attacker_team == victim_team {
        return None;
    }

    let victim_hero_id = victim.hero_id.filter(|&id| id != 0)?;

    let damage_total = msg.health_lost() as f32 + msg.damage_absorbed();
    if !damage_total.is_finite() || damage_total <= 0.0 || damage_total < min_damage {
        return None;
    }

    Some(HeroDamageEvent {
        game_time_sec,
        victim_hero_id,
        damage_total,
    })
}

/// Deep `haste` visitor that decodes Deadlock replay and SourceTV broadcast
/// streams into pause-accurate [`HeroDamageEvent`] records and match roster metadata.
#[derive(Debug, Clone)]
pub struct DamageDecoder {
    min_damage: f32,
    collecting: bool,
    roster_only: bool,
    stop_at_roster_len: Option<usize>,
    clock: MatchClock,
    serializer_names: HashMap<u64, String>,
    entities: HashMap<i32, EntityMetadata>,
    roster: BTreeMap<u32, u8>,
    events: Vec<HeroDamageEvent>,
    stats: DamageStats,
}

impl Default for DamageDecoder {
    fn default() -> Self {
        Self::new(DEFAULT_MIN_DAMAGE)
    }
}

impl DamageDecoder {
    /// Creates a new [`DamageDecoder`] with the given minimum damage threshold.
    #[must_use]
    pub fn new(min_damage: f32) -> Self {
        Self {
            min_damage,
            collecting: true,
            roster_only: false,
            stop_at_roster_len: None,
            clock: MatchClock::default(),
            serializer_names: HashMap::new(),
            entities: HashMap::new(),
            roster: BTreeMap::new(),
            events: Vec::new(),
            stats: DamageStats::default(),
        }
    }

    /// Creates a [`DamageDecoder`] configured for fast opening-snapshot roster discovery.
    ///
    /// Damage event decoding is permanently disabled in roster-scan mode even if
    /// the parser toggles `set_collecting(true)`. Once `target_heroes` distinct
    /// `(hero_id, team)` pawns are discovered, the visitor returns
    /// [`DamageDecoderError::RosterComplete`] so the parser stops early.
    #[must_use]
    pub fn for_roster_scan(target_heroes: usize) -> Self {
        let mut decoder = Self::new(DEFAULT_MIN_DAMAGE);
        decoder.roster_only = true;
        decoder.stop_at_roster_len = Some(target_heroes);
        decoder
    }

    fn run_demo_reader<R: Read + Seek>(reader: R, decoder: Self) -> Result<Self, ParseDemoError> {
        let demo_file = DemoFile::start_reading(reader)?;
        let mut parser = Parser::from_stream_with_visitor(demo_file, decoder)?;
        match parser.run_to_end() {
            Ok(()) | Err(ParserError::Visitor(DamageDecoderError::RosterComplete)) => {
                Ok(parser.into_visitor())
            }
            Err(ParserError::Parse(err)) => Err(ParseDemoError::Parse(err)),
        }
    }

    /// Parses a seekable `.dem` replay reader end-to-end and returns the populated decoder.
    pub fn parse_demo_reader<R: Read + Seek>(
        reader: R,
        min_damage: f32,
    ) -> Result<Self, ParseDemoError> {
        Self::run_demo_reader(reader, Self::new(min_damage))
    }

    /// Opens and parses a local `.dem` replay file end-to-end using buffered I/O.
    pub fn parse_demo_file(
        path: impl AsRef<Path>,
        min_damage: f32,
    ) -> Result<Self, ParseDemoError> {
        let file = File::open(path)?;
        Self::parse_demo_reader(BufReader::new(file), min_damage)
    }

    /// Scans the opening of a `.dem` replay file until `target_heroes` distinct heroes
    /// are discovered (or EOF is reached), returning the discovered `(hero_id, team)` roster.
    pub fn scan_demo_roster(
        path: impl AsRef<Path>,
        target_heroes: usize,
    ) -> Result<Vec<(u32, u8)>, ParseDemoError> {
        let file = File::open(path)?;
        let decoder =
            Self::run_demo_reader(BufReader::new(file), Self::for_roster_scan(target_heroes))?;
        Ok(decoder.roster())
    }

    /// Returns the configured minimum damage threshold.
    #[must_use]
    pub const fn min_damage(&self) -> f32 {
        self.min_damage
    }

    /// Returns a slice of all buffered qualifying **Hero Damage** events.
    #[must_use]
    pub fn events(&self) -> &[HeroDamageEvent] {
        &self.events
    }

    /// Consumes the decoder and returns all collected qualifying **Hero Damage** events.
    #[must_use]
    pub fn into_events(self) -> Vec<HeroDamageEvent> {
        self.events
    }

    /// Drains and returns all currently buffered **Hero Damage** events.
    ///
    /// Useful for incremental streaming adapters (e.g., live SourceTV fragments).
    pub fn drain_events(&mut self) -> Vec<HeroDamageEvent> {
        std::mem::take(&mut self.events)
    }

    /// Returns all discovered `(hero_id, team)` pairs from spawned `CCitadelPlayerPawn`
    /// entities, sorted deterministically by `hero_id`.
    #[must_use]
    pub fn roster(&self) -> Vec<(u32, u8)> {
        self.roster
            .iter()
            .map(|(&hero_id, &team)| (hero_id, team))
            .collect()
    }

    /// Returns the current pause-accurate [`MatchClock`].
    #[must_use]
    pub const fn clock(&self) -> &MatchClock {
        &self.clock
    }

    /// Returns the decode statistics accumulated so far.
    #[must_use]
    pub const fn stats(&self) -> DamageStats {
        self.stats
    }

    #[cfg(test)]
    #[must_use]
    const fn entities(&self) -> &HashMap<i32, EntityMetadata> {
        &self.entities
    }

    /// Registers serializer names from a decoded `CDemoClassInfo` message.
    fn apply_class_info(&mut self, class_info: &CDemoClassInfo) {
        for cls in &class_info.classes {
            let name = cls.network_name();
            if !name.is_empty() {
                let hash = fxhash::hash_bytes(name.as_bytes());
                self.serializer_names.insert(hash, name.to_owned());
            }
        }
    }

    /// Resolves a serializer name hash from `CDemoClassInfo`, falling back to known
    /// built-in Deadlock serializer names if needed.
    #[must_use]
    fn resolve_serializer_name(&self, serializer_hash: u64) -> Option<&str> {
        if let Some(name) = self.serializer_names.get(&serializer_hash) {
            return Some(name.as_str());
        }
        match serializer_hash {
            PLAYER_PAWN_HASH => Some(PLAYER_PAWN_SERIALIZER),
            GAME_RULES_PROXY_HASH => Some(GAME_RULES_PROXY_SERIALIZER),
            _ => None,
        }
    }

    /// Inserts or updates a tracked entity and records spawned hero roster entries.
    fn record_entity(&mut self, entity_index: i32, meta: EntityMetadata) {
        if meta.serializer_name == PLAYER_PAWN_SERIALIZER
            && let (Some(hero_id), Some(team)) = (meta.hero_id, meta.team)
            && hero_id > 0
            && is_player_team(team)
        {
            self.roster.insert(hero_id, team);
        }
        self.entities.insert(entity_index, meta);
    }

    /// Removes a deleted or left-PVS entity from the live entity table.
    fn remove_entity(&mut self, entity_index: i32) {
        self.entities.remove(&entity_index);
    }

    /// Processes a decoded [`CCitadelUserMessageDamage`] against the current entity
    /// table and [`MatchClock`], updating stats and buffering any qualifying event.
    fn process_damage_message(
        &mut self,
        msg: &CCitadelUserMessageDamage,
    ) -> Option<HeroDamageEvent> {
        self.stats.total_damage_messages += 1;
        let game_time_sec = self.clock.game_time_sec();
        let event = evaluate_damage_event(msg, &self.entities, game_time_sec, self.min_damage)?;

        self.stats.qualifying_events += 1;
        let hp_damage = msg.health_lost() > 0;
        let shield_damage = msg.damage_absorbed() > 0.0;
        match (hp_damage, shield_damage) {
            (true, false) => self.stats.hp_only_events += 1,
            (false, true) => self.stats.shield_only_events += 1,
            (true, true) => self.stats.mixed_shield_hp_events += 1,
            (false, false) => {}
        }

        self.events.push(event);
        Some(event)
    }

    fn process_cmd(&mut self, cmd: EDemoCommands, data: &[u8]) {
        if cmd == EDemoCommands::DemClassInfo {
            match CDemoClassInfo::decode(data) {
                Ok(class_info) => self.apply_class_info(&class_info),
                Err(_) => self.stats.decode_errors += 1,
            }
        }
    }

    fn process_packet(&mut self, packet_type: u32, data: &[u8]) {
        if packet_type == NetMessages::NetTick as u32 {
            match CnetMsgTick::decode(data) {
                Ok(msg) => {
                    if let Some(tick) = msg.tick {
                        self.clock.set_net_tick(tick);
                    }
                }
                Err(_) => self.stats.decode_errors += 1,
            }
            return;
        }

        if packet_type == CitadelUserMessageIds::KEUserMsgDamage as u32 {
            if self.roster_only || !self.collecting {
                return;
            }
            match CCitadelUserMessageDamage::decode(data) {
                Ok(msg) => {
                    self.process_damage_message(&msg);
                }
                Err(_) => {
                    self.stats.total_damage_messages += 1;
                    self.stats.decode_errors += 1;
                }
            }
        }
    }

    fn sync_tick_interval(&mut self, ctx: &Context) {
        let interval = ctx.tick_interval();
        if interval > 0.0 {
            self.clock.set_tick_interval(interval);
        }
    }

    fn handle_cmd(
        &mut self,
        ctx: &Context,
        cmd_header: &CmdHeader,
        data: &[u8],
    ) -> Result<(), DamageDecoderError> {
        self.sync_tick_interval(ctx);
        self.process_cmd(cmd_header.cmd, data);
        Ok(())
    }

    fn handle_entity(
        &mut self,
        ctx: &Context,
        delta_header: DeltaHeader,
        entity: &Entity,
    ) -> Result<(), DamageDecoderError> {
        self.sync_tick_interval(ctx);

        let index = entity.index();
        if delta_header == DeltaHeader::DELETE || delta_header == DeltaHeader::LEAVE {
            self.remove_entity(index);
            return Ok(());
        }

        let serializer_hash = entity.serializer().serializer_name.hash;

        if serializer_hash == GAME_RULES_PROXY_HASH {
            self.clock.update_game_rules(GameRulesUpdate {
                game_start_time: entity.get_value::<f32>(&GAME_START_TIME_HASH),
                paused: entity.get_value::<bool>(&GAME_PAUSED_HASH),
                pause_start_tick: read_int_field(entity, PAUSE_START_TICK_HASH),
                total_paused_ticks: read_int_field(entity, TOTAL_PAUSED_TICKS_HASH),
            });
            let serializer_name = self
                .resolve_serializer_name(serializer_hash)
                .unwrap_or(GAME_RULES_PROXY_SERIALIZER)
                .to_owned();
            self.entities
                .insert(index, EntityMetadata::new(serializer_name, None, None));
            return Ok(());
        }

        if serializer_hash == PLAYER_PAWN_HASH {
            let serializer_name = self
                .resolve_serializer_name(serializer_hash)
                .unwrap_or(PLAYER_PAWN_SERIALIZER)
                .to_owned();
            let team = read_int_field(entity, TEAM_HASH);
            let hero_id = read_int_field(entity, PAWN_HERO_ID_HASH);
            self.record_entity(index, EntityMetadata::new(serializer_name, team, hero_id));

            if let Some(target) = self.stop_at_roster_len
                && self.roster.len() >= target
            {
                return Err(DamageDecoderError::RosterComplete);
            }
        }

        Ok(())
    }

    fn handle_packet(
        &mut self,
        ctx: &Context,
        packet_type: u32,
        data: &[u8],
    ) -> Result<(), DamageDecoderError> {
        self.sync_tick_interval(ctx);
        self.process_packet(packet_type, data);
        Ok(())
    }

    fn handle_tick_end(&mut self, ctx: &Context) -> Result<(), DamageDecoderError> {
        self.sync_tick_interval(ctx);
        Ok(())
    }
}

impl Visitor for DamageDecoder {
    type Error = DamageDecoderError;

    fn should_track_entity(&self, serializer_name_hash: u64) -> bool {
        serializer_name_hash == PLAYER_PAWN_HASH || serializer_name_hash == GAME_RULES_PROXY_HASH
    }

    fn set_collecting(&mut self, collecting: bool) {
        self.collecting = collecting;
    }

    fn on_cmd(
        &mut self,
        ctx: &Context,
        cmd_header: &CmdHeader,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        self.handle_cmd(ctx, cmd_header, data)
    }

    fn on_entity(
        &mut self,
        ctx: &Context,
        delta_header: DeltaHeader,
        entity: &Entity,
    ) -> Result<(), Self::Error> {
        self.handle_entity(ctx, delta_header, entity)
    }

    fn on_packet(
        &mut self,
        ctx: &Context,
        packet_type: u32,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        self.handle_packet(ctx, packet_type, data)
    }

    fn on_tick_end(&mut self, ctx: &Context) -> Result<(), Self::Error> {
        self.handle_tick_end(ctx)
    }
}

impl AsyncVisitor for DamageDecoder {
    type Error = DamageDecoderError;

    fn should_track_entity(&self, serializer_name_hash: u64) -> bool {
        serializer_name_hash == PLAYER_PAWN_HASH || serializer_name_hash == GAME_RULES_PROXY_HASH
    }

    fn set_collecting(&mut self, collecting: bool) {
        self.collecting = collecting;
    }

    fn on_cmd(
        &mut self,
        ctx: &Context,
        cmd_header: &CmdHeader,
        data: &[u8],
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send + Sync {
        let res = self.handle_cmd(ctx, cmd_header, data);
        async move { res }
    }

    fn on_entity(
        &mut self,
        ctx: &Context,
        delta_header: DeltaHeader,
        entity: &Entity,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send + Sync {
        let res = self.handle_entity(ctx, delta_header, entity);
        async move { res }
    }

    fn on_packet(
        &mut self,
        ctx: &Context,
        packet_type: u32,
        data: &[u8],
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send + Sync {
        let res = self.handle_packet(ctx, packet_type, data);
        async move { res }
    }

    fn on_tick_end(
        &mut self,
        ctx: &Context,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send + Sync {
        let res = self.handle_tick_end(ctx);
        async move { res }
    }
}

fn read_int_field<T>(entity: &Entity, key: u64) -> Option<T>
where
    T: TryFrom<u64> + TryFrom<i64>,
{
    match entity.get_field_value(&key)? {
        FieldValue::U64(v) => T::try_from(*v).ok(),
        FieldValue::I64(v) => T::try_from(*v).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use valveprotos::common::CDemoPacket;
    use valveprotos::common::c_demo_class_info::ClassT;

    const DEFAULT_REPLAY_135966048: &str = "/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem";

    fn base_hero_entities() -> HashMap<i32, EntityMetadata> {
        let mut entities = HashMap::new();
        entities.insert(0, EntityMetadata::npc("CWorld", Some(0)));
        entities.insert(1, EntityMetadata::player_pawn(TEAM_AMBER, 1)); // Infernus (Amber)
        entities.insert(2, EntityMetadata::player_pawn(TEAM_AMBER, 2)); // Seven (Amber)
        entities.insert(3, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 19)); // Shiv (Sapphire)
        entities.insert(4, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 15)); // McGinnis (Sapphire)
        entities
    }

    fn damage_msg(
        attacker: i32,
        victim: i32,
        health_lost: i32,
        damage_absorbed: f32,
    ) -> CCitadelUserMessageDamage {
        CCitadelUserMessageDamage {
            damage: Some(health_lost + damage_absorbed as i32),
            entindex_attacker: Some(attacker),
            entindex_victim: Some(victim),
            health_lost: Some(health_lost),
            damage_absorbed: Some(damage_absorbed),
            ..Default::default()
        }
    }

    #[test]
    fn includes_enemy_hero_hp_shield_only_and_mixed_damage() {
        let entities = base_hero_entities();

        // 1. Enemy Hero HP-only Hero Damage event
        let hp_damage = damage_msg(1, 3, 42, 0.0);
        let hp_event = evaluate_damage_event(&hp_damage, &entities, 125.5, DEFAULT_MIN_DAMAGE)
            .expect("enemy hero HP Hero Damage event must be included");
        assert_eq!(
            hp_event,
            HeroDamageEvent {
                game_time_sec: 125.5,
                victim_hero_id: 19,
                damage_total: 42.0,
            }
        );

        // 2. Enemy Hero shield-only Hero Damage event using float field 28 (`damage_absorbed`),
        //    with deprecated field 10 intentionally left 0.
        let mut shield_damage = damage_msg(4, 2, 0, 25.0);
        shield_damage.damage_absorbed_deprecated = Some(0);
        let shield_event =
            evaluate_damage_event(&shield_damage, &entities, 210.25, DEFAULT_MIN_DAMAGE)
                .expect("enemy hero shield-only Hero Damage event must be included");
        assert_eq!(
            shield_event,
            HeroDamageEvent {
                game_time_sec: 210.25,
                victim_hero_id: 2,
                damage_total: 25.0,
            }
        );

        // 3. Enemy Hero mixed shield + HP Hero Damage event
        let mixed_damage = damage_msg(1, 4, 18, 12.5);
        let mixed_event =
            evaluate_damage_event(&mixed_damage, &entities, 305.0, DEFAULT_MIN_DAMAGE)
                .expect("enemy hero mixed shield+HP Hero Damage event must be included");
        assert_eq!(
            mixed_event,
            HeroDamageEvent {
                game_time_sec: 305.0,
                victim_hero_id: 15,
                damage_total: 30.5,
            }
        );

        // 4. Exact threshold boundary (`damage_total == min_damage`)
        let exact_hp = damage_msg(1, 3, 1, 0.0);
        assert!(evaluate_damage_event(&exact_hp, &entities, 10.0, 1.0).is_some());
        let exact_shield = damage_msg(1, 3, 0, 1.0);
        assert!(evaluate_damage_event(&exact_shield, &entities, 10.0, 1.0).is_some());

        // 5. Custom min_damage threshold
        assert!(evaluate_damage_event(&shield_damage, &entities, 210.25, 25.0).is_some());
        assert!(evaluate_damage_event(&shield_damage, &entities, 210.25, 25.1).is_none());
    }

    #[test]
    fn includes_hero_owned_summons_and_shiv_deferred_enemy_damage() {
        let mut entities = base_hero_entities();
        entities.insert(
            500,
            EntityMetadata::npc("CNPC_HeroClone", Some(TEAM_SAPPHIRE)),
        );
        entities.insert(
            501,
            EntityMetadata::npc("CNPC_McGinnisTurret", Some(TEAM_SAPPHIRE)),
        );

        // 1. Hero-owned turret / summon Hero Damage event: Source 2 attributes `entindex_attacker`
        //    to the owning Hero's `CCitadelPlayerPawn` while `attacker_class != 1`
        //    and `entindex_attacking_object` points to the turret/summon entity.
        let mut turret_damage = damage_msg(4, 1, 14, 0.0);
        turret_damage.attacker_class = Some(0);
        turret_damage.entindex_attacking_object = Some(501);
        let turret_event =
            evaluate_damage_event(&turret_damage, &entities, 400.0, DEFAULT_MIN_DAMAGE)
                .expect("hero-owned turret Hero Damage event must be included");
        assert_eq!(
            turret_event,
            HeroDamageEvent {
                game_time_sec: 400.0,
                victim_hero_id: 1,
                damage_total: 14.0,
            }
        );

        let mut summon_damage = damage_msg(4, 2, 0, 9.5);
        summon_damage.attacker_class = Some(2);
        summon_damage.entindex_attacking_object = Some(500);
        let summon_event =
            evaluate_damage_event(&summon_damage, &entities, 401.0, DEFAULT_MIN_DAMAGE)
                .expect("hero-owned summon shield Hero Damage event must be included");
        assert_eq!(
            summon_event,
            HeroDamageEvent {
                game_time_sec: 401.0,
                victim_hero_id: 2,
                damage_total: 9.5,
            }
        );

        // 2. Shiv Bloodletting deferred enemy-Hero damage: opposing Hero (idx 1) is
        //    credited as attacker against Shiv (idx 3).
        let mut shiv_deferred = damage_msg(1, 3, 11, 0.0);
        shiv_deferred.ability_id = Some(9999);
        shiv_deferred.is_secondary_stat = Some(true);
        let shiv_event =
            evaluate_damage_event(&shiv_deferred, &entities, 520.0, DEFAULT_MIN_DAMAGE)
                .expect("Shiv Bloodletting deferred enemy-hero damage must be included");
        assert_eq!(
            shiv_event,
            HeroDamageEvent {
                game_time_sec: 520.0,
                victim_hero_id: 19,
                damage_total: 11.0,
            }
        );
    }

    #[test]
    fn excludes_all_npcs_and_objectives() {
        let mut entities = base_hero_entities();
        let non_hero_serializers = [
            ("CNPC_Trooper", Some(TEAM_SAPPHIRE)),
            ("CNPC_TrooperNeutral", Some(4)),
            ("CNPC_Neutral_SinnersSacrifice", Some(4)),
            ("CNPC_TrooperBoss", Some(TEAM_SAPPHIRE)), // Lane Guardian
            ("CNPC_TrooperBarrackBoss", Some(TEAM_SAPPHIRE)), // Base Guardian
            ("CNPC_Boss_Tier2", Some(TEAM_SAPPHIRE)),  // Walker
            ("CNPC_Boss_Tier3", Some(TEAM_SAPPHIRE)),  // Patron
            ("CNPC_MidBoss", Some(4)),
            ("CNPC_ShieldedSentry", Some(TEAM_SAPPHIRE)),
            ("CNPC_BaseDefenseSentry", Some(TEAM_SAPPHIRE)),
        ];

        for (offset, (serializer, team)) in non_hero_serializers.iter().enumerate() {
            let npc_idx = 100 + offset as i32;
            entities.insert(npc_idx, EntityMetadata::npc(*serializer, *team));

            // NPC / Objective -> Hero must be excluded
            let npc_to_hero = damage_msg(npc_idx, 1, 50, 10.0);
            assert_eq!(
                evaluate_damage_event(&npc_to_hero, &entities, 300.0, DEFAULT_MIN_DAMAGE),
                None,
                "{serializer} -> Hero must be excluded"
            );

            // Hero -> NPC / Objective must be excluded
            let hero_to_npc = damage_msg(1, npc_idx, 50, 10.0);
            assert_eq!(
                evaluate_damage_event(&hero_to_npc, &entities, 300.0, DEFAULT_MIN_DAMAGE),
                None,
                "Hero -> {serializer} must be excluded"
            );
        }
    }

    #[test]
    fn excludes_self_teammate_subthreshold_overkill_and_deleted_entities() {
        let mut entities = base_hero_entities();
        entities.insert(
            60,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, None, Some(10)),
        );
        entities.insert(
            61,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, Some(0), Some(10)),
        );
        entities.insert(
            62,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, Some(TEAM_SAPPHIRE), Some(0)),
        );
        entities.insert(
            63,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, Some(1), Some(10)),
        );
        entities.insert(
            64,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, Some(4), Some(11)),
        );

        // 1. Self-damage (including Shiv Bloodletting self-replayed NPC bleeds)
        let self_damage = damage_msg(3, 3, 25, 0.0);
        assert_eq!(
            evaluate_damage_event(&self_damage, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );

        // 2. Teammate events (same team on Amber Hand and Sapphire Flame)
        let amber_friendly = damage_msg(1, 2, 30, 0.0);
        assert_eq!(
            evaluate_damage_event(&amber_friendly, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        let sapphire_friendly = damage_msg(3, 4, 0, 20.0);
        assert_eq!(
            evaluate_damage_event(&sapphire_friendly, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );

        // 3. Sub-threshold & zero damage
        let sub_threshold = damage_msg(1, 3, 0, 0.99);
        assert_eq!(
            evaluate_damage_event(&sub_threshold, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        let zero_damage = damage_msg(1, 3, 0, 0.0);
        assert_eq!(
            evaluate_damage_event(&zero_damage, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        assert_eq!(
            evaluate_damage_event(&zero_damage, &entities, 100.0, 0.0),
            None
        );

        // 4. Deprecated field 10 must NOT trigger when field 28 `damage_absorbed` is 0
        let deprecated_only = CCitadelUserMessageDamage {
            entindex_attacker: Some(1),
            entindex_victim: Some(3),
            health_lost: Some(0),
            damage_absorbed_deprecated: Some(40),
            damage_absorbed: Some(0.0),
            ..Default::default()
        };
        assert_eq!(
            evaluate_damage_event(&deprecated_only, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );

        // 5. Post-death overkill (`damage > 0`, `pre_damage > 0.0`, but `health_lost == 0 && damage_absorbed == 0.0`)
        let overkill = CCitadelUserMessageDamage {
            damage: Some(250),
            pre_damage: Some(250.0),
            entindex_attacker: Some(1),
            entindex_victim: Some(3),
            health_lost: Some(0),
            damage_absorbed: Some(0.0),
            ..Default::default()
        };
        assert_eq!(
            evaluate_damage_event(&overkill, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );

        // 6. World entity (0), default unset indices (-1), and deleted / absent entities
        let world_attacker = damage_msg(0, 3, 50, 0.0);
        assert_eq!(
            evaluate_damage_event(&world_attacker, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        let unset_indices = CCitadelUserMessageDamage {
            health_lost: Some(50),
            ..Default::default()
        };
        assert_eq!(
            evaluate_damage_event(&unset_indices, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        let deleted_attacker = damage_msg(999, 3, 50, 0.0);
        assert_eq!(
            evaluate_damage_event(&deleted_attacker, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );
        let deleted_victim = damage_msg(1, 999, 50, 0.0);
        assert_eq!(
            evaluate_damage_event(&deleted_victim, &entities, 100.0, DEFAULT_MIN_DAMAGE),
            None
        );

        // 7. Uninitialized pawn metadata (missing/zero/non-player team or hero_id) and NaN damage
        assert_eq!(
            evaluate_damage_event(&damage_msg(60, 3, 20, 0.0), &entities, 100.0, 1.0),
            None
        );
        assert_eq!(
            evaluate_damage_event(&damage_msg(61, 3, 20, 0.0), &entities, 100.0, 1.0),
            None
        );
        assert_eq!(
            evaluate_damage_event(&damage_msg(63, 3, 20, 0.0), &entities, 100.0, 1.0),
            None
        );
        assert_eq!(
            evaluate_damage_event(&damage_msg(1, 64, 20, 0.0), &entities, 100.0, 1.0),
            None
        );
        assert_eq!(
            evaluate_damage_event(&damage_msg(1, 62, 20, 0.0), &entities, 100.0, 1.0),
            None
        );
        assert_eq!(
            evaluate_damage_event(&damage_msg(1, 3, 0, f32::NAN), &entities, 100.0, 1.0),
            None
        );
    }

    #[test]
    fn pause_accurate_game_time_across_single_and_multiple_pauses() {
        let tick_interval = 1.0_f32 / 64.0_f32;
        let game_start_time = 120.0_f32; // Match starts at tick 7680
        let mut clock = MatchClock::new(tick_interval);
        clock.update_game_rules(GameRulesUpdate {
            game_start_time: Some(game_start_time),
            paused: Some(false),
            pause_start_tick: Some(0),
            total_paused_ticks: Some(0),
        });

        // Pre-game (tick 7040 = 110.0s -> #GameTime = -10.0s)
        clock.set_net_tick(7040);
        assert!((clock.game_time_sec() - (-10.0)).abs() < 1e-5);

        // Match start (tick 7680 = 120.0s -> #GameTime = 0.0s)
        clock.set_net_tick(7680);
        assert!((clock.game_time_sec() - 0.0).abs() < 1e-5);

        // Unpaused playback at 100.0s (tick 7680 + 6400 = 14080)
        clock.set_net_tick(14_080);
        assert!((clock.game_time_sec() - 100.0).abs() < 1e-5);

        // --- Pause 1: starts at tick 14080, lasts 1920 ticks (30.0s) until tick 16000 ---
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(true),
            pause_start_tick: Some(14_080),
            total_paused_ticks: Some(0),
            ..Default::default()
        });
        clock.set_net_tick(15_000);
        assert_eq!(clock.effective_tick(), 14_080);
        assert!(
            (clock.game_time_sec() - 100.0).abs() < 1e-5,
            "clock must freeze during pause 1"
        );
        clock.set_net_tick(15_999);
        assert!((clock.game_time_sec() - 100.0).abs() < 1e-5);

        // Unpause 1 at tick 16000 -> total_paused_ticks = 1920
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(false),
            total_paused_ticks: Some(1920),
            ..Default::default()
        });
        clock.set_net_tick(16_000);
        assert_eq!(clock.effective_tick(), 14_080);
        assert!(
            (clock.game_time_sec() - 100.0).abs() < 1e-5,
            "clock must be continuous immediately after unpause 1"
        );

        // 50.0s of active gameplay (3200 ticks -> net_tick 19200 -> #GameTime = 150.0s)
        clock.set_net_tick(19_200);
        assert!((clock.game_time_sec() - 150.0).abs() < 1e-5);

        // --- Pause 2: starts at tick 19200, lasts 2560 ticks (40.0s) until tick 21760 ---
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(true),
            pause_start_tick: Some(19_200),
            total_paused_ticks: Some(1920),
            ..Default::default()
        });
        clock.set_net_tick(20_500);
        assert_eq!(clock.effective_tick(), 17_280);
        assert!((clock.game_time_sec() - 150.0).abs() < 1e-5);

        // Unpause 2 at tick 21760 -> total_paused_ticks = 4480 (70.0s)
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(false),
            total_paused_ticks: Some(4480),
            ..Default::default()
        });
        clock.set_net_tick(21_760);
        assert!((clock.game_time_sec() - 150.0).abs() < 1e-5);

        // 25.0s more active gameplay (1600 ticks -> net_tick 23360 -> #GameTime = 175.0s)
        clock.set_net_tick(23_360);
        assert!((clock.game_time_sec() - 175.0).abs() < 1e-5);

        // --- Pause 3: starts at tick 23360, lasts 2709 ticks (~42.328125s) -> cumulative 7189 ticks (~112.33s) ---
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(true),
            pause_start_tick: Some(23_360),
            total_paused_ticks: Some(4480),
            ..Default::default()
        });
        clock.set_net_tick(25_000);
        assert_eq!(clock.effective_tick(), 18_880);
        assert!((clock.game_time_sec() - 175.0).abs() < 1e-5);

        // Unpause 3 at tick 26069 -> total_paused_ticks = 7189 (112.328125s ≈ 112.33s)
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(false),
            total_paused_ticks: Some(7189),
            ..Default::default()
        });
        clock.set_net_tick(26_069);
        assert_eq!(clock.effective_tick(), 18_880);
        assert!((clock.game_time_sec() - 175.0).abs() < 1e-5);

        // Verify total paused time matches 112.33s mirror and clock advances cleanly after pause 3
        let total_paused_sec = clock.total_paused_ticks() as f32 * tick_interval;
        assert!((total_paused_sec - 112.328_125).abs() < 1e-5);
        clock.set_net_tick(26_069 + 640); // +10.0s active gameplay
        assert!((clock.game_time_sec() - 185.0).abs() < 1e-5);

        // Fallback guard: paused == true with pause_start_tick == 0 uses net_tick - total_paused_ticks
        clock.update_game_rules(GameRulesUpdate {
            paused: Some(true),
            pause_start_tick: Some(0),
            total_paused_ticks: Some(7189),
            ..Default::default()
        });
        assert_eq!(clock.effective_tick(), 26_069 + 640 - 7189);
        assert!((clock.game_time_sec() - 185.0).abs() < 1e-5);
    }

    #[test]
    fn decoder_tracks_class_info_stats_entity_deletion_and_roster() {
        let mut decoder = DamageDecoder::new(DEFAULT_MIN_DAMAGE);

        let class_info = CDemoClassInfo {
            classes: vec![
                ClassT {
                    class_id: Some(1),
                    network_name: Some(PLAYER_PAWN_SERIALIZER.to_owned()),
                    table_name: Some(PLAYER_PAWN_SERIALIZER.to_owned()),
                },
                ClassT {
                    class_id: Some(2),
                    network_name: Some(GAME_RULES_PROXY_SERIALIZER.to_owned()),
                    table_name: Some(GAME_RULES_PROXY_SERIALIZER.to_owned()),
                },
                ClassT {
                    class_id: Some(3),
                    network_name: Some("CNPC_Trooper".to_owned()),
                    table_name: Some("CNPC_Trooper".to_owned()),
                },
            ],
        };
        decoder.apply_class_info(&class_info);
        assert_eq!(
            decoder.resolve_serializer_name(PLAYER_PAWN_HASH),
            Some(PLAYER_PAWN_SERIALIZER)
        );
        assert_eq!(
            decoder.resolve_serializer_name(fxhash::hash_bytes(b"CNPC_Trooper")),
            Some("CNPC_Trooper")
        );

        // Register 12 heroes (6 Amber, 6 Sapphire) plus an uninitialized pawn (ignored by roster)
        for i in 0..6_u32 {
            decoder.record_entity(
                (i + 1) as i32,
                EntityMetadata::player_pawn(TEAM_AMBER, 10 + i),
            );
            decoder.record_entity(
                (i + 7) as i32,
                EntityMetadata::player_pawn(TEAM_SAPPHIRE, 20 + i),
            );
        }
        decoder.record_entity(
            99,
            EntityMetadata::new(PLAYER_PAWN_SERIALIZER, Some(TEAM_AMBER), Some(0)),
        );
        assert_eq!(decoder.roster().len(), 12);
        assert_eq!(decoder.roster()[0], (10, TEAM_AMBER));
        assert_eq!(decoder.roster()[11], (25, TEAM_SAPPHIRE));

        // Process HP-only, shield-only (round-tripped through prost protobuf wire format
        // to verify float field 28 `damage_absorbed`), mixed, and excluded messages
        assert!(
            decoder
                .process_damage_message(&damage_msg(1, 7, 30, 0.0))
                .is_some()
        );
        let shield_wire = damage_msg(7, 1, 0, 15.0).encode_to_vec();
        let shield_decoded =
            CCitadelUserMessageDamage::decode(shield_wire.as_slice()).expect("decode shield wire");
        let shield_ev = decoder
            .process_damage_message(&shield_decoded)
            .expect("round-tripped shield-only Hero Damage event must qualify");
        assert_eq!(shield_ev.damage_total, 15.0);
        assert!(
            decoder
                .process_damage_message(&damage_msg(2, 8, 20, 5.5))
                .is_some()
        );
        assert!(
            decoder
                .process_damage_message(&damage_msg(1, 1, 10, 0.0))
                .is_none()
        );

        // Delete entity 7 -> subsequent damage involving entity 7 is excluded,
        // while the discovered roster retains all 12 heroes.
        decoder.remove_entity(7);
        assert!(!decoder.entities().contains_key(&7));
        assert!(
            decoder
                .process_damage_message(&damage_msg(1, 7, 50, 0.0))
                .is_none()
        );
        assert_eq!(decoder.roster().len(), 12);

        let stats = decoder.stats();
        assert_eq!(stats.total_damage_messages, 5);
        assert_eq!(stats.decode_errors, 0);
        assert_eq!(stats.qualifying_events, 3);
        assert_eq!(stats.hp_only_events, 1);
        assert_eq!(stats.shield_only_events, 1);
        assert_eq!(stats.mixed_shield_hp_events, 1);

        let drained = decoder.drain_events();
        assert_eq!(drained.len(), 3);
        assert!(decoder.events().is_empty());
    }

    struct LsbBitWriter {
        bytes: Vec<u8>,
        bit_pos: usize,
    }

    impl LsbBitWriter {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                bit_pos: 0,
            }
        }

        fn write_bits(&mut self, value: u64, count: usize) {
            for i in 0..count {
                let byte_idx = self.bit_pos / 8;
                let bit_in_byte = self.bit_pos % 8;
                if byte_idx == self.bytes.len() {
                    self.bytes.push(0);
                }
                if ((value >> i) & 1) != 0 {
                    self.bytes[byte_idx] |= 1 << bit_in_byte;
                }
                self.bit_pos += 1;
            }
        }

        fn write_ubitvar(&mut self, value: u32) {
            if value < 16 {
                self.write_bits(u64::from(value), 6);
            } else if value < 256 {
                self.write_bits(u64::from((1 << 4) | (value & 0x0f)), 6);
                self.write_bits(u64::from(value >> 4), 4);
            } else if value < 4096 {
                self.write_bits(u64::from((2 << 4) | (value & 0x0f)), 6);
                self.write_bits(u64::from(value >> 4), 8);
            } else {
                self.write_bits(u64::from((3 << 4) | (value & 0x0f)), 6);
                self.write_bits(u64::from(value >> 4), 28);
            }
        }

        fn write_varuint32(&mut self, mut value: u32) {
            loop {
                let mut byte = (value & 0x7f) as u8;
                value >>= 7;
                if value != 0 {
                    byte |= 0x80;
                }
                self.write_bits(u64::from(byte), 8);
                if value == 0 {
                    break;
                }
            }
        }

        fn write_packet(&mut self, packet_type: u32, payload: &[u8]) {
            self.write_ubitvar(packet_type);
            self.write_varuint32(payload.len() as u32);
            for &byte in payload {
                self.write_bits(u64::from(byte), 8);
            }
        }

        fn into_bytes(self) -> Vec<u8> {
            self.bytes
        }
    }

    fn push_varuint32(buf: &mut Vec<u8>, mut value: u32) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            buf.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    fn push_demo_cmd(buf: &mut Vec<u8>, cmd: EDemoCommands, tick: u32, payload: &[u8]) {
        push_varuint32(buf, cmd as u32);
        push_varuint32(buf, tick);
        push_varuint32(buf, payload.len() as u32);
        buf.extend_from_slice(payload);
    }

    fn build_synthetic_demo(cmds: &[(EDemoCommands, u32, Vec<u8>)]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"PBDEMS2\0");
        buf.extend_from_slice(&0_i32.to_le_bytes());
        buf.extend_from_slice(&0_i32.to_le_bytes());
        for (cmd, tick, payload) in cmds {
            push_demo_cmd(&mut buf, *cmd, *tick, payload);
        }
        push_demo_cmd(&mut buf, EDemoCommands::DemStop, 0, &[]);
        buf
    }

    #[test]
    fn visitor_dispatch_handles_net_tick_class_info_damage_and_decode_errors() {
        let malformed_protobuf: Vec<u8> = vec![
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02,
        ];

        let class_info_bytes = CDemoClassInfo {
            classes: vec![ClassT {
                class_id: Some(7),
                network_name: Some("CNPC_CustomTest".to_owned()),
                table_name: Some("CNPC_CustomTest".to_owned()),
            }],
        }
        .encode_to_vec();

        let net_tick_bytes = CnetMsgTick {
            tick: Some(6400),
            ..Default::default()
        }
        .encode_to_vec();

        let valid_damage_bytes = damage_msg(1, 3, 35, 10.0).encode_to_vec();

        let mut packets = LsbBitWriter::new();
        packets.write_packet(NetMessages::NetTick as u32, &net_tick_bytes);
        packets.write_packet(NetMessages::NetTick as u32, &malformed_protobuf);
        packets.write_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &malformed_protobuf,
        );
        packets.write_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &valid_damage_bytes,
        );

        let demo_packet_bytes = CDemoPacket {
            data: Some(packets.into_bytes()),
        }
        .encode_to_vec();

        let demo_bytes = build_synthetic_demo(&[
            (EDemoCommands::DemClassInfo, 0, class_info_bytes),
            (EDemoCommands::DemClassInfo, 0, malformed_protobuf),
            (EDemoCommands::DemPacket, 6400, demo_packet_bytes),
        ]);

        let mut decoder = DamageDecoder::new(DEFAULT_MIN_DAMAGE);
        decoder.record_entity(1, EntityMetadata::player_pawn(TEAM_AMBER, 1));
        decoder.record_entity(3, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 19));

        let demo_file = DemoFile::start_reading(Cursor::new(demo_bytes))
            .expect("synthetic demo header must parse");
        let mut parser = Parser::from_stream_with_visitor(demo_file, decoder)
            .expect("parser creation must succeed");
        parser
            .run_to_end()
            .expect("visitor dispatch must tolerate malformed protobuf payloads without panicking");

        let decoder = parser.into_visitor();
        assert_eq!(
            decoder.resolve_serializer_name(fxhash::hash_bytes(b"CNPC_CustomTest")),
            Some("CNPC_CustomTest")
        );
        assert_eq!(decoder.clock().net_tick(), 6400);
        assert!((decoder.clock().game_time_sec() - 100.0).abs() < 1e-5);

        let stats = decoder.stats();
        assert_eq!(
            stats.decode_errors, 3,
            "expected decode_errors for malformed DemClassInfo, NetTick, and KEUserMsgDamage"
        );
        assert_eq!(stats.total_damage_messages, 2);
        assert_eq!(stats.qualifying_events, 1);
        assert_eq!(stats.mixed_shield_hp_events, 1);
        assert_eq!(
            decoder.events(),
            &[HeroDamageEvent {
                game_time_sec: 100.0,
                victim_hero_id: 19,
                damage_total: 45.0,
            }]
        );
    }

    #[test]
    fn set_collecting_and_roster_only_suppress_damage_recording() {
        let valid_damage_bytes = damage_msg(1, 3, 25, 0.0).encode_to_vec();
        let malformed_damage_bytes = [0xff_u8; 11];
        let tick_bytes = CnetMsgTick {
            tick: Some(3200),
            ..Default::default()
        }
        .encode_to_vec();

        // 1. should_track_entity filters on both Visitor and AsyncVisitor
        let mut decoder = DamageDecoder::new(DEFAULT_MIN_DAMAGE);
        assert!(Visitor::should_track_entity(&decoder, PLAYER_PAWN_HASH));
        assert!(Visitor::should_track_entity(
            &decoder,
            GAME_RULES_PROXY_HASH
        ));
        assert!(!Visitor::should_track_entity(
            &decoder,
            fxhash::hash_bytes(b"CNPC_Trooper")
        ));
        assert!(AsyncVisitor::should_track_entity(
            &decoder,
            PLAYER_PAWN_HASH
        ));
        assert!(AsyncVisitor::should_track_entity(
            &decoder,
            GAME_RULES_PROXY_HASH
        ));
        assert!(!AsyncVisitor::should_track_entity(
            &decoder,
            fxhash::hash_bytes(b"CNPC_Trooper")
        ));

        decoder.record_entity(1, EntityMetadata::player_pawn(TEAM_AMBER, 1));
        decoder.record_entity(3, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 19));

        // 2. set_collecting(false) suppresses both valid and malformed damage packets,
        //    while NetTick continues advancing MatchClock.
        Visitor::set_collecting(&mut decoder, false);
        decoder.process_packet(NetMessages::NetTick as u32, &tick_bytes);
        decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &valid_damage_bytes,
        );
        decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &malformed_damage_bytes,
        );
        assert_eq!(decoder.clock().net_tick(), 3200);
        assert!(decoder.events().is_empty());
        assert_eq!(decoder.stats().total_damage_messages, 0);
        assert_eq!(decoder.stats().decode_errors, 0);

        // Re-enabling collecting via AsyncVisitor resumes damage event recording.
        AsyncVisitor::set_collecting(&mut decoder, true);
        decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &valid_damage_bytes,
        );
        decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &malformed_damage_bytes,
        );
        assert_eq!(decoder.events().len(), 1);
        assert_eq!(decoder.stats().total_damage_messages, 2);
        assert_eq!(decoder.stats().decode_errors, 1);

        // 3. Roster-scan mode permanently suppresses damage recording even if
        //    set_collecting(true) is called directly or by haste's Parser.
        let mut roster_decoder = DamageDecoder::for_roster_scan(12);
        roster_decoder.record_entity(1, EntityMetadata::player_pawn(TEAM_AMBER, 1));
        roster_decoder.record_entity(3, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 19));
        Visitor::set_collecting(&mut roster_decoder, true);
        AsyncVisitor::set_collecting(&mut roster_decoder, true);
        roster_decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &valid_damage_bytes,
        );
        roster_decoder.process_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &malformed_damage_bytes,
        );
        assert!(roster_decoder.events().is_empty());
        assert_eq!(roster_decoder.stats().total_damage_messages, 0);
        assert_eq!(roster_decoder.stats().decode_errors, 0);

        // Also verify end-to-end through haste's Parser (which invokes set_collecting).
        let mut packets = LsbBitWriter::new();
        packets.write_packet(
            CitadelUserMessageIds::KEUserMsgDamage as u32,
            &valid_damage_bytes,
        );
        let demo_bytes = build_synthetic_demo(&[(
            EDemoCommands::DemPacket,
            640,
            CDemoPacket {
                data: Some(packets.into_bytes()),
            }
            .encode_to_vec(),
        )]);
        let demo_file = DemoFile::start_reading(Cursor::new(demo_bytes))
            .expect("synthetic demo header must parse");
        let mut parser = Parser::from_stream_with_visitor(demo_file, roster_decoder)
            .expect("parser creation must succeed");
        parser
            .run_to_end()
            .expect("roster scan demo parse must succeed");
        let roster_decoder = parser.into_visitor();
        assert!(roster_decoder.events().is_empty());
        assert_eq!(roster_decoder.stats().total_damage_messages, 0);
        assert_eq!(
            roster_decoder.roster(),
            vec![(1, TEAM_AMBER), (19, TEAM_SAPPHIRE)]
        );
    }

    #[test]
    fn match_clock_and_decoder_state_updates() {
        // Invalid tick intervals fall back to DEFAULT_TICK_INTERVAL
        for invalid in [0.0_f32, -0.01, f32::NAN, f32::INFINITY] {
            let clock = MatchClock::new(invalid);
            assert_eq!(clock.tick_interval(), DEFAULT_TICK_INTERVAL);
        }

        let mut clock = MatchClock::default();
        clock.set_tick_interval(0.0);
        clock.set_tick_interval(-1.0);
        clock.set_tick_interval(f32::NAN);
        assert_eq!(clock.tick_interval(), DEFAULT_TICK_INTERVAL);

        clock.set_tick_interval(1.0 / 32.0);
        assert_eq!(clock.tick_interval(), 1.0 / 32.0);

        clock.update_game_rules(GameRulesUpdate {
            game_start_time: Some(50.0),
            paused: Some(true),
            pause_start_tick: Some(3200),
            total_paused_ticks: Some(64),
        });
        // Non-finite game_start_time and omitted None fields preserve previous state
        clock.update_game_rules(GameRulesUpdate {
            game_start_time: Some(f32::NAN),
            ..Default::default()
        });
        assert_eq!(clock.game_start_time(), 50.0);
        assert!(clock.is_paused());
        assert_eq!(clock.pause_start_tick(), 3200);
        assert_eq!(clock.total_paused_ticks(), 64);

        let mut decoder = DamageDecoder::new(5.0);
        assert_eq!(decoder.min_damage(), 5.0);
        decoder.record_entity(1, EntityMetadata::player_pawn(TEAM_AMBER, 1));
        decoder.record_entity(2, EntityMetadata::player_pawn(TEAM_SAPPHIRE, 19));
        assert!(
            decoder
                .process_damage_message(&damage_msg(1, 2, 4, 0.0))
                .is_none()
        );
        assert!(
            decoder
                .process_damage_message(&damage_msg(1, 2, 5, 0.0))
                .is_some()
        );
        let events = decoder.into_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].damage_total, 5.0);

        let err = DamageDecoder::parse_demo_reader(Cursor::new(b"NOT_A_DEMO"), DEFAULT_MIN_DAMAGE)
            .expect_err("invalid magic bytes must fail with header error");
        assert!(matches!(err, ParseDemoError::Header(_)));
        assert!(err.to_string().contains("invalid demo header"));
    }

    #[test]
    #[ignore = "requires local Deadlock build-6895 replay 135966048.dem (or HDI_TEST_REPLAY / HDI_REPLAY_PATH)"]
    fn smoke_parse_local_replay_135966048() {
        let replay_path = std::env::var("HDI_TEST_REPLAY")
            .or_else(|_| std::env::var("HDI_REPLAY_PATH"))
            .unwrap_or_else(|_| DEFAULT_REPLAY_135966048.to_owned());

        let decoder = DamageDecoder::parse_demo_file(&replay_path, DEFAULT_MIN_DAMAGE)
            .unwrap_or_else(|err| panic!("failed to parse replay '{replay_path}': {err}"));

        let stats = decoder.stats();
        assert_eq!(stats.decode_errors, 0, "expected zero decode errors");
        assert_eq!(
            decoder.events().len(),
            17_497,
            "expected empirically verified 17,497 qualifying Hero Damage events"
        );
        assert_eq!(stats.qualifying_events, 17_497);
        assert_eq!(stats.hp_only_events, 16_612);
        assert_eq!(stats.shield_only_events, 832);
        assert_eq!(stats.mixed_shield_hp_events, 53);

        let roster = decoder.roster();
        assert_eq!(roster.len(), 12, "expected 12 distinct Heroes discovered");

        let clock = decoder.clock();
        assert!(
            clock.total_paused_ticks() > 0,
            "expected real pauses recorded in 135966048.dem"
        );
        let final_game_time = clock.game_time_sec();
        assert!(
            (2200.0..=2500.0).contains(&final_game_time),
            "expected pause-adjusted final #GameTime near 39m07s (~2347s), got {final_game_time}"
        );

        for event in decoder.events() {
            assert!(event.victim_hero_id > 0);
            assert!(event.damage_total >= DEFAULT_MIN_DAMAGE);
            assert!(event.game_time_sec.is_finite());
        }
    }
}
