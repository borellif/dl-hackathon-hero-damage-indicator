//! Live SourceTV auto-discovery and rolling ring-buffer adapter.
//!
//! [`LiveSourceTvAdapter`] implements [`MatchSource`] for live Deadlock
//! spectator broadcasts:
//!
//! - **Auto-discovery (zero `-condebug`)**: issues read-only HTTP `GET` requests
//!   to `api.deadlock-api.com/v1/matches/active` and `/v1/matches/live/urls` to
//!   match the 12-hero `/heartbeat` roster against active matches, with optional
//!   `console.log` `[HLTV Broadcast]` fallback.
//! - **Explicit override**: connects directly to a user-supplied `--broadcast`
//!   SourceTV URL without issuing discovery requests.
//! - **Rolling ~30s `game_time_sec` ring buffer**: streams Valve's 3-second
//!   SourceTV CDN fragments via `haste` (`BroadcastHttp` + `Parser`) and
//!   [`DamageDecoder`], buffering recent hero damage events for the highlight engine.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use haste::broadcast::{BroadcastHttp, default_headers};
use haste::demostream::CmdHeader;
use haste::entities::{DeltaHeader, Entity};
use haste::parser::{Context, Parser, ParserError, Visitor};
use serde::Deserialize;
use tokio::sync::watch;
use valveprotos::common::EDemoCommands;

use crate::damage::{DamageDecoder, DamageDecoderError, TEAM_AMBER, TEAM_SAPPHIRE};
use crate::engine::{HeroDamageEvent, SLOT_COUNT};
use crate::source::replay::rosters_match;
use crate::source::{MatchSource, SourceKind, SourceMetadata, SourceStatus};

/// Default public read-only Deadlock API base URL for live match discovery.
pub const DEFAULT_DEADLOCK_API_BASE_URL: &str = "https://api.deadlock-api.com";

/// Deadlock's Steam App ID used in Valve's SourceTV HTTP headers.
pub const DEADLOCK_STEAM_APP_ID: u32 = 1422450;

/// Default retention window (in match-clock seconds) for [`RollingEventBuffer`].
pub const DEFAULT_RING_BUFFER_RETENTION_SEC: f32 = 30.0;

/// Default HTTP timeout for read-only discovery requests.
pub const DEFAULT_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(5);

/// Default HTTP timeout for SourceTV fragment requests.
pub const DEFAULT_STREAM_TIMEOUT: Duration = Duration::from_secs(15);

/// Default initial backoff delay before reconnecting after a transient stream failure.
pub const DEFAULT_RECONNECT_INITIAL_DELAY: Duration = Duration::from_millis(250);

/// Default maximum backoff delay between reconnect attempts.
pub const DEFAULT_RECONNECT_MAX_DELAY: Duration = Duration::from_secs(5);

/// Default maximum consecutive stream errors before transitioning to [`SourceStatus::Error`].
pub const DEFAULT_MAX_CONSECUTIVE_ERRORS: u32 = 8;

/// Origin of a discovered live SourceTV broadcast URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryOrigin {
    /// Matched via read-only `api.deadlock-api.com` `/v1/matches/active` + `/v1/matches/live/urls`.
    Api,
    /// Extracted from a local Deadlock `console.log` `[HLTV Broadcast]` entry.
    ConsoleLog,
    /// Provided explicitly by the user via `--broadcast <URL>`.
    ExplicitBroadcast,
}

/// Configuration for live SourceTV match discovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveDiscoveryConfig {
    /// Base URL for the Deadlock API (injectable for `127.0.0.1:0` mock tests).
    pub api_base_url: String,
    /// Optional path to Deadlock's `console.log` for fallback discovery.
    pub console_log_path: Option<PathBuf>,
    /// Per-request HTTP timeout for read-only discovery `GET` calls.
    pub request_timeout: Duration,
}

impl Default for LiveDiscoveryConfig {
    fn default() -> Self {
        Self {
            api_base_url: DEFAULT_DEADLOCK_API_BASE_URL.to_owned(),
            console_log_path: None,
            request_timeout: DEFAULT_DISCOVERY_TIMEOUT,
        }
    }
}

impl LiveDiscoveryConfig {
    /// Creates a discovery config targeting a custom API base URL (e.g., local mock server).
    #[must_use]
    pub fn with_api_base_url(api_base_url: impl Into<String>) -> Self {
        Self {
            api_base_url: api_base_url.into(),
            ..Self::default()
        }
    }

    /// Sets an optional `console.log` path used as fallback when API discovery fails.
    #[must_use]
    pub fn with_console_log_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.console_log_path = Some(path.into());
        self
    }

    /// Sets the per-request HTTP timeout for discovery requests.
    #[must_use]
    pub const fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }
}

/// Result of resolving a live SourceTV broadcast URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredBroadcast {
    /// Deadlock match ID when discovered via the active matches API.
    pub match_id: Option<u64>,
    /// Normalized base SourceTV broadcast URL (e.g. `http://dist1-ord1.steamcontent.com/tv/<id>_<salt>`).
    pub broadcast_url: String,
    /// Discovered `(hero_id, team)` roster pairs when resolved via the API.
    pub roster: Vec<(u32, u8)>,
    /// How this broadcast URL was discovered.
    pub origin: DiscoveryOrigin,
}

/// Configuration for [`LiveSourceTvAdapter::connect`].
#[derive(Debug, Clone, PartialEq)]
pub struct LiveSourceConfig {
    /// Base SourceTV broadcast URL (e.g. `http://dist1-ord1.steamcontent.com/tv/<id>_<salt>`).
    pub broadcast_url: String,
    /// Optional Deadlock match ID for status labels and metadata.
    pub match_id: Option<u64>,
    /// Optional initial `(hero_id, team)` roster known from discovery.
    pub initial_roster: Vec<(u32, u8)>,
    /// Minimum qualifying hero damage threshold in HP + shield points.
    pub min_damage: f32,
    /// Rolling ring buffer retention window in match-clock seconds.
    pub retention_sec: f32,
    /// Initial reconnect backoff delay after transient fragment/network failures.
    pub reconnect_initial_delay: Duration,
    /// Maximum reconnect backoff delay.
    pub reconnect_max_delay: Duration,
    /// Maximum consecutive stream errors before entering [`SourceStatus::Error`].
    pub max_consecutive_errors: u32,
    /// Per-request HTTP timeout for SourceTV requests.
    pub request_timeout: Duration,
}

impl LiveSourceConfig {
    /// Creates a [`LiveSourceConfig`] for the given broadcast URL and `min_damage` threshold.
    #[must_use]
    pub fn new(broadcast_url: impl Into<String>, min_damage: f32) -> Self {
        Self {
            broadcast_url: broadcast_url.into(),
            match_id: None,
            initial_roster: Vec::new(),
            min_damage,
            retention_sec: DEFAULT_RING_BUFFER_RETENTION_SEC,
            reconnect_initial_delay: DEFAULT_RECONNECT_INITIAL_DELAY,
            reconnect_max_delay: DEFAULT_RECONNECT_MAX_DELAY,
            max_consecutive_errors: DEFAULT_MAX_CONSECUTIVE_ERRORS,
            request_timeout: DEFAULT_STREAM_TIMEOUT,
        }
    }

