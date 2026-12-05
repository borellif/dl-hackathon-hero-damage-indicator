use std::collections::BTreeSet;
use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use hdi_helper::bridge::{BridgeServer, BridgeState};
use hdi_helper::config::{CliOutcome, Config};
use hdi_helper::engine::{HeartbeatSnapshot, HighlightEngine, SLOT_COUNT};
use hdi_helper::heroes::HeroResolver;
use hdi_helper::source::{
    DiscoveryOrigin, LiveDiscoveryConfig, LiveSourceConfig, LiveSourceTvAdapter, MatchSource,
    ReplayFileAdapter, SourceKind, discover_live_broadcast, find_matching_replay,
    resolve_console_log_path, resolve_replays_dir,
};

/// Main pipeline tick interval (40 Hz — 4x faster than Panorama's 10 Hz `/slot` poll).
const LOOP_TICK_INTERVAL: Duration = Duration::from_millis(25);

/// Clear active highlights if no Panorama `/heartbeat` arrives for this duration.
const HEARTBEAT_STALE_MS: u64 = 5_000;

/// Cooldown between repeated local `replays/*.dem` scans for the same unmatched roster.
const AUTO_SCAN_RETRY_MS: u64 = 5_000;

/// Small lookback epsilon (1 ms) on the first query after attach or seek so
/// events landing at exact `curr_sec` (including `0.0`) are captured by `(start, end]`.
const INITIAL_WINDOW_EPSILON_SEC: f32 = 0.001;

/// Minimum resolved Hero IDs required in a full 12-slot match before triggering
/// an `auto` local-replay scan.
const MIN_FULL_ROSTER_RESOLVED: usize = 10;

/// Canonical, orientation- and slot-order-invariant signature of a match roster.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RosterSignature {
    teams: (BTreeSet<u32>, BTreeSet<u32>),
}

impl RosterSignature {
    fn from_heartbeat_roster(roster: &[Option<u32>; SLOT_COUNT]) -> Option<Self> {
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct StepOutcome {
    active_mask: u16,
    heartbeat_received: bool,
    seek_detected: bool,
    stale_detached_live: bool,
    clock_raw: Option<String>,
    slots_reported: usize,
    latest_roster: Option<[Option<u32>; SLOT_COUNT]>,
}

/// Coordinates [`HeroResolver`], [`HighlightEngine`], and an active [`MatchSource`]
/// against shared [`BridgeState`] using caller-provided monotonic `wall_time_ms`.
struct SyncSession {
    engine: HighlightEngine,
    resolver: HeroResolver,
    source: Option<Box<dyn MatchSource>>,
    auto_detach_live_on_stale: bool,
    last_heartbeat_count: u64,
    last_heartbeat_wall_ms: Option<u64>,
    last_queried_sec: Option<f32>,
    stale_cleared: bool,
}

impl SyncSession {
    fn new(config: &Config, resolver: HeroResolver, source: Option<Box<dyn MatchSource>>) -> Self {
        Self {
            engine: HighlightEngine::new(config),
            resolver,
            source,
            auto_detach_live_on_stale: config.broadcast.is_none(),
            last_heartbeat_count: 0,
            last_heartbeat_wall_ms: None,
            last_queried_sec: None,
            stale_cleared: false,
        }
    }

    fn attach_source(&mut self, source: Box<dyn MatchSource>) {
        self.detach_source();
        self.source = Some(source);
    }

    fn detach_source(&mut self) {
        if let Some(mut old) = self.source.take() {
            old.shutdown();
        }
        self.engine.clear();
        self.last_queried_sec = None;
    }

    fn step(&mut self, bridge_state: &BridgeState, wall_time_ms: u64) -> StepOutcome {
        let mut heartbeat_received = false;
        let mut seek_detected = false;
        let mut clock_raw = None;
        let mut slots_reported = 0usize;
        let mut latest_roster = None;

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
            let mut stale_detached_live = false;
            if !self.stale_cleared {
                let is_live = self
                    .source
                    .as_deref()
                    .is_some_and(|src| src.metadata().kind == SourceKind::LiveSourceTv);
                if is_live && self.auto_detach_live_on_stale {
                    self.detach_source();
                    stale_detached_live = true;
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
                stale_detached_live,
                clock_raw,
                slots_reported,
                latest_roster,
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
            stale_detached_live: false,
            clock_raw,
            slots_reported,
            latest_roster,
        }
    }
}

impl Drop for SyncSession {
    fn drop(&mut self) {
        self.detach_source();
    }
}

/// Discovers a local Deadlock installation directory purely via local filesystem
/// checks (zero network calls).
fn discover_deadlock_dir(configured: Option<&Path>, replay_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = configured {
        return Some(dir.to_path_buf());
    }

    if let Some(replay) = replay_path
        && let Some(inferred) = infer_deadlock_root_from_replay(replay)
    {
        return Some(inferred);
    }

    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Deadlock"),
        PathBuf::from("/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock"),
    ];
    if let Some(home) = env::var_os("HOME") {
        let home_path = PathBuf::from(home);
        candidates.push(home_path.join(".local/share/Steam/steamapps/common/Deadlock"));
        candidates.push(home_path.join(".steam/steam/steamapps/common/Deadlock"));
    }

    candidates.into_iter().find(|path| path.is_dir())
}

/// If `replay` lies at `<root>/game/citadel/replays/<file.dem>`, returns `<root>`.
fn infer_deadlock_root_from_replay(replay: &Path) -> Option<PathBuf> {
    let replays_dir = replay.parent()?;
    if !replays_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("replays"))
    {
        return None;
    }
    let citadel_dir = replays_dir.parent()?;
    if !citadel_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("citadel"))
    {
        return None;
    }
    let game_dir = citadel_dir.parent()?;
    if !game_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("game"))
    {
        return None;
    }
    game_dir.parent().map(Path::to_path_buf)
}

