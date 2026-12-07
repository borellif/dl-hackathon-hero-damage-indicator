//! Pure, unit-testable unified `auto` mode orchestrator and status state machine.
//!
//! Decouples session lifecycle, match-source switching, and human-readable status
//! transitions from GUI rendering and background I/O so the entire state machine
//! is deterministically testable without a display server or network access.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use crate::bridge::{BridgeState, HighlightSettings};
use crate::config::Config;
use crate::engine::{HeartbeatSnapshot, HighlightEngine, SLOT_COUNT};
use crate::heroes::HeroResolver;
use crate::source::{MatchSource, SourceKind};

/// Clear active highlights (and in `auto` mode detach the active match source) if no
/// Panorama `/heartbeat` arrives for this duration.
pub const HEARTBEAT_STALE_MS: u64 = 2_500;

/// Cooldown between repeated `auto` discovery scans for the same unmatched roster.
pub const AUTO_SCAN_RETRY_MS: u64 = 5_000;

/// Small lookback epsilon (1 ms) on the first query after attach or seek so
/// events landing at exact `curr_sec` (including `0.0`) are captured by `(start, end]`.
pub const INITIAL_WINDOW_EPSILON_SEC: f32 = 0.001;

/// Minimum resolved Hero IDs required in a full 12-slot match before triggering
/// an `auto` match-discovery scan.
pub const MIN_FULL_ROSTER_RESOLVED: usize = 8;

/// High-level launch mode derived from [`Config`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchMode {
    /// Automatically detects live SourceTV matches or local `replays/*.dem` from `/heartbeat`.
    Auto,
    /// Explicitly pinned to a local `.dem` replay file (100% offline; never triggers live discovery).
    ExplicitReplay(PathBuf),
    /// Explicitly pinned to a SourceTV broadcast URL (`--broadcast`).
    ExplicitBroadcast(String),
}

impl LaunchMode {
    /// Derives the launch mode from [`Config`].
    ///
    /// Explicit `--replay` / positional `<FILE.dem>` always takes precedence and
    /// guarantees 100% offline operation.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        if let Some(ref replay) = config.replay {
            Self::ExplicitReplay(replay.clone())
        } else if let Some(ref broadcast) = config.broadcast {
            Self::ExplicitBroadcast(broadcast.clone())
        } else {
            Self::Auto
        }
    }

    /// Concise mode badge shown in the status window and startup logs.
    #[must_use]
    pub const fn badge_label(&self) -> &'static str {
        match self {
            Self::Auto => "Auto Mode",
            Self::ExplicitReplay(_) => "Offline Replay",
            Self::ExplicitBroadcast(_) => "Live Broadcast",
        }
    }
}

/// Visual severity tone used by status renderers (GUI indicator dot / CLI logging).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    /// Waiting for Deadlock or actively locating/indexing a match.
    Pending,
    /// Actively synced to a live match or loaded local replay.
    Active,
    /// Actionable non-fatal or startup error.
    Error,
}

/// Canonical status state displayed by both the Windows status window and headless CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperStatus {
    /// Local bridge is listening and waiting for a Deadlock **Spectator** `/heartbeat`.
    WaitingForDeadlock,
    /// Heartbeat received; locating a matching live SourceTV stream or local replay.
    DiscoveringMatch,
    /// Streaming a live SourceTV broadcast.
    WatchingLive {
        match_id: Option<u64>,
        label: String,
    },
    /// Indexing a matched or explicitly provided local `.dem` replay (100% offline).
    IndexingReplay { filename: String },
    /// Local `.dem` replay is indexed and ready (100% offline).
    LoadedReplay { filename: String },
    /// Actionable human-readable error or temporary discovery miss.
    Error { message: String },
}

impl HelperStatus {
    /// Primary human-readable status line shown to **Casters** and **Spectators**.
    #[must_use]
    pub fn headline(&self) -> String {
        match self {
            Self::WaitingForDeadlock => "Waiting for Deadlock...".to_string(),
            Self::DiscoveringMatch => "Connected to Deadlock — locating match...".to_string(),
            Self::WatchingLive { .. } => "Watching live match".to_string(),
            Self::IndexingReplay { .. } => "Indexing local replay (100% offline)...".to_string(),
            Self::LoadedReplay { .. } => "Loaded replay (100% offline)".to_string(),
            Self::Error { message } => message.clone(),
        }
    }

    /// Optional secondary detail line (active match ID, replay filename, or guidance).
    #[must_use]
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::WaitingForDeadlock => {
                Some("Open Deadlock and spectate a live match or replay.".to_string())
            }
            Self::DiscoveringMatch => {
                Some("Checking local replays and live SourceTV...".to_string())
            }
            Self::WatchingLive {
                match_id: Some(id), ..
            } => Some(format!("Match #{id}")),
            Self::WatchingLive {
                match_id: None,
                label,
            } => Some(label.clone()),
            Self::IndexingReplay { filename } | Self::LoadedReplay { filename } => {
                Some(filename.clone())
            }
            Self::Error { .. } => None,
        }
    }

    /// Visual tone corresponding to this state.
    #[must_use]
    pub const fn tone(&self) -> StatusTone {
        match self {
            Self::WaitingForDeadlock | Self::DiscoveringMatch | Self::IndexingReplay { .. } => {
                StatusTone::Pending
            }
            Self::WatchingLive { .. } | Self::LoadedReplay { .. } => StatusTone::Active,
            Self::Error { .. } => StatusTone::Error,
        }
    }
}