    /// Creates a [`LiveSourceConfig`] directly from a [`DiscoveredBroadcast`].
    #[must_use]
    pub fn from_discovered(discovered: &DiscoveredBroadcast, min_damage: f32) -> Self {
        Self {
            broadcast_url: discovered.broadcast_url.clone(),
            match_id: discovered.match_id,
            initial_roster: discovered.roster.clone(),
            ..Self::new(discovered.broadcast_url.clone(), min_damage)
        }
    }
}

/// Errors returned when constructing or connecting a [`LiveSourceTvAdapter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveSourceError {
    /// Supplied broadcast URL is empty or not an `http://` / `https://` URL.
    InvalidBroadcastUrl(String),
    /// Failed to spawn the background SourceTV streaming worker thread.
    ThreadSpawn(String),
}

impl fmt::Display for LiveSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBroadcastUrl(url) => {
                write!(f, "invalid SourceTV broadcast URL: '{url}'")
            }
            Self::ThreadSpawn(err) => {
                write!(f, "failed to spawn SourceTV worker thread: {err}")
            }
        }
    }
}

impl std::error::Error for LiveSourceError {}

/// Bounded rolling ring buffer of decoded hero damage events keyed by `game_time_sec`.
///
/// Retains events within `[latest_game_time_sec - retention_sec, latest_game_time_sec]`
/// so the highlight engine can drain smooth time windows across 3-second SourceTV
/// CDN fragments while keeping memory flat over long matches.
#[derive(Debug, Clone)]
pub struct RollingEventBuffer {
    retention_sec: f32,
    entries: VecDeque<(f32, HeroDamageEvent)>,
    latest_game_time_sec: Option<f32>,
    total_ingested: usize,
    evicted_count: usize,
}

impl Default for RollingEventBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_RING_BUFFER_RETENTION_SEC)
    }
}

impl RollingEventBuffer {
    /// Creates an empty rolling buffer retaining `retention_sec` seconds of match time.
    ///
    /// Falls back to [`DEFAULT_RING_BUFFER_RETENTION_SEC`] if `retention_sec` is non-finite
    /// or `<= 0.0`.
    #[must_use]
    pub fn new(retention_sec: f32) -> Self {
        let valid_retention = if retention_sec.is_finite() && retention_sec > 0.0 {
            retention_sec
        } else {
            DEFAULT_RING_BUFFER_RETENTION_SEC
        };
        Self {
            retention_sec: valid_retention,
            entries: VecDeque::new(),
            latest_game_time_sec: None,
            total_ingested: 0,
            evicted_count: 0,
        }
    }

    /// Inserts a single decoded hero damage event in ascending `game_time_sec` order,
    /// suppressing exact duplicates already present in the retention window and evicting
    /// entries older than `latest_game_time_sec - retention_sec`.
    ///
    /// Returns `true` if the event was inserted, or `false` if it was non-finite, already
    /// older than the retention horizon, or an exact duplicate.
    pub fn push(&mut self, event: HeroDamageEvent) -> bool {
        if !event.game_time_sec.is_finite() || !event.damage_total.is_finite() {
            return false;
        }

        if let Some(latest) = self.latest_game_time_sec
            && event.game_time_sec < latest - self.retention_sec
        {
            return false;
        }

        // Check for exact duplicates at the same timestamp (guards against overlapping
        // fragment redelivery on reconnect).
        let eq_start = self
            .entries
            .partition_point(|&(t, _)| t < event.game_time_sec);
        let mut idx = eq_start;
        while let Some(&(t, existing)) = self.entries.get(idx) {
            if t > event.game_time_sec {
                break;
            }
            if existing.game_time_sec.to_bits() == event.game_time_sec.to_bits()
                && existing.victim_hero_id == event.victim_hero_id
                && existing.damage_total.to_bits() == event.damage_total.to_bits()
            {
                return false;
            }
            idx += 1;
        }

        if idx == self.entries.len() {
            self.entries.push_back((event.game_time_sec, event));
        } else {
            self.entries.insert(idx, (event.game_time_sec, event));
        }

        self.total_ingested = self.total_ingested.saturating_add(1);
        let new_latest = self
            .latest_game_time_sec
            .map_or(event.game_time_sec, |prev| prev.max(event.game_time_sec));
        self.latest_game_time_sec = Some(new_latest);

        let cutoff = new_latest - self.retention_sec;
        while let Some(&(front_time, _)) = self.entries.front() {
            if front_time < cutoff {
                self.entries.pop_front();
                self.evicted_count = self.evicted_count.saturating_add(1);
            } else {
                break;
            }
        }

        true
    }

    /// Inserts a batch of events, returning the number of newly accepted events.
    pub fn push_batch(&mut self, events: impl IntoIterator<Item = HeroDamageEvent>) -> usize {
        let mut accepted = 0usize;
        for event in events {
            if self.push(event) {
                accepted += 1;
            }
        }
        accepted
    }

    /// Queries all buffered events in the half-open window `(start_time_sec, end_time_sec]`,
    /// ordered by ascending `game_time_sec`, using O(log n) binary search.
    #[must_use]
    pub fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent> {
        if !start_time_sec.is_finite()
            || !end_time_sec.is_finite()
            || end_time_sec <= start_time_sec
        {
            return Vec::new();
        }

        let start_idx = self.entries.partition_point(|&(t, _)| t <= start_time_sec);
        let end_idx = self.entries.partition_point(|&(t, _)| t <= end_time_sec);
        if start_idx >= end_idx {
            return Vec::new();
        }

        self.entries
            .range(start_idx..end_idx)
            .map(|&(_, event)| event)
            .collect()
    }

    /// Clears all buffered events.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Number of events currently retained in the ring buffer.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no events are currently retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Configured retention window in seconds.
    #[must_use]
    pub const fn retention_sec(&self) -> f32 {
        self.retention_sec
    }

    /// Highest `game_time_sec` observed so far.
    #[must_use]
    pub const fn latest_game_time_sec(&self) -> Option<f32> {
        self.latest_game_time_sec
    }

    /// Total number of accepted events ingested over the lifetime of this buffer.
    #[must_use]
    pub const fn total_ingested(&self) -> usize {
        self.total_ingested
    }

    /// Total number of expired events evicted from the front of the buffer.
    #[must_use]
    pub const fn evicted_count(&self) -> usize {
        self.evicted_count
    }
}

/// Normalizes a SourceTV broadcast URL by stripping trailing punctuation and
/// fragment endpoints (`/sync`, `/<n>/start`, `/<n>/full`, `/<n>/delta`).
#[must_use]
pub fn normalize_broadcast_url(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['"', '\'', '<', '>', '(', ')', '[', ']'])
        .trim_end_matches(['"', '\'', '<', '>', '(', ')', '[', ']', ',', ';', '.']);

    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }

    let mut base = trimmed.trim_end_matches('/').to_owned();
    if let Some(stripped) = base.strip_suffix("/sync") {
        base = stripped.trim_end_matches('/').to_owned();
    } else if let Some((prefix, last)) = base.rsplit_once('/')
        && matches!(last, "start" | "full" | "delta")
        && let Some((grand_prefix, frag_num)) = prefix.rsplit_once('/')
        && !frag_num.is_empty()
        && frag_num.chars().all(|ch| ch.is_ascii_digit())
    {
        base = grand_prefix.trim_end_matches('/').to_owned();
    }

    if base.is_empty() { None } else { Some(base) }
}

