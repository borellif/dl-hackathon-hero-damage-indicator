#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ui;

use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use hdi_helper::bridge::{
    BridgeServer, BridgeState, DEFAULT_HOLD_MS, HighlightSettings, MAX_DAMAGE_THRESHOLD,
    MIN_DAMAGE_THRESHOLD,
};
use hdi_helper::config::{CliOutcome, Config};
use hdi_helper::damage::DEFAULT_MIN_DAMAGE;
use hdi_helper::heroes::HeroResolver;
use hdi_helper::orchestrator::{
    AUTO_SCAN_RETRY_MS, LaunchMode, OrchestratorCommand, SessionOrchestrator, SourceJobResult,
    StatusSnapshot, replay_display_filename,
};
use hdi_helper::source::{
    DiscoveryOrigin, LiveDiscoveryConfig, LiveSourceConfig, LiveSourceTvAdapter, MatchSource,
    ReplayFileAdapter, discover_live_broadcast, find_matching_replay, resolve_console_log_path,
    resolve_replays_dir,
};

use ui::StatusSink;

/// Main pipeline tick interval (40 Hz — 4x faster than Panorama's 10 Hz `/slot` poll).
const LOOP_TICK_INTERVAL: Duration = Duration::from_millis(25);

/// Optional local settings file stored next to `hdi-helper` (never transmitted off-host).
const LOCAL_SETTINGS_FILENAME: &str = "hdi_settings.toml";

fn resolve_local_settings_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(LOCAL_SETTINGS_FILENAME)))
        .unwrap_or_else(|| PathBuf::from(LOCAL_SETTINGS_FILENAME))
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

struct WorkerContext {
    min_damage: f32,
    sync_offset_ms: i64,
    replays_dir: Option<PathBuf>,
    live_discovery_config: LiveDiscoveryConfig,
}

fn spawn_source_worker(
    ctx: WorkerContext,
) -> (
    Sender<OrchestratorCommand>,
    Receiver<SourceJobResult>,
    thread::JoinHandle<()>,
) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<OrchestratorCommand>();
    let (res_tx, res_rx) = mpsc::channel::<SourceJobResult>();

    let handle = thread::Builder::new()
        .name("hdi-source-worker".to_string())
        .spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                let result = execute_command(&ctx, cmd, &res_tx);
                if res_tx.send(result).is_err() {
                    break;
                }
            }
        })
        .expect("failed to spawn hdi-source-worker thread");

    (cmd_tx, res_rx, handle)
}

fn execute_command(
    ctx: &WorkerContext,
    cmd: OrchestratorCommand,
    progress_tx: &Sender<SourceJobResult>,
) -> SourceJobResult {
    match cmd {
        OrchestratorCommand::IndexReplay { generation, path } => {
            let filename = replay_display_filename(&path);
            let started = Instant::now();
            match ReplayFileAdapter::from_file(&path, ctx.min_damage) {
                Ok(adapter) => {
                    let summary = format_loaded_replay_summary(&adapter, started.elapsed());
                    SourceJobResult::LoadedReplay {
                        generation,
                        signature: None,
                        filename,
                        source: Box::new(adapter),
                        summary,
                    }
                }
                Err(err) => SourceJobResult::Error {
                    generation,
                    signature: None,
                    message: format!("Failed to index replay '{filename}': {err}"),
                },
            }
        }
        OrchestratorCommand::ConnectBroadcast { generation, url } => {
            let live_cfg = LiveSourceConfig::new(&url, ctx.min_damage);
            match LiveSourceTvAdapter::connect(live_cfg) {
                Ok(adapter) => {
                    let label = adapter.broadcast_url().to_string();
                    let summary = format!(
                        "Connected to SourceTV broadcast '{label}' (rolling 30s ring buffer active)."
                    );
                    SourceJobResult::WatchingLive {
                        generation,
                        signature: None,
                        match_id: None,
                        label,
                        source: Box::new(adapter),
                        summary,
                    }
                }
                Err(err) => SourceJobResult::Error {
                    generation,
                    signature: None,
                    message: format!("Failed to connect to broadcast '{url}': {err}"),
                },
            }
        }
        OrchestratorCommand::DiscoverAuto {
            generation,
            roster,
            signature,
        } => discover_auto(ctx, generation, &roster, signature, progress_tx),
    }
}

