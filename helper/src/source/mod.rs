//! Match source trait and replay/broadcast adapters.
//!
//! Separates match-data ingestion (local `.dem` replays and live SourceTV
//! streams) from [`crate::engine::HighlightEngine`] and [`crate::bridge::BridgeServer`].

pub mod live;
pub mod replay;

use std::path::PathBuf;

use crate::engine::HeroDamageEvent;

pub use live::{
    DEADLOCK_STEAM_APP_ID, DEFAULT_DEADLOCK_API_BASE_URL, DEFAULT_RING_BUFFER_RETENTION_SEC,
    DiscoveredBroadcast, DiscoveryOrigin, LiveDiscoveryConfig, LiveSourceConfig, LiveSourceError,
    LiveSourceTvAdapter, RollingEventBuffer, advance_streaming_cursor,
    discover_broadcast_from_console_log, discover_live_broadcast, discover_live_broadcast_async,
    extract_latest_broadcast_url_from_log, normalize_broadcast_url, resolve_console_log_path,
};
pub use replay::{
    DEFAULT_REPLAY_ROSTER_SIZE, ReplayCandidate, ReplayFileAdapter, find_matching_replay,
    resolve_replays_dir, rosters_match,
};

/// Origin kind of a [`MatchSource`] adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// Local `.dem` replay file.
    Replay,
    /// Live SourceTV broadcast stream.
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
    /// Total qualifying hero damage events indexed or decoded so far.
    pub total_events: usize,
}

/// Match ingestion interface consumed by the orchestrator.
///
/// Implementations hide replay indexing, SourceTV streaming, and `haste`
/// internals behind time-window queries over [`HeroDamageEvent`]s.
pub trait MatchSource: Send {
    /// Returns qualifying hero damage events in `(start_time_sec, end_time_sec]`,
    /// ordered by ascending `game_time_sec`.
    ///
    /// Returns an empty vector when `end_time_sec <= start_time_sec`, either bound
    /// is non-finite, or the source has been shut down.
    fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent>;

    /// Returns the next query cursor after draining `events` for `(start_sec, end_sec]`.
    ///
    /// Replay sources advance straight to `end_sec`; streaming sources override this
    /// to avoid skipping late-arriving CDN fragments.
    fn advance_cursor(
        &self,
        window: (f32, f32),
        prev_cursor: Option<f32>,
        events: &[HeroDamageEvent],
    ) -> f32 {
        let _ = (prev_cursor, events);
        window.1
    }

    /// Returns the current lifecycle status of this source.
    fn status(&self) -> SourceStatus;

    /// Returns descriptive metadata for logging and status displays.
    fn metadata(&self) -> SourceMetadata;

    /// Releases any background resources held by this source. Safe to call repeatedly.
    fn shutdown(&mut self);
}