/// Complete immutable snapshot rendered by the Windows status window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusSnapshot {
    pub status: HelperStatus,
    pub bridge_endpoint: String,
    pub bridge_active: bool,
    pub mode_label: String,
}

impl StatusSnapshot {
    /// Builds the initial `WaitingForDeadlock` snapshot for an active localhost bridge.
    #[must_use]
    pub fn waiting(port: u16, mode: &LaunchMode) -> Self {
        Self {
            status: HelperStatus::WaitingForDeadlock,
            bridge_endpoint: format!("127.0.0.1:{port}"),
            bridge_active: true,
            mode_label: mode.badge_label().to_string(),
        }
    }

    /// Builds a clear, non-panicking error snapshot when binding `127.0.0.1:<port>` fails.
    #[must_use]
    pub fn bind_error(port: u16, err: &io::Error, mode: &LaunchMode) -> Self {
        let message = if err.kind() == io::ErrorKind::AddrInUse {
            format!("Port {port} is already in use — close any other hdi-helper window and retry.")
        } else {
            format!("Could not start local bridge on 127.0.0.1:{port}: {err}")
        };
        Self {
            status: HelperStatus::Error { message },
            bridge_endpoint: format!("127.0.0.1:{port}"),
            bridge_active: false,
            mode_label: mode.badge_label().to_string(),
        }
    }

    /// Human-readable localhost bridge indicator line.
    #[must_use]
    pub fn bridge_line(&self) -> String {
        if self.bridge_active {
            format!("Local bridge active on {}", self.bridge_endpoint)
        } else {
            format!("Local bridge inactive ({})", self.bridge_endpoint)
        }
    }
}

/// Canonical, orientation- and slot-order-invariant signature of a match roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterSignature {
    teams: (BTreeSet<u32>, BTreeSet<u32>),
}

impl RosterSignature {
    /// Computes a canonical roster signature from a 12-slot Hero ID array.
    #[must_use]
    pub fn from_heartbeat_roster(roster: &[Option<u32>; SLOT_COUNT]) -> Option<Self> {
        let mut left = BTreeSet::new();
        let mut right = BTreeSet::new();
        for &id in &roster[..SLOT_COUNT / 2] {
            if let Some(hero_id) = id {
                left.insert(hero_id);
            }
        }
        for &id in &roster[SLOT_COUNT / 2..] {
            if let Some(hero_id) = id {
                right.insert(hero_id);
            }
        }
        if left.is_empty() && right.is_empty() {
            return None;
        }
        let teams = if left <= right {
            (left, right)
        } else {
            (right, left)
        };
        Some(Self { teams })
    }
}

/// Returns `true` when enough Hero IDs in a `/heartbeat` roster are resolved to run
/// `auto` match discovery.
#[must_use]
pub fn roster_ready_for_auto_scan(
    roster: &[Option<u32>; SLOT_COUNT],
    slots_reported: usize,
) -> bool {
    let resolved_count = roster.iter().filter(|slot| slot.is_some()).count();
    resolved_count >= MIN_FULL_ROSTER_RESOLVED
        || (slots_reported >= 2 && resolved_count == slots_reported)
}

/// Extracts a concise display filename from a `.dem` path.
#[must_use]
pub fn replay_display_filename(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map_or_else(|| path.display().to_string(), str::to_string)
}

/// Per-tick result from [`SyncSession::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepOutcome {
    pub active_mask: u16,
    pub heartbeat_received: bool,
    pub seek_detected: bool,
    pub heartbeat_went_stale: bool,
    pub stale_detached_source: bool,
    pub clock_raw: Option<String>,
    pub slots_reported: usize,
    pub latest_roster: Option<[Option<u32>; SLOT_COUNT]>,
    pub settings_updated: Option<HighlightSettings>,
}

/// Coordinates [`HeroResolver`], [`HighlightEngine`], and an active [`MatchSource`]
/// against shared [`BridgeState`] using caller-provided monotonic `wall_time_ms`.
pub struct SyncSession {
    engine: HighlightEngine,
    resolver: HeroResolver,
    source: Option<Box<dyn MatchSource>>,
    detach_source_on_stale: bool,
    last_heartbeat_count: u64,
    last_settings_version: u64,
    last_heartbeat_wall_ms: Option<u64>,
    last_queried_sec: Option<f32>,
    stale_cleared: bool,
}

impl SyncSession {
    /// Creates a new [`SyncSession`].
    ///
    /// In `auto` mode (`detach_source_on_stale = true`), leaving a match tears down
    /// the active source cleanly so the next match or replay can be discovered.
    /// In explicit `--replay` or `--broadcast` mode (`detach_source_on_stale = false`),
    /// active highlights clear on stale heartbeat while keeping the pinned source ready.
    #[must_use]
    pub fn new(
        config: &Config,
        resolver: HeroResolver,
        source: Option<Box<dyn MatchSource>>,
        detach_source_on_stale: bool,
    ) -> Self {
        Self {
            engine: HighlightEngine::new(config),
            resolver,
            source,
            detach_source_on_stale,
            last_heartbeat_count: 0,
            last_settings_version: 0,
            last_heartbeat_wall_ms: None,
            last_queried_sec: None,
            stale_cleared: false,
        }
    }

    /// Returns the active highlight hold duration currently configured on [`HighlightEngine`].
    #[must_use]
    pub const fn engine_hold_ms(&self) -> u64 {
        self.engine.hold_ms()
    }