fn roster_ready_for_auto_scan(roster: &[Option<u32>; SLOT_COUNT], slots_reported: usize) -> bool {
    let resolved_count = roster.iter().filter(|slot| slot.is_some()).count();
    resolved_count >= MIN_FULL_ROSTER_RESOLVED
        || (slots_reported >= 2 && resolved_count == slots_reported)
}

fn log_status(message: impl AsRef<str>) {
    println!("{}", message.as_ref());
    let _ = io::stdout().flush();
}

fn format_loaded_replay_summary(adapter: &ReplayFileAdapter, elapsed: Duration) -> String {
    let meta = adapter.metadata();
    let stats = adapter.stats();
    format!(
        "Loaded replay '{}' (100% offline): {} qualifying Hero Damage events across {} Heroes in {:.2}s ({} decode errors)",
        meta.label,
        meta.total_events,
        meta.roster.len(),
        elapsed.as_secs_f64(),
        stats.decode_errors,
    )
}

fn run_helper(config: Config, stop_flag: Arc<AtomicBool>) -> ExitCode {
    log_status(config.format_summary());

    let deadlock_dir =
        discover_deadlock_dir(config.deadlock_dir.as_deref(), config.replay.as_deref());
    let resolver = HeroResolver::from_deadlock_dir(deadlock_dir.as_deref());
    if resolver.loaded_locale_files() > 0 {
        log_status(format!(
            "Hero Resolver: loaded {} localization file(s) from '{}'",
            resolver.loaded_locale_files(),
            deadlock_dir
                .as_deref()
                .map_or_else(|| "<auto>".to_string(), |p| p.display().to_string())
        ));
    }

    let bridge_state = Arc::new(BridgeState::new());
    let bridge = match BridgeServer::bind(config.port, Arc::clone(&bridge_state)) {
        Ok(server) => server,
        Err(err) => {
            eprintln!(
                "hdi-helper: failed to bind localhost bridge on 127.0.0.1:{}: {err}",
                config.port
            );
            return ExitCode::FAILURE;
        }
    };
    log_status(format!(
        "Bridge listening on http://{} (127.0.0.1 loopback only)",
        bridge.local_addr()
    ));

    let mut initial_source: Option<Box<dyn MatchSource>> = None;
    let mut replays_dir: Option<PathBuf> = None;

    if let Some(ref replay_path) = config.replay {
        log_status(format!(
            "Indexing local replay '{}' (100% offline)...",
            replay_path.display()
        ));
        let started = Instant::now();
        match ReplayFileAdapter::from_file(replay_path, config.min_damage) {
            Ok(adapter) => {
                log_status(format_loaded_replay_summary(&adapter, started.elapsed()));
                initial_source = Some(Box::new(adapter));
            }
            Err(err) => {
                eprintln!(
                    "hdi-helper: failed to index replay '{}': {err}",
                    replay_path.display()
                );
                bridge.shutdown();
                return ExitCode::FAILURE;
            }
        }
    } else if let Some(ref broadcast_url) = config.broadcast {
        log_status(format!(
            "Connecting directly to live SourceTV broadcast '{broadcast_url}' (read-only GET)..."
        ));
        let live_cfg = LiveSourceConfig::new(broadcast_url, config.min_damage);
        match LiveSourceTvAdapter::connect(live_cfg) {
            Ok(adapter) => {
                log_status(format!(
                    "Connected to SourceTV broadcast '{}' (rolling 30s ring buffer active).",
                    adapter.broadcast_url()
                ));
                initial_source = Some(Box::new(adapter));
            }
            Err(err) => {
                eprintln!(
                    "hdi-helper: failed to connect to live SourceTV broadcast '{broadcast_url}': {err}"
                );
                bridge.shutdown();
                return ExitCode::FAILURE;
            }
        }
    } else {
        replays_dir = deadlock_dir
            .as_deref()
            .and_then(resolve_replays_dir)
            .or_else(|| {
                config
                    .deadlock_dir
                    .as_deref()
                    .filter(|dir| dir.is_dir())
                    .map(Path::to_path_buf)
            });

        match replays_dir {
            Some(ref dir) => {
                log_status(format!(
                    "Auto mode: checking local replays in '{}' (offline) and live SourceTV (read-only GET) on demand.",
                    dir.display()
                ));
            }
            None => {
                log_status(
                    "Auto mode: live SourceTV discovery active (read-only GET); pass --deadlock-dir <PATH> or --replay <FILE.dem> for offline replays.",
                );
            }
        }
    }

    let mut live_discovery_config = LiveDiscoveryConfig::default();
    if let Some(console_log) = deadlock_dir.as_deref().and_then(resolve_console_log_path) {
        live_discovery_config = live_discovery_config.with_console_log_path(console_log);
    }

    log_status("Waiting for Deadlock Spectator heartbeat (Ctrl+C to stop)...");

    let mut session = SyncSession::new(&config, resolver, initial_source);
    let started_at = Instant::now();
    let mut connected_logged = false;
    let mut active_signature: Option<RosterSignature> = None;
    let mut last_failed_scan: Option<(RosterSignature, u64)> = None;

    while !stop_flag.load(Ordering::Acquire) {
        let wall_time_ms = started_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let outcome = session.step(&bridge_state, wall_time_ms);

        if outcome.stale_detached_live {
            active_signature = None;
            last_failed_scan = None;
            log_status("Spectator heartbeat stopped; detached live SourceTV stream.");
        }

        if outcome.heartbeat_received {
            if !connected_logged {
                connected_logged = true;
                let clock_display = outcome.clock_raw.as_deref().unwrap_or("<none>");
                log_status(format!(
                    "Connected to Deadlock Spectator (#GameTime={}, {} slots)",
                    clock_display, outcome.slots_reported
                ));
            }
            if outcome.seek_detected {
                let clock_display = outcome.clock_raw.as_deref().unwrap_or("<none>");
                log_status(format!(
                    "Replay seek detected -> #GameTime={clock_display}; highlights cleared."
                ));
            }
        }

        // Unified auto discovery (local replay first, then read-only live SourceTV discovery).
        if config.replay.is_none()
            && config.broadcast.is_none()
            && let Some(roster) = outcome.latest_roster
            && roster_ready_for_auto_scan(&roster, outcome.slots_reported)
            && let Some(sig) = RosterSignature::from_heartbeat_roster(&roster)
            && active_signature.as_ref() != Some(&sig)
        {
            let should_scan = match &last_failed_scan {
                Some((failed_sig, failed_ms)) if failed_sig == &sig => {
                    wall_time_ms.saturating_sub(*failed_ms) >= AUTO_SCAN_RETRY_MS
                }
                _ => true,
            };

            if should_scan {
                if active_signature.is_some() {
                    log_status("Spectated roster changed; detaching previous match source.");
                    session.detach_source();
                    bridge_state.set_active_mask(0);
                    active_signature = None;
                }

                let mut attached = false;

                if let Some(ref dir) = replays_dir {
                    match find_matching_replay(dir, &roster) {
                        Ok(Some(candidate)) => {
                            log_status(format!(
                                "Matched local replay '{}' via opening-snapshot scan; indexing (100% offline)...",
                                candidate.path.display()
                            ));
                            let index_start = Instant::now();
                            match ReplayFileAdapter::from_file(&candidate.path, config.min_damage) {
                                Ok(adapter) => {
                                    log_status(format_loaded_replay_summary(
                                        &adapter,
                                        index_start.elapsed(),
                                    ));
                                    session.attach_source(Box::new(adapter));
                                    active_signature = Some(sig.clone());
                                    last_failed_scan = None;
                                    attached = true;
                                }
                                Err(err) => {
                                    eprintln!(
                                        "hdi-helper: failed to index matched replay '{}': {err}",
                                        candidate.path.display()
                                    );
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            eprintln!(
                                "hdi-helper: warning: failed to scan replays directory '{}': {err}",
                                dir.display()
                            );
                        }
                    }
                }

                if !attached
                    && let Some(discovered) =
                        discover_live_broadcast(&roster, &live_discovery_config)
                {
                    let origin_label = match discovered.origin {
                        DiscoveryOrigin::Api => "api.deadlock-api.com",
                        DiscoveryOrigin::ConsoleLog => "console.log",
                        DiscoveryOrigin::ExplicitBroadcast => "--broadcast",
                    };
                    log_status(format!(
                        "Discovered live match {:?} via {origin_label}: {} (sync_offset_ms={})",
                        discovered.match_id, discovered.broadcast_url, config.sync_offset_ms
                    ));
                    let live_cfg =
                        LiveSourceConfig::from_discovered(&discovered, config.min_damage);
                    match LiveSourceTvAdapter::connect(live_cfg) {
                        Ok(adapter) => {
                            log_status(format!(
                                "Streaming live SourceTV '{}' (rolling 30s ring buffer active).",
                                adapter.broadcast_url()
                            ));
                            session.attach_source(Box::new(adapter));
                            active_signature = Some(sig.clone());
                            last_failed_scan = None;
                            attached = true;
                        }
                        Err(err) => {
                            eprintln!(
                                "hdi-helper: failed to connect to discovered live broadcast '{}': {err}",
                                discovered.broadcast_url
                            );
                        }
                    }
                }

                if !attached {
                    let first_miss = last_failed_scan
                        .as_ref()
                        .is_none_or(|(failed_sig, _)| failed_sig != &sig);
                    if first_miss {
                        log_status(format!(
                            "No matching local replay or live SourceTV match found yet — retrying every {}s...",
                            AUTO_SCAN_RETRY_MS / 1000
                        ));
                    }
                    last_failed_scan = Some((sig, wall_time_ms));
                }
            }
        }

        thread::sleep(LOOP_TICK_INTERVAL);
    }

    session.detach_source();
    bridge.shutdown();
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args = env::args_os().skip(1);
    match Config::load(Some(Path::new("hdi.toml")), args) {
        Ok(CliOutcome::Help(text)) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Ok(CliOutcome::Run(config)) => run_helper(config, Arc::new(AtomicBool::new(false))),
        Err(err) => {
            eprintln!("hdi-helper configuration error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use hdi_helper::damage::{DamageStats, TEAM_AMBER, TEAM_SAPPHIRE};
    use hdi_helper::engine::HeroDamageEvent;

    use super::*;

    fn http_get_status(port: u16, path_and_query: &str) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect bridge");
        let req = format!("GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write request");
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).expect("read response");
        let text = String::from_utf8_lossy(&resp);
        text.lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .expect("valid HTTP status code")
    }

    #[test]
    fn cli_parses_explicit_replay_and_positional_dem() {
        let explicit =
            Config::load(None, ["--replay", "/replays/135966048.dem"]).expect("explicit --replay");
        let CliOutcome::Run(explicit_cfg) = explicit else {
            panic!("expected Run");
        };
        assert_eq!(
            explicit_cfg.replay,
            Some(PathBuf::from("/replays/135966048.dem"))
        );

        let positional = Config::load(None, ["/replays/135966048.dem"]).expect("positional .dem");
        let CliOutcome::Run(positional_cfg) = positional else {
            panic!("expected Run");
        };
        assert_eq!(
            positional_cfg.replay,
            Some(PathBuf::from("/replays/135966048.dem"))
        );
    }

    #[test]
    fn end_to_end_pipeline_syncs_heartbeat_source_engine_and_http_bridge() {
        let config = Config {
            port: 0,
            ..Config::default()
        };
        let bridge_state = Arc::new(BridgeState::new());
        let bridge = BridgeServer::bind(0, Arc::clone(&bridge_state)).expect("bind bridge");
        let port = bridge.port();

        // Build a synthetic ReplayFileAdapter with events across normal playback, teamfight,
        // mid-match Hero swap, death clear, pause, and backward/forward seeks.
        // Built-in Hero IDs: 1 = Infernus, 2 = Seven, 3 = Vindicta, 19 = Shiv.
        let adapter = ReplayFileAdapter::from_events(
            "pipeline-test.dem",
            None,
            vec![
                (1, TEAM_AMBER),
                (2, TEAM_AMBER),
                (3, TEAM_SAPPHIRE),
                (19, TEAM_SAPPHIRE),
            ],
            vec![
                HeroDamageEvent {
                    game_time_sec: 30.2,
                    victim_hero_id: 19,
                    damage_total: 40.0,
                },
                HeroDamageEvent {
                    game_time_sec: 120.0,
                    victim_hero_id: 1,
                    damage_total: 50.0,
                },
                HeroDamageEvent {
                    game_time_sec: 120.3,
                    victim_hero_id: 2,
                    damage_total: 35.0,
                },
                HeroDamageEvent {
                    game_time_sec: 120.3,
                    victim_hero_id: 3,
                    damage_total: 25.0,
                },
                HeroDamageEvent {
                    game_time_sec: 240.1,
                    victim_hero_id: 19,
                    damage_total: 60.0,
                },
            ],
            DamageStats::default(),
        );

        let mut session = SyncSession::new(
            &config,
            HeroResolver::with_builtin_fallback(),
            Some(Box::new(adapter)),
        );

        // 1. Send /heartbeat at #GameTime=2:00 (120.0s): Infernus (slot 0), Seven (slot 1),
        //    Vindicta (slot 6), Shiv (slot 7).
        let heroes_initial = "Infernus,Seven,,,,,Vindicta,Shiv,,,,";
        assert_eq!(
            http_get_status(
                port,
                &format!("/heartbeat?clock=2:00&slots=12&heroes={heroes_initial}&dead=0&t=1")
            ),
            200
        );

        let step_120_0 = session.step(&bridge_state, 1_000);
        assert!(step_120_0.heartbeat_received);
        assert!(!step_120_0.seek_detected);
        assert_eq!(step_120_0.active_mask, 1 << 0);
        assert_eq!(http_get_status(port, "/slot/0?t=1"), 200);
        assert_eq!(http_get_status(port, "/slot/1?t=1"), 404);

        // 2. Advance wall time by 350ms -> effective game time 120.35s triggers slots 1 & 6 too.
        let step_120_35 = session.step(&bridge_state, 1_350);
        assert_eq!(step_120_35.active_mask, (1 << 0) | (1 << 1) | (1 << 6));
        assert_eq!(http_get_status(port, "/slot/0?t=2"), 200);
        assert_eq!(http_get_status(port, "/slot/1?t=2"), 200);
        assert_eq!(http_get_status(port, "/slot/6?t=2"), 200);

        // 3. Mid-match lane swap: Infernus and Seven swap slots 0 <-> 1, and Vindicta (slot 6) dies.
        let heroes_swapped = "Seven,Infernus,,,,,Vindicta,Shiv,,,,";
        assert_eq!(
            http_get_status(
                port,
                &format!(
                    "/heartbeat?clock=2:00&slots=12&heroes={heroes_swapped}&dead={}&t=2",
                    1 << 6
                )
            ),
            200
        );
        let step_swap = session.step(&bridge_state, 1_500);
        assert_eq!(step_swap.active_mask, (1 << 0) | (1 << 1));
        assert_eq!(http_get_status(port, "/slot/6?t=3"), 404);

        // 4. Replay pause at 2:00: highlights expire cleanly after hold_ms without resurrecting.
        let step_paused = session.step(&bridge_state, 2_400);
        assert_eq!(step_paused.active_mask, 0);
        assert_eq!(http_get_status(port, "/slot/0?t=4"), 404);
        assert_eq!(http_get_status(port, "/slot/1?t=4"), 404);

        // 5. Backward seek to 0:30 (30.0s): clears cleanly, then 30.2s lights up Shiv (slot 7).
        assert_eq!(
            http_get_status(
                port,
                &format!("/heartbeat?clock=0:30&slots=12&heroes={heroes_swapped}&dead=0&t=3")
            ),
            200
        );
        let step_back_seek = session.step(&bridge_state, 2_500);
        assert!(step_back_seek.seek_detected);
        assert_eq!(step_back_seek.active_mask, 0);

        let step_30_25 = session.step(&bridge_state, 2_750);
        assert_eq!(step_30_25.active_mask, 1 << 7);
        assert_eq!(http_get_status(port, "/slot/7?t=5"), 200);

        // 6. Forward seek to 4:00 (240.0s): clears Shiv immediately, then 240.1s re-syncs cleanly.
        assert_eq!(
            http_get_status(
                port,
                &format!("/heartbeat?clock=4:00&slots=12&heroes={heroes_swapped}&dead=0&t=4")
            ),
            200
        );
        let step_fwd_seek = session.step(&bridge_state, 3_000);
        assert!(step_fwd_seek.seek_detected);
        assert_eq!(step_fwd_seek.active_mask, 0);
        assert_eq!(http_get_status(port, "/slot/7?t=6"), 404);

        let step_240_15 = session.step(&bridge_state, 3_150);
        assert_eq!(step_240_15.active_mask, 1 << 7);
        assert_eq!(http_get_status(port, "/slot/7?t=7"), 200);

        // 7. Heartbeat staleness (>= 5000 ms without heartbeat) clears active highlights.
        let step_stale = session.step(&bridge_state, 9_000);
        assert_eq!(step_stale.active_mask, 0);
        assert_eq!(http_get_status(port, "/slot/7?t=8"), 404);

        bridge.shutdown();
    }

    #[test]
    fn discover_deadlock_dir_infers_root_from_replay_path() {
        let replay = Path::new("/mnt/c/Steam/Deadlock/game/citadel/replays/135966048.dem");
        assert_eq!(
            infer_deadlock_root_from_replay(replay),
            Some(PathBuf::from("/mnt/c/Steam/Deadlock"))
        );
        assert_eq!(
            infer_deadlock_root_from_replay(Path::new("/tmp/random/135966048.dem")),
            None
        );

        let explicit = Path::new("/custom/deadlock");
        assert_eq!(
            discover_deadlock_dir(Some(explicit), Some(replay)),
            Some(explicit.to_path_buf())
        );
        assert_eq!(
            discover_deadlock_dir(None, Some(replay)),
            Some(PathBuf::from("/mnt/c/Steam/Deadlock"))
        );
    }

    #[test]
    fn roster_signature_is_invariant_to_team_side_and_slot_swaps() {
        let a = [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(6),
            Some(7),
            Some(8),
            Some(10),
            Some(11),
            Some(12),
            Some(13),
            Some(14),
        ];
        // Same teams, shuffled lane order within teams, and left/right sides swapped.
        let b = [
            Some(14),
            Some(13),
            Some(12),
            Some(11),
            Some(10),
            Some(8),
            Some(7),
            Some(6),
            Some(4),
            Some(3),
            Some(2),
            Some(1),
        ];
        // Different match (Hero 15 replaces Hero 14).
        let c = [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(6),
            Some(7),
            Some(8),
            Some(10),
            Some(11),
            Some(12),
            Some(13),
            Some(15),
        ];

        assert_eq!(
            RosterSignature::from_heartbeat_roster(&a),
            RosterSignature::from_heartbeat_roster(&b)
        );
        assert_ne!(
            RosterSignature::from_heartbeat_roster(&a),
            RosterSignature::from_heartbeat_roster(&c)
        );
        assert_eq!(
            RosterSignature::from_heartbeat_roster(&[None; SLOT_COUNT]),
            None
        );
    }

    #[test]
    fn cli_parses_explicit_broadcast_and_rejects_invalid_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing_toml = dir.path().join("missing.toml");

        let parsed = Config::load(
            Some(&missing_toml),
            [
                "--broadcast",
                "http://dist1-ord1.steamcontent.com/tv/148218876_1656322215",
            ],
        )
        .expect("parse --broadcast");

        let CliOutcome::Run(cfg) = parsed else {
            panic!("expected CliOutcome::Run");
        };
        assert_eq!(
            cfg.broadcast.as_deref(),
            Some("http://dist1-ord1.steamcontent.com/tv/148218876_1656322215")
        );
        assert!(cfg.replay.is_none());

        let invalid = LiveSourceTvAdapter::connect(LiveSourceConfig::new("not-a-url", 1.0));
        assert!(invalid.is_err());
    }

    struct MockLiveSource {
        events: Arc<std::sync::Mutex<Vec<hdi_helper::engine::HeroDamageEvent>>>,
        shutdown_called: Arc<AtomicBool>,
    }

    impl MatchSource for MockLiveSource {
        fn events_in_window(
            &self,
            start_time_sec: f32,
            end_time_sec: f32,
        ) -> Vec<hdi_helper::engine::HeroDamageEvent> {
            self.events
                .lock()
                .expect("lock mock live events")
                .iter()
                .copied()
                .filter(|e| e.game_time_sec > start_time_sec && e.game_time_sec <= end_time_sec)
                .collect()
        }

        fn status(&self) -> hdi_helper::source::SourceStatus {
            hdi_helper::source::SourceStatus::Streaming
        }

        fn metadata(&self) -> hdi_helper::source::SourceMetadata {
            hdi_helper::source::SourceMetadata {
                kind: SourceKind::LiveSourceTv,
                label: "mock-live".to_owned(),
                path: None,
                roster: Vec::new(),
                total_events: 0,
            }
        }

        fn shutdown(&mut self) {
            self.shutdown_called.store(true, Ordering::Release);
        }
    }

    #[test]
    fn live_session_catches_late_fragment_and_detaches_only_auto_on_stale_heartbeat() {
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let shutdown_called = Arc::new(AtomicBool::new(false));
        let source = MockLiveSource {
            events: Arc::clone(&events),
            shutdown_called: Arc::clone(&shutdown_called),
        };

        // 1. Auto mode (broadcast = None): late-arriving fragment is caught and stale heartbeat detaches.
        let cfg = Config::default();
        let mut session = SyncSession::new(
            &cfg,
            HeroResolver::with_builtin_fallback(),
            Some(Box::new(source)),
        );
        let bridge_state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, Arc::clone(&bridge_state)).expect("bind loopback");
        let port = server.local_addr().port();

        assert_eq!(
            http_get_status(
                port,
                "/heartbeat?clock=1:40&slots=1&heroes=Infernus&dead=0&t=1"
            ),
            200
        );
        let step1 = session.step(&bridge_state, 0);
        assert_eq!(step1.active_mask, 0);

        // Fragment arrives 200ms later containing an event at t = 100.05s.
        events
            .lock()
            .expect("lock mock live events")
            .push(hdi_helper::engine::HeroDamageEvent {
                game_time_sec: 100.05,
                victim_hero_id: 1,
                damage_total: 42.0,
            });
        let step2 = session.step(&bridge_state, 200);
        assert_eq!(
            step2.active_mask, 1,
            "late-arriving live fragment event must activate slot 0"
        );

        // Heartbeat goes stale (>= 5000ms) -> auto-discovered live source detaches cleanly.
        let stale = session.step(&bridge_state, HEARTBEAT_STALE_MS + 10);
        assert!(stale.stale_detached_live);
        assert_eq!(stale.active_mask, 0);
        assert!(shutdown_called.load(Ordering::Acquire));

        // 2. Explicit --broadcast mode: stale heartbeat clears highlights without detaching source.
        let shutdown_explicit = Arc::new(AtomicBool::new(false));
        let source_explicit = MockLiveSource {
            events: Arc::clone(&events),
            shutdown_called: Arc::clone(&shutdown_explicit),
        };
        let cfg_explicit = Config {
            broadcast: Some("http://example.invalid/tv/1_2".to_owned()),
            ..Config::default()
        };
        let mut session_explicit = SyncSession::new(
            &cfg_explicit,
            HeroResolver::with_builtin_fallback(),
            Some(Box::new(source_explicit)),
        );
        let _ = session_explicit.step(&bridge_state, 0);
        let stale_explicit = session_explicit.step(&bridge_state, HEARTBEAT_STALE_MS + 10);
        assert!(!stale_explicit.stale_detached_live);
        assert!(!shutdown_explicit.load(Ordering::Acquire));

        server.shutdown();
    }
}
