//! **Match Source** seam and concrete replay/broadcast adapters.
//!
//! This module defines the [`MatchSource`] trait separating match-data ingestion
//! (offline `.dem` replay files and future live SourceTV streams) from the pure
//! [`crate::engine::HighlightEngine`] state machine and the localhost
//! [`crate::bridge::BridgeServer`].

pub mod live;
pub mod replay;

use std::path::PathBuf;

use crate::damage;
use crate::engine::HeroDamageEvent;

pub use live::{
    DEADLOCK_STEAM_APP_ID, DEFAULT_DEADLOCK_API_BASE_URL, DEFAULT_RING_BUFFER_RETENTION_SEC,
    DiscoveredBroadcast, DiscoveryOrigin, LiveDiscoveryConfig, LiveSourceConfig, LiveSourceError,
    LiveSourceTvAdapter, RollingEventBuffer, discover_broadcast_from_console_log,
    discover_live_broadcast, discover_live_broadcast_async, extract_latest_broadcast_url_from_log,
    normalize_broadcast_url, resolve_console_log_path,
};
pub use replay::{
    DEFAULT_REPLAY_ROSTER_SIZE, ReplayCandidate, ReplayFileAdapter, find_matching_replay,
    resolve_replays_dir, rosters_match,
};

/// Origin kind of a concrete [`MatchSource`] adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// Local `.dem` replay file (100% offline).
    Replay,
    /// Live SourceTV broadcast stream (implemented in `HDI-009`).
    LiveSourceTv,
}

/// Lifecycle status of a [`MatchSource`] adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// Indexed or connected and ready to serve window queries.
    Ready,
    /// Actively streaming live fragments into a rolling buffer.
    Streaming,
    /// Cleanly ended or shut down.
    Ended,
    /// Non-fatal or terminal source error with a human-readable diagnostic message.
    Error(String),
}

/// Descriptive metadata exposed by a [`MatchSource`] for logging and status displays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMetadata {
    /// Replay vs. live SourceTV origin.
    pub kind: SourceKind,
    /// Concise human-readable label (for example replay filename or match identifier).
    pub label: String,
    /// Local filesystem path when backed by a `.dem` file.
    pub path: Option<PathBuf>,
    /// Discovered `(hero_id, team)` roster pairs sorted deterministically by `hero_id`.
    pub roster: Vec<(u32, u8)>,
    /// Total qualifying **Hero Damage** events indexed or decoded so far.
    pub total_events: usize,
}

/// Unified seam between match ingestion adapters and the **Highlight Engine**.
///
/// Implementations hide replay indexing, SourceTV streaming, and `haste`
/// internals behind pure time-window queries over canonical [`HeroDamageEvent`]s.
pub trait MatchSource: Send {
    /// Returns all qualifying **Hero Damage** events in the half-open match-time
    /// window `(start_time_sec, end_time_sec]`, ordered by ascending `game_time_sec`.
    ///
    /// Returns an empty vector when `end_time_sec <= start_time_sec`, either bound
    /// is non-finite, or the source has been shut down.
    fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent>;

    /// Returns the current lifecycle status of this source.
    fn status(&self) -> SourceStatus;

    /// Returns descriptive metadata for logging and status UIs.
    fn metadata(&self) -> SourceMetadata;

    /// Cleanly releases any background resources held by this source.
    ///
    /// Safe to call multiple times.
    fn shutdown(&mut self);
}

/// Converts a decoded `damage::HeroDamageEvent` into the canonical `engine::HeroDamageEvent`
/// across the **Match Source** seam without coupling `engine` to `damage`.
#[inline]
pub(crate) const fn from_decoded_event(event: damage::HeroDamageEvent) -> HeroDamageEvent {
    HeroDamageEvent {
        game_time_sec: event.game_time_sec,
        victim_hero_id: event.victim_hero_id,
        damage_total: event.damage_total,
    }
}