    /// Returns the active minimum **Hero Damage** threshold currently configured on [`HighlightEngine`].
    #[must_use]
    pub const fn engine_min_damage(&self) -> f32 {
        self.engine.min_damage()
    }

    /// Replaces any active [`MatchSource`], cleanly shutting down the previous one.
    pub fn attach_source(&mut self, source: Box<dyn MatchSource>) {
        self.detach_source();
        self.source = Some(source);
    }

    /// Cleanly shuts down any active [`MatchSource`] and resets highlight state.
    pub fn detach_source(&mut self) {
        if let Some(mut old) = self.source.take() {
            old.shutdown();
        }
        self.engine.clear();
        self.last_queried_sec = None;
    }

    /// Returns `true` if a [`MatchSource`] is currently attached.
    #[must_use]
    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// Advances the highlight pipeline by one tick at monotonic `wall_time_ms`.
    pub fn step(&mut self, bridge_state: &BridgeState, wall_time_ms: u64) -> StepOutcome {
        let mut heartbeat_received = false;
        let mut seek_detected = false;
        let mut clock_raw = None;
        let mut slots_reported = 0usize;
        let mut latest_roster = None;
        let mut settings_updated = None;

        let settings_ver = bridge_state.settings_version();
        if settings_ver != self.last_settings_version {
            self.last_settings_version = settings_ver;
            let next_settings = bridge_state.settings();
            self.engine.set_hold_ms(next_settings.hold_ms);
            self.engine.set_min_damage(next_settings.min_damage as f32);
            settings_updated = Some(next_settings);
        }

        let hb_count = bridge_state.heartbeat_count();
        if hb_count != self.last_heartbeat_count {
            self.last_heartbeat_count = hb_count;
            if let Some(hb) = bridge_state.latest_heartbeat() {
                heartbeat_received = true;
                self.last_heartbeat_wall_ms = Some(wall_time_ms);
                self.stale_cleared = false;
                slots_reported = hb.slots;
                clock_raw = Some(hb.clock_raw);

                let name_refs: Vec<&str> = hb.heroes.iter().map(String::as_str).collect();
                let roster_hero_ids = self.resolver.resolve_roster(&name_refs);
                latest_roster = Some(roster_hero_ids);

                let outcome = self.engine.apply_heartbeat(HeartbeatSnapshot {
                    clock_sec: hb.clock_sec,
                    wall_time_ms,
                    roster_hero_ids,
                    dead_mask: hb.dead_mask,
                });
                seek_detected = outcome.seek_detected;

                if seek_detected || hb.clock_sec.is_none_or(|sec| !sec.is_finite() || sec < 0.0) {
                    self.last_queried_sec = None;
                }
            }
        }

        if let Some(last_hb_ms) = self.last_heartbeat_wall_ms
            && wall_time_ms.saturating_sub(last_hb_ms) >= HEARTBEAT_STALE_MS
        {
            let mut heartbeat_went_stale = false;
            let mut stale_detached_source = false;
            if !self.stale_cleared {
                heartbeat_went_stale = true;
                if self.detach_source_on_stale && self.source.is_some() {
                    self.detach_source();
                    stale_detached_source = true;
                } else {
                    self.engine.clear();
                    self.last_queried_sec = None;
                }
                self.stale_cleared = true;
            }
            bridge_state.set_active_mask(0);
            return StepOutcome {
                active_mask: 0,
                heartbeat_received,
                seek_detected,
                heartbeat_went_stale,
                stale_detached_source,
                clock_raw,
                slots_reported,
                latest_roster,
                settings_updated,
            };
        }

        if let Some(source) = self.source.as_deref()
            && let Some(curr_sec) = self.engine.effective_game_time_sec(wall_time_ms)
        {
            let is_live = source.metadata().kind == SourceKind::LiveSourceTv;

            let window = match self.last_queried_sec {
                None => Some((curr_sec - INITIAL_WINDOW_EPSILON_SEC, curr_sec)),
                Some(prev_sec) if curr_sec > prev_sec => Some((prev_sec, curr_sec)),
                Some(_) => None,
            };

            if let Some((start_sec, end_sec)) = window {
                let events = source.events_in_window(start_sec, end_sec);
                self.engine.ingest_events(&events);
                if is_live {
                    // For live SourceTV, only advance last_queried_sec to the newest event
                    // actually drained so 3s CDN fragments arriving slightly behind curr_sec
                    // are never skipped.
                    if let Some(max_event_sec) =
                        events.iter().map(|e| e.game_time_sec).reduce(f32::max)
                    {
                        self.last_queried_sec = Some(
                            self.last_queried_sec
                                .map_or(max_event_sec, |prev| prev.max(max_event_sec)),
                        );
                    } else if self.last_queried_sec.is_none() {
                        self.last_queried_sec = Some(start_sec);
                    }
                } else {
                    self.last_queried_sec = Some(end_sec);
                }
            }
        }

        let active_mask = self.engine.evaluate_mask(wall_time_ms);
        bridge_state.set_active_mask(active_mask);

        StepOutcome {
            active_mask,
            heartbeat_received,
            seek_detected,
            heartbeat_went_stale: false,
            stale_detached_source: false,
            clock_raw,
            slots_reported,
            latest_roster,
            settings_updated,
        }
    }
}

impl Drop for SyncSession {
    fn drop(&mut self) {
        self.detach_source();
    }
}