fn discover_auto(
    ctx: &WorkerContext,
    generation: u64,
    roster: &[Option<u32>; hdi_helper::engine::SLOT_COUNT],
    signature: hdi_helper::orchestrator::RosterSignature,
    progress_tx: &Sender<SourceJobResult>,
) -> SourceJobResult {
    // 1. Check local `replays/*.dem` newest-first (100% offline).
    if let Some(ref dir) = ctx.replays_dir {
        match find_matching_replay(dir, roster) {
            Ok(Some(candidate)) => {
                let filename = replay_display_filename(&candidate.path);
                let _ = progress_tx.send(SourceJobResult::IndexingReplay {
                    generation,
                    filename: filename.clone(),
                });
                let started = Instant::now();
                match ReplayFileAdapter::from_file(&candidate.path, ctx.min_damage) {
                    Ok(adapter) => {
                        let summary = format_loaded_replay_summary(&adapter, started.elapsed());
                        return SourceJobResult::LoadedReplay {
                            generation,
                            signature: Some(signature),
                            filename,
                            source: Box::new(adapter),
                            summary,
                        };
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

    // 2. Fall back to read-only live SourceTV discovery (`api.deadlock-api.com` + `console.log`).
    if let Some(discovered) = discover_live_broadcast(roster, &ctx.live_discovery_config) {
        let origin_label = match discovered.origin {
            DiscoveryOrigin::Api => "api.deadlock-api.com",
            DiscoveryOrigin::ConsoleLog => "console.log",
            DiscoveryOrigin::ExplicitBroadcast => "--broadcast",
        };
        let live_cfg = LiveSourceConfig::from_discovered(&discovered, ctx.min_damage);
        match LiveSourceTvAdapter::connect(live_cfg) {
            Ok(adapter) => {
                let label = adapter.broadcast_url().to_string();
                let summary = format!(
                    "Discovered live match {:?} via {origin_label}: {label} (sync_offset_ms={})",
                    discovered.match_id, ctx.sync_offset_ms
                );
                return SourceJobResult::WatchingLive {
                    generation,
                    signature: Some(signature),
                    match_id: discovered.match_id,
                    label,
                    source: Box::new(adapter),
                    summary,
                };
            }
            Err(err) => {
                eprintln!(
                    "hdi-helper: failed to connect to discovered live broadcast '{}': {err}",
                    discovered.broadcast_url
                );
            }
        }
    }

    SourceJobResult::NotFound {
        generation,
        signature,
    }
}

fn merge_initial_settings(config: &mut Config, settings_path: &Path) -> HighlightSettings {
    if let Some(mut persisted) = HighlightSettings::load_from_path(settings_path) {
        if config.hold_ms == DEFAULT_HOLD_MS {
            config.hold_ms = persisted.hold_ms;
        } else {
            persisted.hold_ms = config.hold_ms;
        }
        if (config.min_damage - DEFAULT_MIN_DAMAGE).abs() < f32::EPSILON {
            config.min_damage = persisted.min_damage as f32;
        } else {
            persisted.min_damage = (config.min_damage.round() as i64)
                .clamp(MIN_DAMAGE_THRESHOLD as i64, MAX_DAMAGE_THRESHOLD as i64)
                as u32;
        }
        persisted.sanitized()
    } else {
        let min_damage_setting = (config.min_damage.round() as i64)
            .clamp(MIN_DAMAGE_THRESHOLD as i64, MAX_DAMAGE_THRESHOLD as i64)
            as u32;
        HighlightSettings {
            hold_ms: config.hold_ms,
            min_damage: min_damage_setting,
            ..HighlightSettings::default()
        }
        .sanitized()
    }
}

fn resolve_auto_replays_dir(
    mode: &LaunchMode,
    config: &Config,
    deadlock_dir: Option<&Path>,
) -> Option<PathBuf> {
    if !matches!(mode, LaunchMode::Auto) {
        return None;
    }
    let dir = deadlock_dir.and_then(resolve_replays_dir).or_else(|| {
        config
            .deadlock_dir
            .as_deref()
            .filter(|dir| dir.is_dir())
            .map(Path::to_path_buf)
    });
    match dir {
        Some(ref d) => {
            log_status(format!(
                "Auto mode: scanning local replays in '{}' and live SourceTV on demand (retry every {}s).",
                d.display(),
                AUTO_SCAN_RETRY_MS / 1000
            ));
        }
        None => {
            log_status(
                "Auto mode: live SourceTV discovery active; pass --deadlock-dir <PATH> or --replay <FILE.dem> for local replays.",
            );
        }
    }
    dir
}

fn run_helper_loop(
    mut config: Config,
    stop_flag: Arc<AtomicBool>,
    status_sink: Arc<StatusSink>,
    gui_mode: bool,
) -> ExitCode {
    let settings_path = resolve_local_settings_path();
    let initial_settings = merge_initial_settings(&mut config, &settings_path);

    let mode = LaunchMode::from_config(&config);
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

    let bridge_state = Arc::new(BridgeState::with_settings(initial_settings));
    let bridge = match BridgeServer::bind(config.port, Arc::clone(&bridge_state)) {
        Ok(server) => server,
        Err(err) => {
            let bind_err_snap = StatusSnapshot::bind_error(config.port, &err, &mode);
            eprintln!("hdi-helper: {}", bind_err_snap.status.headline());
            status_sink.update(bind_err_snap);
            if gui_mode {
                // Keep the status window open so the user can read the port-conflict message
                // and close the window cleanly.
                while !stop_flag.load(Ordering::Acquire) {
                    thread::sleep(LOOP_TICK_INTERVAL);
                }
                return ExitCode::SUCCESS;
            }
            return ExitCode::FAILURE;
        }
    };
    let bound_port = bridge.local_addr().port();
    log_status(format!(
        "Bridge listening on http://{} (127.0.0.1 loopback only)",
        bridge.local_addr()
    ));

    let replays_dir = resolve_auto_replays_dir(&mode, &config, deadlock_dir.as_deref());

    let mut live_discovery_config = LiveDiscoveryConfig::default();
    if let Some(console_log) = deadlock_dir.as_deref().and_then(resolve_console_log_path) {
        live_discovery_config = live_discovery_config.with_console_log_path(console_log);
    }

    // Always decode all qualifying >= 1.0 HP Hero Damage events (or lower if explicitly requested
    // via --min-damage) so the in-game Minimum Hero Damage slider can slide both up and down live
    // without re-indexing replays.
    let (cmd_tx, res_rx, worker_handle) = spawn_source_worker(WorkerContext {
        min_damage: DEFAULT_MIN_DAMAGE.min(config.min_damage),
        sync_offset_ms: config.sync_offset_ms,
        replays_dir,
        live_discovery_config,
    });

    let mut orchestrator = SessionOrchestrator::new(&config, bound_port, resolver);
    if let Some(initial_cmd) = orchestrator.start() {
        match &initial_cmd {
            OrchestratorCommand::IndexReplay { path, .. } => {
                log_status(format!(
                    "Indexing local replay '{}' (100% offline)...",
                    path.display()
                ));
            }
            OrchestratorCommand::ConnectBroadcast { url, .. } => {
                log_status(format!(
                    "Connecting directly to live SourceTV broadcast '{url}' (read-only GET)..."
                ));
            }
            OrchestratorCommand::DiscoverAuto { .. } => {}
        }
        let _ = cmd_tx.send(initial_cmd);
    }
    status_sink.update(orchestrator.status_snapshot().clone());
    log_status("Waiting for Deadlock Spectator heartbeat (Ctrl+C to stop)...");

    let started_at = Instant::now();
    let mut exit_code = ExitCode::SUCCESS;
    let mut last_telemetry_ms: u64 = 0;
    let mut last_telemetry_counts: (u64, u64, u64) = (0, 0, 0);

    while !stop_flag.load(Ordering::Acquire) {
        let wall_time_ms = started_at.elapsed().as_millis().min(u64::MAX as u128) as u64;

        if !gui_mode && wall_time_ms.saturating_sub(last_telemetry_ms) >= 5_000 {
            last_telemetry_ms = wall_time_ms;
            let counts = (
                bridge_state.slot_200_count(),
                bridge_state.slot_404_count(),
                bridge_state.heartbeat_count(),
            );
            if counts != last_telemetry_counts {
                last_telemetry_counts = counts;
                log_status(format!(
                    "Bridge telemetry: /slot 200={}, 404={}, /heartbeat={}",
                    counts.0, counts.1, counts.2
                ));
            }
        }

        while let Ok(job_result) = res_rx.try_recv() {
            let is_fatal_explicit_error = !gui_mode
                && !matches!(orchestrator.mode(), LaunchMode::Auto)
                && matches!(job_result, SourceJobResult::Error { .. });

            let applied = orchestrator.apply_job_result(job_result, &bridge_state, wall_time_ms);
            for line in applied.log_lines {
                log_status(line);
            }
            if applied.status_changed {
                status_sink.update(orchestrator.status_snapshot().clone());
            }
            if !applied.stale_ignored && is_fatal_explicit_error {
                exit_code = ExitCode::FAILURE;
                stop_flag.store(true, Ordering::Release);
                break;
            }
        }

        if stop_flag.load(Ordering::Acquire) {
            break;
        }

        let step = orchestrator.step(&bridge_state, wall_time_ms);
        if let Some(ref updated) = step.step.settings_updated
            && let Err(err) = updated.save_to_path(&settings_path)
        {
            eprintln!(
                "hdi-helper: warning: could not save local settings to '{}': {err}",
                settings_path.display()
            );
        }
        for line in step.log_lines {
            log_status(line);
        }
        if step.status_changed {
            status_sink.update(orchestrator.status_snapshot().clone());
        }
        if let Some(cmd) = step.command {
            let _ = cmd_tx.send(cmd);
        }

        thread::sleep(LOOP_TICK_INTERVAL);
    }

    orchestrator.shutdown();
    drop(cmd_tx);
    bridge.shutdown();
    // Drain any already-queued source results so no background adapter leaks on exit.
    while let Ok(result) = res_rx.try_recv() {
        let _ = orchestrator.apply_job_result(result, &bridge_state, 0);
    }
    drop(worker_handle);
    exit_code
}

fn raw_args_request_console(args: &[std::ffi::OsString]) -> bool {
    args.iter().any(|arg| {
        arg.to_str()
            .is_some_and(|s| matches!(s, "-h" | "--help" | "--headless"))
    })
}

fn main() -> ExitCode {
    let raw_args: Vec<std::ffi::OsString> = env::args_os().skip(1).collect();
    if raw_args_request_console(&raw_args) {
        ui::attach_parent_console_if_needed();
    }

    match Config::load(Some(Path::new("hdi.toml")), &raw_args) {
        Ok(CliOutcome::Help(text)) => {
            ui::attach_parent_console_if_needed();
            print!("{text}");
            ExitCode::SUCCESS
        }
        Ok(CliOutcome::Run(config)) => {
            let mode = LaunchMode::from_config(&config);
            let status_sink =
                Arc::new(StatusSink::new(StatusSnapshot::waiting(config.port, &mode)));
            let stop_flag = Arc::new(AtomicBool::new(false));

            #[cfg(windows)]
            if config.should_use_status_window() {
                let worker_stop = Arc::clone(&stop_flag);
                let worker_sink = Arc::clone(&status_sink);
                let helper_thread = thread::Builder::new()
                    .name("hdi-helper-loop".to_string())
                    .spawn(move || run_helper_loop(config, worker_stop, worker_sink, true))
                    .expect("failed to spawn hdi-helper-loop thread");

                let ui_result = ui::run_status_window(status_sink, Arc::clone(&stop_flag));
                stop_flag.store(true, Ordering::Release);
                let worker_exit = helper_thread.join().unwrap_or(ExitCode::FAILURE);
                if let Err(err) = ui_result {
                    ui::attach_parent_console_if_needed();
                    eprintln!("hdi-helper status window error: {err}");
                    return ExitCode::FAILURE;
                }
                return worker_exit;
            }

            if config.headless {
                ui::attach_parent_console_if_needed();
            }
            run_helper_loop(config, stop_flag, status_sink, false)
        }
        Err(err) => {
            ui::attach_parent_console_if_needed();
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
    use hdi_helper::engine::{HeroDamageEvent, SLOT_COUNT};
    use hdi_helper::orchestrator::{HEARTBEAT_STALE_MS, RosterSignature, SyncSession};
    use hdi_helper::source::SourceKind;

    use super::*;

    fn http_get_status(port: u16, path_and_query: &str) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect bridge");
        let req = format!(
            "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        );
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
            false,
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
        events: Arc<std::sync::Mutex<Vec<HeroDamageEvent>>>,
        shutdown_called: Arc<AtomicBool>,
    }

    impl MatchSource for MockLiveSource {
        fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent> {
            self.events
                .lock()
                .expect("lock mock live events")
                .iter()
                .copied()
                .filter(|e| e.game_time_sec > start_time_sec && e.game_time_sec <= end_time_sec)
                .collect()
        }

        fn advance_cursor(
            &self,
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

        // 1. Auto mode (detach_source_on_stale = true): late-arriving fragment is caught and stale heartbeat detaches.
        let cfg = Config::default();
        let mut session = SyncSession::new(
            &cfg,
            HeroResolver::with_builtin_fallback(),
            Some(Box::new(source)),
            true,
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
            .push(HeroDamageEvent {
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
        assert!(stale.stale_detached_source);
        assert_eq!(stale.active_mask, 0);
        assert!(shutdown_called.load(Ordering::Acquire));

        // 2. Explicit --broadcast mode (detach_source_on_stale = false): stale heartbeat clears highlights without detaching source.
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
            false,
        );
        let _ = session_explicit.step(&bridge_state, 0);
        let stale_explicit = session_explicit.step(&bridge_state, HEARTBEAT_STALE_MS + 10);
        assert!(!stale_explicit.stale_detached_source);
        assert!(!shutdown_explicit.load(Ordering::Acquire));

        server.shutdown();
    }
}