/// Extracts the most recent valid `[HLTV Broadcast]` URL from Deadlock's `console.log` text.
#[must_use]
pub fn extract_latest_broadcast_url_from_log(contents: &str) -> Option<String> {
    for line in contents.lines().rev() {
        if !line.to_ascii_lowercase().contains("[hltv broadcast]") {
            continue;
        }
        let url_start = line.find("https://").or_else(|| line.find("http://"));
        let Some(start_idx) = url_start else {
            continue;
        };
        let token = line[start_idx..]
            .split_whitespace()
            .next()
            .unwrap_or_default();
        if let Some(normalized) = normalize_broadcast_url(token) {
            return Some(normalized);
        }
    }
    None
}

/// Reads a local Deadlock `console.log` file and returns the latest `[HLTV Broadcast]` URL.
#[must_use]
pub fn discover_broadcast_from_console_log(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    extract_latest_broadcast_url_from_log(&text)
}

/// Resolves Deadlock's `console.log` path from either a Deadlock install root or a direct file path.
#[must_use]
pub fn resolve_console_log_path(deadlock_dir: &Path) -> Option<PathBuf> {
    if deadlock_dir.is_file() {
        return Some(deadlock_dir.to_path_buf());
    }
    [
        deadlock_dir
            .join("game")
            .join("citadel")
            .join("console.log"),
        deadlock_dir.join("citadel").join("console.log"),
        deadlock_dir.join("console.log"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

#[derive(Debug, Deserialize)]
struct ActiveMatchDto {
    match_id: u64,
    #[serde(default)]
    players: Vec<ActiveMatchPlayerDto>,
}

#[derive(Debug, Deserialize)]
struct ActiveMatchPlayerDto {
    hero_id: u32,
    #[serde(default)]
    team: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct LiveBroadcastUrlDto {
    match_id: u64,
    #[serde(alias = "url")]
    broadcast_url: String,
}

#[derive(Debug, Deserialize)]
struct SingleLiveBroadcastUrlDto {
    #[serde(alias = "url")]
    broadcast_url: String,
}

fn parse_api_team(value: Option<&serde_json::Value>) -> Option<u8> {
    let val = value?;
    if let Some(num) = val.as_u64() {
        return match num {
            0 | 2 => Some(TEAM_AMBER),
            1 | 3 => Some(TEAM_SAPPHIRE),
            _ => None,
        };
    }
    if let Some(text) = val.as_str() {
        let lower = text.trim().to_ascii_lowercase();
        return match lower.as_str() {
            "0" | "2" | "team0" | "amber" | "teamamber" => Some(TEAM_AMBER),
            "1" | "3" | "team1" | "sapphire" | "teamsapphire" => Some(TEAM_SAPPHIRE),
            _ => None,
        };
    }
    None
}

fn build_active_match_roster(players: &[ActiveMatchPlayerDto]) -> Vec<(u32, u8)> {
    let mut roster: Vec<(u32, u8)> = players
        .iter()
        .filter_map(|p| {
            if p.hero_id == 0 {
                return None;
            }
            let team = parse_api_team(p.team.as_ref())?;
            Some((p.hero_id, team))
        })
        .collect();
    roster.sort_unstable();
    roster.dedup();
    roster
}

fn count_roster_overlap(
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    candidate_roster: &[(u32, u8)],
) -> usize {
    heartbeat_roster
        .iter()
        .flatten()
        .filter(|&&hero_id| candidate_roster.iter().any(|&(cand, _)| cand == hero_id))
        .count()
}

fn build_discovery_http_client(timeout: Duration) -> Result<reqwest::Client, reqwest::Error> {
    // Do NOT inject a manual Accept-Encoding header here so reqwest's built-in
    // gzip decompression automatically inflates compressed API responses.
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent("hdi-helper/0.1 (Spectator-only; read-only GET)")
        .build()
}

fn build_sourcetv_http_client(timeout: Duration) -> Result<reqwest::Client, reqwest::Error> {
    let mut builder = reqwest::Client::builder().timeout(timeout);
    if let Ok(headers) = default_headers(DEADLOCK_STEAM_APP_ID) {
        builder = builder.default_headers(headers);
    }
    builder.build()
}

/// Discovers the active spectated match's SourceTV broadcast URL asynchronously.
///
/// Queries `GET {api_base_url}/v1/matches/active` and `GET {api_base_url}/v1/matches/live/urls`
/// (strictly read-only `GET` with zero body), matching the 12-Hero `/heartbeat` roster.
/// Falls back to `console.log` when configured and API discovery yields no match or fails.
pub async fn discover_live_broadcast_async(
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    config: &LiveDiscoveryConfig,
) -> Option<DiscoveredBroadcast> {
    if let Some(found) = discover_via_api(heartbeat_roster, config).await {
        return Some(found);
    }

    if let Some(ref log_path) = config.console_log_path
        && let Some(broadcast_url) = discover_broadcast_from_console_log(log_path)
    {
        return Some(DiscoveredBroadcast {
            match_id: None,
            broadcast_url,
            roster: Vec::new(),
            origin: DiscoveryOrigin::ConsoleLog,
        });
    }

    None
}

async fn discover_via_api(
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    config: &LiveDiscoveryConfig,
) -> Option<DiscoveredBroadcast> {
    let base = config.api_base_url.trim_end_matches('/');
    if base.is_empty() {
        return None;
    }

    let client = build_discovery_http_client(config.request_timeout).ok()?;

    let active_url = format!("{base}/v1/matches/active");
    let active_resp = match client.get(&active_url).send().await {
        Ok(resp) => resp,
        Err(err) => {
            eprintln!("hdi-helper: live discovery GET {active_url} failed: {err}");
            return None;
        }
    };
    if !active_resp.status().is_success() {
        eprintln!(
            "hdi-helper: live discovery GET {active_url} returned HTTP {}",
            active_resp.status()
        );
        return None;
    }
    let active_matches: Vec<ActiveMatchDto> = match active_resp.json().await {
        Ok(matches) => matches,
        Err(err) => {
            eprintln!("hdi-helper: live discovery failed to parse {active_url}: {err}");
            return None;
        }
    };

    let active_count = active_matches.len();
    struct MatchedCandidate {
        match_id: u64,
        roster: Vec<(u32, u8)>,
        overlap: usize,
    }

    let mut matching_candidates: Vec<MatchedCandidate> = active_matches
        .into_iter()
        .filter_map(|m| {
            let roster = build_active_match_roster(&m.players);
            if !rosters_match(heartbeat_roster, &roster) {
                return None;
            }
            let overlap = count_roster_overlap(heartbeat_roster, &roster);
            Some(MatchedCandidate {
                match_id: m.match_id,
                roster,
                overlap,
            })
        })
        .collect();

    if matching_candidates.is_empty() {
        eprintln!(
            "hdi-helper: live discovery checked {active_count} active match(es) — no roster match for {heartbeat_roster:?}"
        );
        return None;
    }

    // Rank highest overlap first (preferring full 12/12 matches), breaking ties by newest match_id.
    matching_candidates.sort_by(|a, b| {
        b.overlap
            .cmp(&a.overlap)
            .then_with(|| b.match_id.cmp(&a.match_id))
    });

    let live_urls_endpoint = format!("{base}/v1/matches/live/urls");
    let mut url_map: HashMap<u64, String> = HashMap::new();
    if let Ok(urls_resp) = client.get(&live_urls_endpoint).send().await
        && urls_resp.status().is_success()
        && let Ok(live_urls) = urls_resp.json::<Vec<LiveBroadcastUrlDto>>().await
    {
        url_map = live_urls
            .into_iter()
            .filter_map(|entry| {
                let normalized = normalize_broadcast_url(&entry.broadcast_url)?;
                Some((entry.match_id, normalized))
            })
            .collect();
    }

    for candidate in &matching_candidates {
        if let Some(url) = url_map.get(&candidate.match_id) {
            return Some(DiscoveredBroadcast {
                match_id: Some(candidate.match_id),
                broadcast_url: url.clone(),
                roster: candidate.roster.clone(),
                origin: DiscoveryOrigin::Api,
            });
        }
    }

    // Fallback: resolve the broadcast URL on demand via read-only GET /v1/matches/{match_id}/live/url
    // for matched candidates that were not yet present in the bulk /v1/matches/live/urls cache.
    for candidate in &matching_candidates {
        let single_url = format!("{base}/v1/matches/{}/live/url", candidate.match_id);
        let Ok(resp) = client.get(&single_url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(dto) = resp.json::<SingleLiveBroadcastUrlDto>().await else {
            continue;
        };
        if let Some(normalized) = normalize_broadcast_url(&dto.broadcast_url) {
            return Some(DiscoveredBroadcast {
                match_id: Some(candidate.match_id),
                broadcast_url: normalized,
                roster: candidate.roster.clone(),
                origin: DiscoveryOrigin::Api,
            });
        }
    }

    None
}

/// Synchronous convenience wrapper around [`discover_live_broadcast_async`].
#[must_use]
pub fn discover_live_broadcast(
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    config: &LiveDiscoveryConfig,
) -> Option<DiscoveredBroadcast> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(discover_live_broadcast_async(heartbeat_roster, config))
}

#[derive(Debug)]
struct LiveSharedState {
    buffer: RollingEventBuffer,
    status: SourceStatus,
    roster: Vec<(u32, u8)>,
    total_events: usize,
}

#[derive(Debug)]
enum LiveVisitorError {
    Cancelled,
    MatchEnded,
    Decoder(DamageDecoderError),
}

impl fmt::Display for LiveVisitorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "live SourceTV stream cancelled"),
            Self::MatchEnded => write!(f, "live SourceTV match ended (DemStop)"),
            Self::Decoder(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for LiveVisitorError {}

struct StreamingDamageVisitor {
    decoder: DamageDecoder,
    shared: Arc<Mutex<LiveSharedState>>,
    stop_flag: Arc<AtomicBool>,
}

impl StreamingDamageVisitor {
    fn new(
        min_damage: f32,
        shared: Arc<Mutex<LiveSharedState>>,
        stop_flag: Arc<AtomicBool>,
    ) -> Self {
        Self {
            decoder: DamageDecoder::new(min_damage),
            shared,
            stop_flag,
        }
    }

    fn check_cancelled(&self) -> Result<(), LiveVisitorError> {
        if self.stop_flag.load(Ordering::Acquire) {
            Err(LiveVisitorError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn flush_to_shared(&mut self) {
        let drained = self.decoder.drain_events();
        let decoder_roster = self.decoder.roster();
        if drained.is_empty() && decoder_roster.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.shared.lock() {
            if !drained.is_empty() {
                let inserted = guard.buffer.push_batch(drained);
                guard.total_events = guard.total_events.saturating_add(inserted);
            }
            if !decoder_roster.is_empty() {
                guard.roster = decoder_roster;
            }
        }
    }
}

impl Visitor for StreamingDamageVisitor {
    type Error = LiveVisitorError;

    fn should_track_entity(&self, serializer_name_hash: u64) -> bool {
        self.decoder.should_track_entity(serializer_name_hash)
    }

    fn set_collecting(&mut self, collecting: bool) {
        self.decoder.set_collecting(collecting);
    }

    fn on_cmd(
        &mut self,
        ctx: &Context,
        cmd_header: &CmdHeader,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        self.check_cancelled()?;
        Visitor::on_cmd(&mut self.decoder, ctx, cmd_header, data)
            .map_err(LiveVisitorError::Decoder)?;
        if cmd_header.cmd == EDemoCommands::DemStop {
            self.flush_to_shared();
            return Err(LiveVisitorError::MatchEnded);
        }
        Ok(())
    }

    fn on_entity(
        &mut self,
        ctx: &Context,
        delta_header: DeltaHeader,
        entity: &Entity,
    ) -> Result<(), Self::Error> {
        self.check_cancelled()?;
        Visitor::on_entity(&mut self.decoder, ctx, delta_header, entity)
            .map_err(LiveVisitorError::Decoder)
    }

    fn on_packet(
        &mut self,
        ctx: &Context,
        packet_type: u32,
        data: &[u8],
    ) -> Result<(), Self::Error> {
        self.check_cancelled()?;
        Visitor::on_packet(&mut self.decoder, ctx, packet_type, data)
            .map_err(LiveVisitorError::Decoder)?;
        self.flush_to_shared();
        Ok(())
    }

    fn on_tick_end(&mut self, ctx: &Context) -> Result<(), Self::Error> {
        self.check_cancelled()?;
        Visitor::on_tick_end(&mut self.decoder, ctx).map_err(LiveVisitorError::Decoder)?;
        self.flush_to_shared();
        Ok(())
    }
}

/// Live SourceTV [`MatchSource`] adapter streaming Valve's 3-second CDN fragments
/// into a bounded ~30-second [`RollingEventBuffer`].
pub struct LiveSourceTvAdapter {
    label: String,
    broadcast_url: String,
    shared: Arc<Mutex<LiveSharedState>>,
    stop_flag: Arc<AtomicBool>,
    cancel_tx: watch::Sender<bool>,
    worker: Option<JoinHandle<()>>,
}

impl fmt::Debug for LiveSourceTvAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveSourceTvAdapter")
            .field("label", &self.label)
            .field("broadcast_url", &self.broadcast_url)
            .field("stopped", &self.stop_flag.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl LiveSourceTvAdapter {
    /// Connects to a live SourceTV broadcast URL in a dedicated background worker thread
    /// and begins streaming decoded hero damage events into a bounded rolling ring buffer.
    pub fn connect(config: LiveSourceConfig) -> Result<Self, LiveSourceError> {
        let broadcast_url = normalize_broadcast_url(&config.broadcast_url)
            .ok_or_else(|| LiveSourceError::InvalidBroadcastUrl(config.broadcast_url.clone()))?;

        let label = match config.match_id {
            Some(id) => format!("live match {id}"),
            None => broadcast_url
                .rsplit('/')
                .next()
                .filter(|seg| !seg.is_empty())
                .map_or_else(|| broadcast_url.clone(), |seg| format!("live tv/{seg}")),
        };

        let shared = Arc::new(Mutex::new(LiveSharedState {
            buffer: RollingEventBuffer::new(config.retention_sec),
            status: SourceStatus::Streaming,
            roster: config.initial_roster.clone(),
            total_events: 0,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (cancel_tx, cancel_rx) = watch::channel(false);

        let worker_shared = Arc::clone(&shared);
        let worker_stop = Arc::clone(&stop_flag);
        let worker_url = broadcast_url.clone();

        let worker = thread::Builder::new()
            .name("hdi-sourcetv".to_owned())
            .spawn(move || {
                run_stream_worker(worker_url, config, worker_shared, worker_stop, cancel_rx);
            })
            .map_err(|err| LiveSourceError::ThreadSpawn(err.to_string()))?;

        Ok(Self {
            label,
            broadcast_url,
            shared,
            stop_flag,
            cancel_tx,
            worker: Some(worker),
        })
    }

    /// Returns the normalized SourceTV broadcast URL this adapter is streaming from.
    #[must_use]
    pub fn broadcast_url(&self) -> &str {
        &self.broadcast_url
    }
}

/// Advances a streaming match-source cursor using only drained events so
/// 3-second CDN fragments arriving slightly behind the spectator clock are
/// never skipped.
#[must_use]
pub fn advance_streaming_cursor(
    window: (f32, f32),
    prev_cursor: Option<f32>,
    events: &[HeroDamageEvent],
) -> f32 {
    if let Some(max_event_sec) = events.iter().map(|e| e.game_time_sec).reduce(f32::max) {
        prev_cursor.map_or(max_event_sec, |prev| prev.max(max_event_sec))
    } else {
        prev_cursor.unwrap_or(window.0)
    }
}

impl MatchSource for LiveSourceTvAdapter {
    fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent> {
        if self.stop_flag.load(Ordering::Acquire) {
            return Vec::new();
        }
        let Ok(guard) = self.shared.lock() else {
            return Vec::new();
        };
        guard.buffer.events_in_window(start_time_sec, end_time_sec)
    }

    fn advance_cursor(
        &self,
        window: (f32, f32),
        prev_cursor: Option<f32>,
        events: &[HeroDamageEvent],
    ) -> f32 {
        advance_streaming_cursor(window, prev_cursor, events)
    }

    fn status(&self) -> SourceStatus {
        if self.stop_flag.load(Ordering::Acquire) {
            return SourceStatus::Ended;
        }
        self.shared
            .lock()
            .map_or_else(|_| SourceStatus::Ended, |guard| guard.status.clone())
    }

    fn metadata(&self) -> SourceMetadata {
        let (roster, total_events) = self.shared.lock().map_or_else(
            |_| (Vec::new(), 0),
            |guard| (guard.roster.clone(), guard.total_events),
        );
        SourceMetadata {
            kind: SourceKind::LiveSourceTv,
            label: self.label.clone(),
            path: None,
            roster,
            total_events,
        }
    }

    fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        let _ = self.cancel_tx.send(true);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        finish_and_clear(&self.shared);
    }
}

impl Drop for LiveSourceTvAdapter {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn set_shared_status(shared: &Arc<Mutex<LiveSharedState>>, status: SourceStatus) {
    if let Ok(mut guard) = shared.lock() {
        guard.status = status;
    }
}

fn finish_and_clear(shared: &Arc<Mutex<LiveSharedState>>) {
    if let Ok(mut guard) = shared.lock() {
        guard.status = SourceStatus::Ended;
        guard.buffer.clear();
    }
}

fn run_stream_worker(
    broadcast_url: String,
    config: LiveSourceConfig,
    shared: Arc<Mutex<LiveSharedState>>,
    stop_flag: Arc<AtomicBool>,
    cancel_rx: watch::Receiver<bool>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            set_shared_status(
                &shared,
                SourceStatus::Error(format!("failed to create async runtime: {err}")),
            );
            return;
        }
    };

    runtime.block_on(stream_loop(
        broadcast_url,
        config,
        shared,
        stop_flag,
        cancel_rx,
    ));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionOutcome {
    Ended,
    Cancelled,
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    let _ = cancel_rx.wait_for(|&stopped| stopped).await;
}

async fn run_stream_session(
    client: &reqwest::Client,
    broadcast_url: &str,
    min_damage: f32,
    shared: &Arc<Mutex<LiveSharedState>>,
    stop_flag: &Arc<AtomicBool>,
    cancel_rx: &mut watch::Receiver<bool>,
    made_progress: &mut bool,
) -> Result<SessionOutcome, String> {
    if *cancel_rx.borrow() || stop_flag.load(Ordering::Acquire) {
        return Ok(SessionOutcome::Cancelled);
    }

    let stream = tokio::select! {
        biased;
        () = wait_for_cancel(cancel_rx) => return Ok(SessionOutcome::Cancelled),
        res = BroadcastHttp::start_streaming(client.clone(), broadcast_url.to_owned()) => {
            res.map_err(|err| format!("SourceTV connection failed: {err}"))?
        }
    };

    set_shared_status(shared, SourceStatus::Streaming);

    let visitor =
        StreamingDamageVisitor::new(min_damage, Arc::clone(shared), Arc::clone(stop_flag));
    let mut parser = Parser::from_stream_with_visitor(stream, visitor)
        .map_err(|err| format!("SourceTV parser init failed: {err}"))?;

    while !*cancel_rx.borrow() && !stop_flag.load(Ordering::Acquire) {
        let next_packet = tokio::select! {
            biased;
            () = wait_for_cancel(cancel_rx) => return Ok(SessionOutcome::Cancelled),
            pkt = parser.demo_stream_mut().next_packet() => pkt,
        };

        match next_packet {
            None => return Ok(SessionOutcome::Ended),
            Some(Ok(_)) => match parser.run_to_end() {
                Ok(()) => {
                    *made_progress = true;
                }
                Err(ParserError::Visitor(LiveVisitorError::Cancelled)) => {
                    return Ok(SessionOutcome::Cancelled);
                }
                Err(ParserError::Visitor(LiveVisitorError::MatchEnded)) => {
                    return Ok(SessionOutcome::Ended);
                }
                Err(err) => return Err(format!("SourceTV parse failed: {err}")),
            },
            Some(Err(err)) => return Err(format!("SourceTV fragment fetch failed: {err}")),
        }
    }

    Ok(SessionOutcome::Cancelled)
}

async fn stream_loop(
    broadcast_url: String,
    config: LiveSourceConfig,
    shared: Arc<Mutex<LiveSharedState>>,
    stop_flag: Arc<AtomicBool>,
    mut cancel_rx: watch::Receiver<bool>,
) {
    let client = match build_sourcetv_http_client(config.request_timeout) {
        Ok(c) => c,
        Err(err) => {
            set_shared_status(
                &shared,
                SourceStatus::Error(format!("failed to build HTTP client: {err}")),
            );
            return;
        }
    };

    let max_errors = config.max_consecutive_errors.max(1);
    let initial_delay = config.reconnect_initial_delay;
    let max_delay = config.reconnect_max_delay.max(initial_delay);
    let mut backoff = initial_delay;
    let mut consecutive_errors: u32 = 0;

    while !*cancel_rx.borrow() && !stop_flag.load(Ordering::Acquire) {
        let mut made_progress = false;
        match run_stream_session(
            &client,
            &broadcast_url,
            config.min_damage,
            &shared,
            &stop_flag,
            &mut cancel_rx,
            &mut made_progress,
        )
        .await
        {
            Ok(SessionOutcome::Ended | SessionOutcome::Cancelled) => {
                finish_and_clear(&shared);
                return;
            }
            Err(err) => {
                if made_progress {
                    consecutive_errors = 0;
                    backoff = initial_delay;
                }
                consecutive_errors = consecutive_errors.saturating_add(1);
                if consecutive_errors >= max_errors {
                    set_shared_status(
                        &shared,
                        SourceStatus::Error(format!(
                            "{err} (after {consecutive_errors} consecutive attempts)"
                        )),
                    );
                    return;
                }
                if !sleep_or_cancel(backoff, &stop_flag, &mut cancel_rx).await {
                    finish_and_clear(&shared);
                    return;
                }
                backoff = backoff.saturating_mul(2).min(max_delay);
            }
        }
    }

    finish_and_clear(&shared);
}

/// Sleeps for `delay` unless `stop_flag` / `cancel_rx` signals cancellation first.
/// Returns `true` if the sleep completed normally, or `false` if cancelled.
async fn sleep_or_cancel(
    delay: Duration,
    stop_flag: &AtomicBool,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    if *cancel_rx.borrow() || stop_flag.load(Ordering::Acquire) {
        return false;
    }
    tokio::select! {
        biased;
        () = wait_for_cancel(cancel_rx) => false,
        () = tokio::time::sleep(delay) => !*cancel_rx.borrow() && !stop_flag.load(Ordering::Acquire),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::sync::atomic::AtomicUsize;

    use tempfile::tempdir;
    use valveprotos::common::EDemoCommands;

    use super::*;

    #[derive(Debug, Clone)]
    struct RecordedRequest {
        method: String,
        path: String,
        body_len: usize,
    }

    struct MockHttpServer {
        addr: SocketAddr,
        requests: Arc<Mutex<Vec<RecordedRequest>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl MockHttpServer {
        fn start<F>(handler: F) -> Self
        where
            F: Fn(&str, usize) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock server");
            listener
                .set_nonblocking(true)
                .expect("set nonblocking on mock listener");
            let addr = listener.local_addr().expect("mock local_addr");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));

            let reqs_clone = Arc::clone(&requests);
            let stop_clone = Arc::clone(&stop);
            let handler = Arc::new(handler);

            let handle = thread::spawn(move || {
                let mut hit_count: usize = 0;
                while !stop_clone.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 8192];
                            let n = stream.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                continue;
                            }
                            let raw = String::from_utf8_lossy(&buf[..n]);
                            let first_line = raw.lines().next().unwrap_or("");
                            let mut parts = first_line.split_whitespace();
                            let method = parts.next().unwrap_or("").to_owned();
                            let path = parts.next().unwrap_or("/").to_owned();

                            let body_len =
                                raw.split_once("\r\n\r\n").map_or(0, |(_, body)| body.len());

                            if let Ok(mut guard) = reqs_clone.lock() {
                                guard.push(RecordedRequest {
                                    method,
                                    path: path.clone(),
                                    body_len,
                                });
                            }

                            hit_count += 1;
                            let (status, content_type, body) = handler(&path, hit_count);
                            let reason = match status {
                                200 => "OK",
                                404 => "Not Found",
                                500 => "Internal Server Error",
                                503 => "Service Unavailable",
                                _ => "Status",
                            };
                            let header = format!(
                                "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(&body);
                            let _ = stream.flush();
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });

            Self {
                addr,
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn base_url(&self) -> String {
            format!("http://{}", self.addr)
        }

        fn recorded_requests(&self) -> Vec<RecordedRequest> {
            self.requests
                .lock()
                .map_or_else(|_| Vec::new(), |guard| guard.clone())
        }
    }

    impl Drop for MockHttpServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn sample_roster() -> [Option<u32>; SLOT_COUNT] {
        [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7),
            Some(8),
            Some(9),
            Some(10),
            Some(11),
            Some(12),
        ]
    }

    /// Encodes a single broadcast-format command using SourceTV's fixed 10-byte header:
    /// `[cmd: u8, tick: i32 LE, flags: u8, body_size: u32 LE] + body`.
    fn encode_broadcast_cmd(cmd: EDemoCommands, tick: i32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(10 + body.len());
        out.push(cmd as i32 as u8);
        out.extend_from_slice(&tick.to_le_bytes());
        out.push(0u8);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn discovery_matches_12_hero_roster_and_enforces_read_only_get() {
        let active_json = r#"[
            {
                "match_id": 1001,
                "players": [
                    {"hero_id": 1, "team": 0}, {"hero_id": 2, "team": 0}, {"hero_id": 3, "team": 0},
                    {"hero_id": 4, "team": 0}, {"hero_id": 5, "team": 0}, {"hero_id": 99, "team": 0},
                    {"hero_id": 7, "team": 1}, {"hero_id": 8, "team": 1}, {"hero_id": 9, "team": 1},
                    {"hero_id": 10, "team": 1}, {"hero_id": 11, "team": 1}, {"hero_id": 98, "team": 1}
                ]
            },
            {
                "match_id": 2002,
                "players": [
                    {"hero_id": 7, "team": "Team0"}, {"hero_id": 8, "team": "Team0"}, {"hero_id": 9, "team": "Team0"},
                    {"hero_id": 10, "team": "Team0"}, {"hero_id": 11, "team": "Team0"}, {"hero_id": 12, "team": "Team0"},
                    {"hero_id": 1, "team": "Team1"}, {"hero_id": 2, "team": "Team1"}, {"hero_id": 3, "team": "Team1"},
                    {"hero_id": 4, "team": "Team1"}, {"hero_id": 5, "team": "Team1"}, {"hero_id": 6, "team": "Team1"}
                ]
            }
        ]"#;
        let urls_json = r#"[
            {"match_id": 1001, "broadcast_url": "http://dist1-ord1.steamcontent.com/tv/1001_111"},
            {"match_id": 2002, "broadcast_url": "http://dist1-ord1.steamcontent.com/tv/2002_222/sync"}
        ]"#;

        let server = MockHttpServer::start(move |path, _| match path {
            "/v1/matches/active" => (200, "application/json", active_json.as_bytes().to_vec()),
            "/v1/matches/live/urls" => (200, "application/json", urls_json.as_bytes().to_vec()),
            _ => (404, "text/plain", b"not found".to_vec()),
        });

        let config = LiveDiscoveryConfig::with_api_base_url(server.base_url());
        let found = discover_live_broadcast(&sample_roster(), &config)
            .expect("must resolve exact 12-hero match even with swapped team orientation");

        assert_eq!(found.match_id, Some(2002));
        assert_eq!(
            found.broadcast_url,
            "http://dist1-ord1.steamcontent.com/tv/2002_222"
        );
        assert_eq!(found.origin, DiscoveryOrigin::Api);
        assert_eq!(found.roster.len(), 12);

        // Read-only network discipline: every request must be GET with zero body.
        let reqs = server.recorded_requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].path, "/v1/matches/active");
        assert_eq!(reqs[1].path, "/v1/matches/live/urls");
        for req in &reqs {
            assert_eq!(req.method, "GET", "discovery must only issue HTTP GET");
            assert_eq!(req.body_len, 0, "discovery GET must have empty body");
        }
    }

    #[test]
    fn discovery_falls_back_to_per_match_live_url_endpoint() {
        let active_json = r#"[{
            "match_id": 149200598,
            "players": [
                {"hero_id": 1, "team": 0}, {"hero_id": 2, "team": 0}, {"hero_id": 3, "team": 0},
                {"hero_id": 4, "team": 0}, {"hero_id": 5, "team": 0}, {"hero_id": 6, "team": 0},
                {"hero_id": 7, "team": 1}, {"hero_id": 8, "team": 1}, {"hero_id": 9, "team": 1},
                {"hero_id": 10, "team": 1}, {"hero_id": 11, "team": 1}, {"hero_id": 12, "team": 1}
            ]
        }]"#;
        let single_url_json = r#"{
            "broadcast_url": "http://dist1-ord1.steamcontent.com/tv/149200598_1415023319",
            "lobby_id": 102196582883467834
        }"#;

        let server = MockHttpServer::start(move |path, _| match path {
            "/v1/matches/active" => (200, "application/json", active_json.as_bytes().to_vec()),
            "/v1/matches/live/urls" => (200, "application/json", b"[]".to_vec()),
            "/v1/matches/149200598/live/url" => {
                (200, "application/json", single_url_json.as_bytes().to_vec())
            }
            _ => (404, "text/plain", b"not found".to_vec()),
        });

        let config = LiveDiscoveryConfig::with_api_base_url(server.base_url());
        let found = discover_live_broadcast(&sample_roster(), &config)
            .expect("must resolve broadcast URL via per-match /v1/matches/{id}/live/url fallback");

        assert_eq!(found.match_id, Some(149200598));
        assert_eq!(
            found.broadcast_url,
            "http://dist1-ord1.steamcontent.com/tv/149200598_1415023319"
        );
        assert_eq!(found.origin, DiscoveryOrigin::Api);

        let reqs = server.recorded_requests();
        assert_eq!(reqs.len(), 3);
        assert_eq!(reqs[2].path, "/v1/matches/149200598/live/url");
        for req in &reqs {
            assert_eq!(req.method, "GET");
            assert_eq!(req.body_len, 0);
        }
    }

    #[test]
    fn discovery_edge_cases_unmatched_missing_url_and_http_500() {
        // 1. Partial/unmatched roster returns None cleanly.
        let active_json = r#"[{"match_id": 5001, "players": [{"hero_id": 50, "team": 0}]}]"#;
        let server_unmatched = MockHttpServer::start(move |path, _| match path {
            "/v1/matches/active" => (200, "application/json", active_json.as_bytes().to_vec()),
            "/v1/matches/live/urls" => (200, "application/json", b"[]".to_vec()),
            _ => (404, "text/plain", Vec::new()),
        });
        let cfg = LiveDiscoveryConfig::with_api_base_url(server_unmatched.base_url());
        assert!(discover_live_broadcast(&sample_roster(), &cfg).is_none());

        // 2. Match found in /active but missing from /live/urls returns None cleanly.
        let active_match_json = r#"[{
            "match_id": 6001,
            "players": [
                {"hero_id": 1, "team": 2}, {"hero_id": 2, "team": 2}, {"hero_id": 3, "team": 2},
                {"hero_id": 4, "team": 2}, {"hero_id": 5, "team": 2}, {"hero_id": 6, "team": 2},
                {"hero_id": 7, "team": 3}, {"hero_id": 8, "team": 3}, {"hero_id": 9, "team": 3},
                {"hero_id": 10, "team": 3}, {"hero_id": 11, "team": 3}, {"hero_id": 12, "team": 3}
            ]
        }]"#;
        let server_missing_url = MockHttpServer::start(move |path, _| match path {
            "/v1/matches/active" => (
                200,
                "application/json",
                active_match_json.as_bytes().to_vec(),
            ),
            "/v1/matches/live/urls" => (200, "application/json", b"[]".to_vec()),
            _ => (404, "text/plain", Vec::new()),
        });
        let cfg_missing = LiveDiscoveryConfig::with_api_base_url(server_missing_url.base_url());
        assert!(discover_live_broadcast(&sample_roster(), &cfg_missing).is_none());

        // 3. HTTP 500 does not panic and returns None.
        let server_500 = MockHttpServer::start(|_, _| (500, "text/plain", b"boom".to_vec()));
        let cfg_500 = LiveDiscoveryConfig::with_api_base_url(server_500.base_url());
        assert!(discover_live_broadcast(&sample_roster(), &cfg_500).is_none());

        // 4. Partial /heartbeat roster (< 10 resolved heroes) returns None cleanly.
        let mut partial_roster = [None; SLOT_COUNT];
        partial_roster[0] = Some(1);
        partial_roster[1] = Some(2);
        assert!(discover_live_broadcast(&partial_roster, &cfg_missing).is_none());

        // 5. Slow HTTP server exceeding request_timeout does not panic and returns None.
        let server_slow = MockHttpServer::start(|_, _| {
            thread::sleep(Duration::from_millis(250));
            (200, "application/json", b"[]".to_vec())
        });
        let cfg_timeout = LiveDiscoveryConfig::with_api_base_url(server_slow.base_url())
            .with_request_timeout(Duration::from_millis(40));
        assert!(discover_live_broadcast(&sample_roster(), &cfg_timeout).is_none());
    }

    #[test]
    fn console_log_fallback_extracts_latest_broadcast_url() {
        let dir = tempdir().expect("create tempdir");
        let log_path = dir.path().join("console.log");
        let log_contents = "\
[Client] Connected to Deadlock\n\
[HLTV Broadcast] Connecting to http://dist1-ord1.steamcontent.com/tv/111111_100/sync\n\
[Client] Disconnected\n\
[HLTV Broadcast] Connecting to 'http://dist2-iad1.steamcontent.com/tv/222222_999/12/full'.\n\
[Client] Spectating...\n";
        fs::write(&log_path, log_contents).expect("write synthetic console.log");

        assert_eq!(
            discover_broadcast_from_console_log(&log_path).as_deref(),
            Some("http://dist2-iad1.steamcontent.com/tv/222222_999")
        );

        // When API returns 500, discovery falls back cleanly to console.log.
        let server_500 = MockHttpServer::start(|_, _| (500, "text/plain", b"err".to_vec()));
        let cfg = LiveDiscoveryConfig::with_api_base_url(server_500.base_url())
            .with_console_log_path(&log_path);
        let found = discover_live_broadcast(&sample_roster(), &cfg)
            .expect("must fall back to console.log on API failure");
        assert_eq!(found.origin, DiscoveryOrigin::ConsoleLog);
        assert_eq!(found.match_id, None);
        assert_eq!(
            found.broadcast_url,
            "http://dist2-iad1.steamcontent.com/tv/222222_999"
        );
    }

    #[test]
    fn rolling_ring_buffer_evicts_old_events_and_serves_window_queries() {
        let mut buf = RollingEventBuffer::new(30.0);

        // Insert events spanning t = 0.0..=60.0s (one per second).
        for sec in 0..=60 {
            let inserted = buf.push(HeroDamageEvent {
                game_time_sec: sec as f32,
                victim_hero_id: (sec % 12) + 1,
                damage_total: 25.0,
            });
            assert!(inserted);
        }

        // Duplicate event at t = 55.0s must be suppressed.
        assert!(!buf.push(HeroDamageEvent {
            game_time_sec: 55.0,
            victim_hero_id: (55 % 12) + 1,
            damage_total: 25.0,
        }));

        // Out-of-order event inside retention window (55.5s) is accepted in sorted order.
        assert!(buf.push(HeroDamageEvent {
            game_time_sec: 55.5,
            victim_hero_id: 7,
            damage_total: 40.0,
        }));

        // Already-expired event (t = 10.0s < 60.0 - 30.0) is rejected.
        assert!(!buf.push(HeroDamageEvent {
            game_time_sec: 10.0,
            victim_hero_id: 1,
            damage_total: 10.0,
        }));

        // Only t = 30.0..=60.0 (31 events) + 55.5s = 32 events retained; 0..=29 evicted.
        assert_eq!(buf.evicted_count(), 30);
        assert_eq!(buf.len(), 32);
        assert_eq!(buf.latest_game_time_sec(), Some(60.0));

        // Expired window returns empty.
        assert!(buf.events_in_window(5.0, 20.0).is_empty());

        // Half-open window (54.0, 56.0] returns t = 55.0, 55.5, 56.0 in ascending order.
        let window = buf.events_in_window(54.0, 56.0);
        let times: Vec<f32> = window.iter().map(|e| e.game_time_sec).collect();
        assert_eq!(times, vec![55.0, 55.5, 56.0]);
    }

    #[test]
    fn live_adapter_recovers_from_transient_503_and_ends_cleanly_on_dem_stop() {
        let sync_attempts = Arc::new(AtomicUsize::new(0));
        let sync_attempts_clone = Arc::clone(&sync_attempts);

        let sync_json = r#"{
            "tick": 192,
            "endtick": 384,
            "maxtick": 384,
            "rtdelay": 3.0,
            "rcvage": 0.5,
            "fragment": 1,
            "signup_fragment": 0,
            "tps": 64,
            "keyframe_interval": 3,
            "map": "dl_midtown",
            "protocol": 2
        }"#;
        let stop_frame = encode_broadcast_cmd(EDemoCommands::DemStop, 192, &[]);

        let server = MockHttpServer::start(move |path, _| match path {
            "/tv/42_99/sync" => {
                let attempt = sync_attempts_clone.fetch_add(1, Ordering::AcqRel);
                if attempt < 2 {
                    (503, "text/plain", b"temporarily unavailable".to_vec())
                } else {
                    (200, "application/json", sync_json.as_bytes().to_vec())
                }
            }
            "/tv/42_99/0/start" | "/tv/42_99/1/full" => {
                (200, "application/octet-stream", stop_frame.clone())
            }
            _ => (404, "text/plain", Vec::new()),
        });

        let mut cfg = LiveSourceConfig::new(format!("{}/tv/42_99", server.base_url()), 1.0);
        cfg.match_id = Some(42);
        cfg.reconnect_initial_delay = Duration::from_millis(10);
        cfg.reconnect_max_delay = Duration::from_millis(50);

        let mut adapter = LiveSourceTvAdapter::connect(cfg).expect("connect live adapter");

        // Wait for worker to recover from transient 503s and terminate cleanly on DemStop.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while adapter.status() != SourceStatus::Ended && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }

        assert_eq!(adapter.status(), SourceStatus::Ended);
        assert!(
            sync_attempts.load(Ordering::Acquire) >= 3,
            "expected at least 2 transient 503 retries before succeeding"
        );
        assert_eq!(adapter.metadata().kind, SourceKind::LiveSourceTv);
        assert_eq!(adapter.metadata().label, "live match 42");

        // Every outbound request issued by BroadcastHttp must also be GET with empty body.
        for req in server.recorded_requests() {
            assert_eq!(req.method, "GET");
            assert_eq!(req.body_len, 0);
        }

        adapter.shutdown();
        assert_eq!(adapter.status(), SourceStatus::Ended);
    }

    #[test]
    fn live_adapter_shutdown_cancels_cleanly_without_hanging() {
        // Server continuously returns 503 so the worker sits in reconnect backoff.
        let server = MockHttpServer::start(|_, _| (503, "text/plain", b"retry later".to_vec()));

        let mut cfg = LiveSourceConfig::new(format!("{}/tv/99_1", server.base_url()), 1.0);
        cfg.reconnect_initial_delay = Duration::from_secs(10);
        cfg.reconnect_max_delay = Duration::from_secs(10);

        let mut adapter = LiveSourceTvAdapter::connect(cfg).expect("connect live adapter");
        thread::sleep(Duration::from_millis(50));

        let started = std::time::Instant::now();
        adapter.shutdown();
        let elapsed = started.elapsed();

        assert_eq!(adapter.status(), SourceStatus::Ended);
        assert!(
            elapsed < Duration::from_secs(2),
            "shutdown must cancel backoff immediately, took {elapsed:?}"
        );
        assert!(adapter.events_in_window(0.0, 100.0).is_empty());
    }

    #[test]
    fn live_adapter_immediate_shutdown_has_no_lost_wakeup_race() {
        // Server intentionally delays response to simulate a slow/hanging HTTP endpoint.
        let server = MockHttpServer::start(|_, _| {
            thread::sleep(Duration::from_millis(400));
            (503, "text/plain", b"slow".to_vec())
        });

        let mut cfg = LiveSourceConfig::new(format!("{}/tv/77_1", server.base_url()), 1.0);
        cfg.request_timeout = Duration::from_secs(10);
        cfg.reconnect_initial_delay = Duration::from_secs(10);

        let mut adapter = LiveSourceTvAdapter::connect(cfg).expect("connect live adapter");
        // Zero sleep before shutdown — level-triggered watch channel must cancel immediately
        // even if shutdown() arrives before the worker thread starts polling select!.
        let started = std::time::Instant::now();
        adapter.shutdown();
        let elapsed = started.elapsed();

        assert_eq!(adapter.status(), SourceStatus::Ended);
        assert!(
            elapsed < Duration::from_millis(500),
            "immediate shutdown must not stall on lost wakeup, took {elapsed:?}"
        );
    }
}