/// Non-blocking work item emitted by [`SessionOrchestrator`] for execution off the
/// main 40 Hz sync loop (so neither the HTTP bridge nor the status window ever blocks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrchestratorCommand {
    /// Scan local `replays/*.dem` (newest-first) and live SourceTV discovery for `roster`.
    DiscoverAuto {
        generation: u64,
        roster: [Option<u32>; SLOT_COUNT],
        signature: RosterSignature,
    },
    /// Index an explicit local `.dem` replay (100% offline; zero outbound network calls).
    IndexReplay { generation: u64, path: PathBuf },
    /// Connect directly to an explicit SourceTV broadcast URL (`--broadcast`).
    ConnectBroadcast { generation: u64, url: String },
}

/// Progress or completion message produced by the background source worker.
pub enum SourceJobResult {
    /// Background `auto` scan matched a local `.dem` and is now indexing it offline.
    IndexingReplay { generation: u64, filename: String },
    /// A local `.dem` replay was indexed and is ready for window queries.
    LoadedReplay {
        generation: u64,
        signature: Option<RosterSignature>,
        filename: String,
        source: Box<dyn MatchSource>,
        summary: String,
    },
    /// A live SourceTV broadcast was discovered/connected and is streaming.
    WatchingLive {
        generation: u64,
        signature: Option<RosterSignature>,
        match_id: Option<u64>,
        label: String,
        source: Box<dyn MatchSource>,
        summary: String,
    },
    /// Neither a local replay nor a live SourceTV broadcast matched the current roster yet.
    NotFound {
        generation: u64,
        signature: RosterSignature,
    },
    /// Indexing or connection failed with an actionable user-facing message.
    Error {
        generation: u64,
        signature: Option<RosterSignature>,
        message: String,
    },
}

impl SourceJobResult {
    const fn generation(&self) -> u64 {
        match self {
            Self::IndexingReplay { generation, .. }
            | Self::LoadedReplay { generation, .. }
            | Self::WatchingLive { generation, .. }
            | Self::NotFound { generation, .. }
            | Self::Error { generation, .. } => *generation,
        }
    }

    fn shutdown_source(self) {
        match self {
            Self::LoadedReplay { mut source, .. } | Self::WatchingLive { mut source, .. } => {
                source.shutdown();
            }
            Self::IndexingReplay { .. } | Self::NotFound { .. } | Self::Error { .. } => {}
        }
    }
}

/// Outcome of a single [`SessionOrchestrator::step`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestratorStep {
    pub step: StepOutcome,
    pub command: Option<OrchestratorCommand>,
    pub status_changed: bool,
    pub log_lines: Vec<String>,
}

/// Outcome of [`SessionOrchestrator::apply_job_result`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobApplyOutcome {
    pub stale_ignored: bool,
    pub status_changed: bool,
    pub log_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingJob {
    generation: u64,
    signature: Option<RosterSignature>,
}

/// Pure unified session orchestrator driving [`SyncSession`], [`HelperStatus`], and
/// background discovery/indexing commands.
pub struct SessionOrchestrator {
    mode: LaunchMode,
    session: SyncSession,
    status: StatusSnapshot,
    generation: u64,
    active_signature: Option<RosterSignature>,
    pending_job: Option<PendingJob>,
    last_failed_scan: Option<(RosterSignature, u64)>,
    connected_logged: bool,
}

impl SessionOrchestrator {
    /// Creates a new [`SessionOrchestrator`] starting in [`HelperStatus::WaitingForDeadlock`]
    /// with the bound localhost bridge port displayed.
    #[must_use]
    pub fn new(config: &Config, bound_port: u16, resolver: HeroResolver) -> Self {
        let mode = LaunchMode::from_config(config);
        let detach_on_stale = matches!(mode, LaunchMode::Auto);
        let session = SyncSession::new(config, resolver, None, detach_on_stale);
        let status = StatusSnapshot::waiting(bound_port, &mode);
        Self {
            mode,
            session,
            status,
            generation: 0,
            active_signature: None,
            pending_job: None,
            last_failed_scan: None,
            connected_logged: false,
        }
    }

    /// Returns the active [`LaunchMode`].
    #[must_use]
    pub const fn mode(&self) -> &LaunchMode {
        &self.mode
    }

    /// Returns the current [`StatusSnapshot`].
    #[must_use]
    pub const fn status_snapshot(&self) -> &StatusSnapshot {
        &self.status
    }

    /// Returns `true` if a [`MatchSource`] is currently attached.
    #[must_use]
    pub fn has_active_source(&self) -> bool {
        self.session.has_source()
    }

    /// Emits any startup background command required by explicit `--replay` or `--broadcast` mode.
    ///
    /// In `auto` mode, returns `None` and remains in [`HelperStatus::WaitingForDeadlock`] until
    /// a Panorama `/heartbeat` arrives.
    pub fn start(&mut self) -> Option<OrchestratorCommand> {
        match self.mode.clone() {
            LaunchMode::Auto => None,
            LaunchMode::ExplicitReplay(path) => {
                let generation = self.bump_generation();
                let filename = replay_display_filename(&path);
                self.pending_job = Some(PendingJob {
                    generation,
                    signature: None,
                });
                self.set_status(HelperStatus::IndexingReplay { filename });
                Some(OrchestratorCommand::IndexReplay { generation, path })
            }
            LaunchMode::ExplicitBroadcast(url) => {
                let generation = self.bump_generation();
                self.pending_job = Some(PendingJob {
                    generation,
                    signature: None,
                });
                self.set_status(HelperStatus::DiscoveringMatch);
                Some(OrchestratorCommand::ConnectBroadcast { generation, url })
            }
        }
    }

    /// Advances the orchestrator by one tick at monotonic `wall_time_ms`.
    pub fn step(&mut self, bridge_state: &BridgeState, wall_time_ms: u64) -> OrchestratorStep {
        let step = self.session.step(bridge_state, wall_time_ms);
        let mut command = None;
        let mut status_changed = false;
        let mut log_lines = Vec::new();

        if let Some(ref updated) = step.settings_updated {
            log_lines.push(format!(
                "Updated in-game Spectator settings: color={}, alpha={}%, hold_ms={}, fade_ms={}, shape={}, min_damage={}HP",
                updated.color,
                updated.alpha,
                updated.hold_ms,
                updated.fade_ms,
                updated.shape.as_str(),
                updated.min_damage
            ));
        }

        if step.heartbeat_went_stale {
            self.connected_logged = false;
            if matches!(self.mode, LaunchMode::Auto) {
                let had_match_state = step.stale_detached_source
                    || self.active_signature.is_some()
                    || self.pending_job.is_some()
                    || !matches!(self.status.status, HelperStatus::WaitingForDeadlock);
                if had_match_state {
                    self.active_signature = None;
                    self.last_failed_scan = None;
                    self.pending_job = None;
                    self.bump_generation();
                    status_changed |= self.set_status(HelperStatus::WaitingForDeadlock);
                    log_lines.push(
                        "Spectator heartbeat stopped; returned to Waiting for Deadlock."
                            .to_string(),
                    );
                }
            }
        }

        if step.heartbeat_received {
            if !self.connected_logged {
                self.connected_logged = true;
                let clock_display = step.clock_raw.as_deref().unwrap_or("<none>");
                log_lines.push(format!(
                    "Connected to Deadlock Spectator (#GameTime={clock_display}, {} slots)",
                    step.slots_reported
                ));
            }
            if step.seek_detected {
                let clock_display = step.clock_raw.as_deref().unwrap_or("<none>");
                log_lines.push(format!(
                    "Replay seek detected -> #GameTime={clock_display}; highlights cleared."
                ));
            }
        }

        if matches!(self.mode, LaunchMode::Auto)
            && let Some(roster) = step.latest_roster
            && roster_ready_for_auto_scan(&roster, step.slots_reported)
            && let Some(sig) = RosterSignature::from_heartbeat_roster(&roster)
            && self.active_signature.as_ref() != Some(&sig)
        {
            let already_pending_same = self
                .pending_job
                .as_ref()
                .is_some_and(|job| job.signature.as_ref() == Some(&sig));

            let retry_ready = match &self.last_failed_scan {
                Some((failed_sig, failed_ms)) if failed_sig == &sig => {
                    wall_time_ms.saturating_sub(*failed_ms) >= AUTO_SCAN_RETRY_MS
                }
                _ => true,
            };

            if !already_pending_same && retry_ready {
                if self.active_signature.is_some() || self.session.has_source() {
                    log_lines.push(
                        "Spectated roster changed; detaching previous match source.".to_string(),
                    );
                    self.session.detach_source();
                    bridge_state.set_active_mask(0);
                    self.active_signature = None;
                }

                let generation = self.bump_generation();
                self.pending_job = Some(PendingJob {
                    generation,
                    signature: Some(sig.clone()),
                });
                status_changed |= self.set_status(HelperStatus::DiscoveringMatch);
                command = Some(OrchestratorCommand::DiscoverAuto {
                    generation,
                    roster,
                    signature: sig,
                });
            }
        }

        OrchestratorStep {
            step,
            command,
            status_changed,
            log_lines,
        }
    }

    /// Applies a progress or completion result from the background worker.
    pub fn apply_job_result(
        &mut self,
        result: SourceJobResult,
        bridge_state: &BridgeState,
        wall_time_ms: u64,
    ) -> JobApplyOutcome {
        if result.generation() != self.generation {
            result.shutdown_source();
            return JobApplyOutcome {
                stale_ignored: true,
                status_changed: false,
                log_lines: Vec::new(),
            };
        }

        let mut status_changed = false;
        let mut log_lines = Vec::new();

        match result {
            SourceJobResult::IndexingReplay { filename, .. } => {
                status_changed |= self.set_status(HelperStatus::IndexingReplay {
                    filename: filename.clone(),
                });
                log_lines.push(format!(
                    "Indexing local replay '{filename}' (100% offline)..."
                ));
            }
            SourceJobResult::LoadedReplay {
                signature,
                filename,
                source,
                summary,
                ..
            } => {
                self.pending_job = None;
                self.last_failed_scan = None;
                self.active_signature = signature;
                self.session.attach_source(source);
                status_changed |= self.set_status(HelperStatus::LoadedReplay { filename });
                log_lines.push(summary);
            }
            SourceJobResult::WatchingLive {
                signature,
                match_id,
                label,
                source,
                summary,
                ..
            } => {
                self.pending_job = None;
                self.last_failed_scan = None;
                self.active_signature = signature;
                self.session.attach_source(source);
                status_changed |= self.set_status(HelperStatus::WatchingLive { match_id, label });
                log_lines.push(summary);
            }
            SourceJobResult::NotFound { signature, .. } => {
                self.pending_job = None;
                let first_miss = self
                    .last_failed_scan
                    .as_ref()
                    .is_none_or(|(failed_sig, _)| failed_sig != &signature);
                self.last_failed_scan = Some((signature, wall_time_ms));
                let message = "No matching live broadcast or local replay found yet — retrying..."
                    .to_string();
                if first_miss {
                    log_lines.push(message.clone());
                }
                status_changed |= self.set_status(HelperStatus::Error { message });
            }
            SourceJobResult::Error {
                signature, message, ..
            } => {
                self.pending_job = None;
                if let Some(sig) = signature {
                    self.last_failed_scan = Some((sig, wall_time_ms));
                }
                bridge_state.set_active_mask(0);
                log_lines.push(format!("Error: {message}"));
                status_changed |= self.set_status(HelperStatus::Error { message });
            }
        }

        JobApplyOutcome {
            stale_ignored: false,
            status_changed,
            log_lines,
        }
    }

    /// Cleanly detaches any active [`MatchSource`] and invalidates in-flight jobs.
    pub fn shutdown(&mut self) {
        self.bump_generation();
        self.pending_job = None;
        self.active_signature = None;
        self.session.detach_source();
    }

    fn bump_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    fn set_status(&mut self, next: HelperStatus) -> bool {
        if self.status.status == next {
            return false;
        }
        self.status.status = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::bridge::Heartbeat;
    use crate::damage::{DamageStats, TEAM_AMBER, TEAM_SAPPHIRE};
    use crate::engine::HeroDamageEvent;
    use crate::source::{ReplayFileAdapter, SourceMetadata, SourceStatus};

    struct SpySource {
        kind: SourceKind,
        label: String,
        shutdown_called: Arc<AtomicBool>,
    }

    impl SpySource {
        fn new(kind: SourceKind, label: &str) -> (Self, Arc<AtomicBool>) {
            let flag = Arc::new(AtomicBool::new(false));
            (
                Self {
                    kind,
                    label: label.to_string(),
                    shutdown_called: Arc::clone(&flag),
                },
                flag,
            )
        }
    }

    impl MatchSource for SpySource {
        fn events_in_window(
            &self,
            _start_time_sec: f32,
            _end_time_sec: f32,
        ) -> Vec<HeroDamageEvent> {
            Vec::new()
        }

        fn status(&self) -> SourceStatus {
            SourceStatus::Ready
        }

        fn metadata(&self) -> SourceMetadata {
            SourceMetadata {
                kind: self.kind,
                label: self.label.clone(),
                path: None,
                roster: Vec::new(),
                total_events: 0,
            }
        }

        fn shutdown(&mut self) {
            self.shutdown_called.store(true, Ordering::Release);
        }
    }

    fn push_heartbeat(bridge_state: &BridgeState, clock_sec: f32, heroes: [&str; 4]) {
        let mut hero_names = vec![String::new(); SLOT_COUNT];
        hero_names[0] = heroes[0].to_string();
        hero_names[1] = heroes[1].to_string();
        hero_names[6] = heroes[2].to_string();
        hero_names[7] = heroes[3].to_string();

        bridge_state.record_heartbeat(Heartbeat {
            clock_raw: format!("{}:{:02}", (clock_sec as u32) / 60, (clock_sec as u32) % 60),
            clock_sec: Some(clock_sec),
            slots: 4,
            heroes: hero_names,
            dead_mask: 0,
            seq: 0,
            received_at: std::time::Instant::now(),
        });
    }

    #[test]
    fn initial_state_is_waiting_for_deadlock_with_bridge_endpoint() {
        let config = Config {
            port: 18791,
            ..Config::default()
        };
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        assert_eq!(orch.mode(), &LaunchMode::Auto);
        assert!(orch.start().is_none());

        let snap = orch.status_snapshot();
        assert_eq!(snap.status, HelperStatus::WaitingForDeadlock);
        assert_eq!(snap.status.headline(), "Waiting for Deadlock...");
        assert_eq!(snap.bridge_endpoint, "127.0.0.1:18791");
        assert!(snap.bridge_active);
        assert_eq!(snap.bridge_line(), "Local bridge active on 127.0.0.1:18791");
    }

    #[test]
    fn auto_mode_transitions_to_watching_live_and_switches_to_local_replay_without_restart() {
        let config = Config::default();
        let bridge_state = BridgeState::new();
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        // 1. Live match roster arrives -> emits DiscoverAuto + DiscoveringMatch.
        push_heartbeat(
            &bridge_state,
            120.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let step1 = orch.step(&bridge_state, 1_000);
        assert!(step1.status_changed);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::DiscoveringMatch
        );
        let Some(OrchestratorCommand::DiscoverAuto {
            generation: gen1,
            signature: sig1,
            ..
        }) = step1.command
        else {
            panic!("expected DiscoverAuto command");
        };

        // 2. Worker finds live match -> transitions to WatchingLive.
        let (live_source, live_shutdown) =
            SpySource::new(SourceKind::LiveSourceTv, "live-149322083");
        let applied_live = orch.apply_job_result(
            SourceJobResult::WatchingLive {
                generation: gen1,
                signature: Some(sig1),
                match_id: Some(149322083),
                label: "http://dist1-ord1.steamcontent.com/tv/149322083".to_string(),
                source: Box::new(live_source),
                summary: "Streaming live SourceTV".to_string(),
            },
            &bridge_state,
            1_200,
        );
        assert!(!applied_live.stale_ignored);
        assert!(applied_live.status_changed);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::WatchingLive {
                match_id: Some(149322083),
                label: "http://dist1-ord1.steamcontent.com/tv/149322083".to_string(),
            }
        );
        assert_eq!(
            orch.status_snapshot().status.headline(),
            "Watching live match"
        );
        assert_eq!(
            orch.status_snapshot().status.detail().as_deref(),
            Some("Match #149322083")
        );

        // 3. Spectator leaves live match -> heartbeat goes stale -> live source shut down,
        //    status returns to WaitingForDeadlock.
        let stale_step = orch.step(&bridge_state, 1_000 + HEARTBEAT_STALE_MS);
        assert!(stale_step.step.heartbeat_went_stale);
        assert!(stale_step.step.stale_detached_source);
        assert!(live_shutdown.load(Ordering::Acquire));
        assert!(!orch.has_active_source());
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::WaitingForDeadlock
        );

        // 4. Spectator opens a local replay with a different roster -> auto discovers local replay.
        push_heartbeat(&bridge_state, 45.0, ["Abrams", "Bebop", "Dynamo", "Haze"]);
        let step2 = orch.step(&bridge_state, 10_000);
        let Some(OrchestratorCommand::DiscoverAuto {
            generation: gen2,
            signature: sig2,
            ..
        }) = step2.command
        else {
            panic!("expected second DiscoverAuto command");
        };
        assert!(gen2 > gen1);

        // Worker reports IndexingReplay progress, then LoadedReplay.
        let indexing = orch.apply_job_result(
            SourceJobResult::IndexingReplay {
                generation: gen2,
                filename: "135966048.dem".to_string(),
            },
            &bridge_state,
            10_050,
        );
        assert!(indexing.status_changed);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::IndexingReplay {
                filename: "135966048.dem".to_string()
            }
        );

        let (replay_source, replay_shutdown) = SpySource::new(SourceKind::Replay, "135966048.dem");
        let loaded = orch.apply_job_result(
            SourceJobResult::LoadedReplay {
                generation: gen2,
                signature: Some(sig2),
                filename: "135966048.dem".to_string(),
                source: Box::new(replay_source),
                summary: "Loaded replay".to_string(),
            },
            &bridge_state,
            10_500,
        );
        assert!(loaded.status_changed);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::LoadedReplay {
                filename: "135966048.dem".to_string()
            }
        );
        assert_eq!(
            orch.status_snapshot().status.headline(),
            "Loaded replay (100% offline)"
        );

        // 5. Roster changes directly to a new match -> tears down replay source immediately.
        push_heartbeat(
            &bridge_state,
            15.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let switch_step = orch.step(&bridge_state, 11_000);
        assert!(replay_shutdown.load(Ordering::Acquire));
        assert!(matches!(
            switch_step.command,
            Some(OrchestratorCommand::DiscoverAuto { .. })
        ));
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::DiscoveringMatch
        );
    }

    #[test]
    fn explicit_replay_mode_skips_live_discovery_and_stays_offline() {
        let config = Config {
            replay: Some(PathBuf::from("/replays/135966048.dem")),
            ..Config::default()
        };
        let bridge_state = BridgeState::new();
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        assert_eq!(
            orch.mode(),
            &LaunchMode::ExplicitReplay(PathBuf::from("/replays/135966048.dem"))
        );

        let start_cmd = orch.start().expect("explicit replay must emit IndexReplay");
        let OrchestratorCommand::IndexReplay { generation, path } = start_cmd else {
            panic!("expected IndexReplay command");
        };
        assert_eq!(path, PathBuf::from("/replays/135966048.dem"));
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::IndexingReplay {
                filename: "135966048.dem".to_string()
            }
        );

        // Heartbeats arriving in explicit replay mode must NEVER emit DiscoverAuto.
        push_heartbeat(
            &bridge_state,
            120.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let step = orch.step(&bridge_state, 1_000);
        assert!(step.command.is_none());

        let adapter = ReplayFileAdapter::from_events(
            "135966048.dem",
            None,
            vec![
                (1, TEAM_AMBER),
                (2, TEAM_AMBER),
                (3, TEAM_SAPPHIRE),
                (19, TEAM_SAPPHIRE),
            ],
            vec![HeroDamageEvent {
                game_time_sec: 120.0,
                victim_hero_id: 1,
                damage_total: 42.0,
            }],
            DamageStats::default(),
        );
        let applied = orch.apply_job_result(
            SourceJobResult::LoadedReplay {
                generation,
                signature: None,
                filename: "135966048.dem".to_string(),
                source: Box::new(adapter),
                summary: "Loaded 135966048.dem".to_string(),
            },
            &bridge_state,
            1_200,
        );
        assert!(applied.status_changed);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::LoadedReplay {
                filename: "135966048.dem".to_string()
            }
        );

        // Stale heartbeat in explicit replay mode clears highlights but keeps replay loaded.
        let stale = orch.step(&bridge_state, 1_000 + HEARTBEAT_STALE_MS);
        assert!(stale.step.heartbeat_went_stale);
        assert!(!stale.step.stale_detached_source);
        assert!(orch.has_active_source());
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::LoadedReplay {
                filename: "135966048.dem".to_string()
            }
        );
    }

    #[test]
    fn stale_background_job_result_is_ignored_and_shut_down() {
        let config = Config::default();
        let bridge_state = BridgeState::new();
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        push_heartbeat(
            &bridge_state,
            60.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let Some(OrchestratorCommand::DiscoverAuto {
            generation: old_gen,
            signature: old_sig,
            ..
        }) = orch.step(&bridge_state, 1_000).command
        else {
            panic!("expected DiscoverAuto");
        };

        // User leaves match before the background discovery finishes.
        orch.step(&bridge_state, 1_000 + HEARTBEAT_STALE_MS);
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::WaitingForDeadlock
        );

        let (late_source, late_shutdown) = SpySource::new(SourceKind::LiveSourceTv, "late-live");
        let applied = orch.apply_job_result(
            SourceJobResult::WatchingLive {
                generation: old_gen,
                signature: Some(old_sig),
                match_id: Some(999),
                label: "late".to_string(),
                source: Box::new(late_source),
                summary: "late".to_string(),
            },
            &bridge_state,
            6_500,
        );
        assert!(applied.stale_ignored);
        assert!(late_shutdown.load(Ordering::Acquire));
        assert!(!orch.has_active_source());
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::WaitingForDeadlock
        );
    }

    #[test]
    fn bind_failure_surfaces_clear_non_panicking_error_status() {
        let addr_in_use = io::Error::new(io::ErrorKind::AddrInUse, "address already in use");
        let snap = StatusSnapshot::bind_error(18791, &addr_in_use, &LaunchMode::Auto);

        assert!(!snap.bridge_active);
        assert_eq!(snap.status.tone(), StatusTone::Error);
        assert!(
            snap.status
                .headline()
                .contains("Port 18791 is already in use")
        );
        assert_eq!(
            snap.bridge_line(),
            "Local bridge inactive (127.0.0.1:18791)"
        );
    }

    #[test]
    fn not_found_discovery_sets_retrying_error_and_respects_retry_cooldown() {
        let config = Config::default();
        let bridge_state = BridgeState::new();
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        push_heartbeat(
            &bridge_state,
            60.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let Some(OrchestratorCommand::DiscoverAuto {
            generation: gen1,
            signature: sig1,
            ..
        }) = orch.step(&bridge_state, 1_000).command
        else {
            panic!("expected DiscoverAuto");
        };

        let miss = orch.apply_job_result(
            SourceJobResult::NotFound {
                generation: gen1,
                signature: sig1,
            },
            &bridge_state,
            1_500,
        );
        assert!(miss.status_changed);
        assert_eq!(
            orch.status_snapshot().status.headline(),
            "No matching live broadcast or local replay found yet — retrying..."
        );

        // Heartbeat before cooldown expires does not re-trigger discovery.
        push_heartbeat(
            &bridge_state,
            62.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        assert!(orch.step(&bridge_state, 4_000).command.is_none());

        // Heartbeat after cooldown expires triggers a fresh discovery scan.
        push_heartbeat(
            &bridge_state,
            66.0,
            ["Infernus", "Seven", "Vindicta", "Shiv"],
        );
        let retry = orch.step(&bridge_state, 1_500 + AUTO_SCAN_RETRY_MS);
        assert!(matches!(
            retry.command,
            Some(OrchestratorCommand::DiscoverAuto { .. })
        ));
    }

    #[test]
    fn full_twelve_hero_roster_triggers_auto_discovery() {
        let config = Config::default();
        let bridge_state = BridgeState::new();
        let mut orch =
            SessionOrchestrator::new(&config, 18791, HeroResolver::with_builtin_fallback());

        let full_roster = vec![
            "Infernus",
            "Seven",
            "Vindicta",
            "Lady Geist",
            "Abrams",
            "Wraith",
            "McGinnis",
            "Paradox",
            "Dynamo",
            "Kelvin",
            "Haze",
            "Bebop",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        bridge_state.record_heartbeat(Heartbeat {
            clock_raw: "3:00".to_string(),
            clock_sec: Some(180.0),
            slots: SLOT_COUNT,
            heroes: full_roster,
            dead_mask: 0,
            seq: 1,
            received_at: std::time::Instant::now(),
        });

        let step = orch.step(&bridge_state, 1_000);
        assert!(matches!(
            step.command,
            Some(OrchestratorCommand::DiscoverAuto { .. })
        ));
        assert_eq!(
            orch.status_snapshot().status,
            HelperStatus::DiscoveringMatch
        );
    }

    #[test]
    fn sync_session_propagates_live_settings_hold_ms_and_reset() {
        let config = Config::default();
        let bridge_state = BridgeState::new();
        let mut session =
            SyncSession::new(&config, HeroResolver::with_builtin_fallback(), None, false);
        assert_eq!(session.engine_hold_ms(), 650);
        assert_eq!(session.engine_min_damage(), 1.0);

        bridge_state.update_settings(HighlightSettings {
            color: "#00FFAA".to_string(),
            alpha: 85,
            hold_ms: 1_400,
            fade_ms: 600,
            shape: crate::bridge::HighlightShape::Wedge,
            min_damage: 30,
        });
        let step1 = session.step(&bridge_state, 1_000);
        assert_eq!(session.engine_hold_ms(), 1_400);
        assert_eq!(session.engine_min_damage(), 30.0);
        assert_eq!(
            step1.settings_updated,
            Some(HighlightSettings {
                color: "#00FFAA".to_string(),
                alpha: 85,
                hold_ms: 1_400,
                fade_ms: 600,
                shape: crate::bridge::HighlightShape::Wedge,
                min_damage: 30,
            })
        );

        // Next tick with no settings change reports settings_updated = None.
        let step2 = session.step(&bridge_state, 1_100);
        assert_eq!(step2.settings_updated, None);

        // Reset to defaults restores hold_ms = 650 and min_damage = 1.0.
        bridge_state.update_settings(HighlightSettings::default());
        let step3 = session.step(&bridge_state, 1_200);
        assert_eq!(session.engine_hold_ms(), 650);
        assert_eq!(session.engine_min_damage(), 1.0);
        assert_eq!(step3.settings_updated, Some(HighlightSettings::default()));
    }
}
