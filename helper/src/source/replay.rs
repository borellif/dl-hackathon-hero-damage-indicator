//! Local `.dem` replay adapter and fast opening-snapshot roster scanner.
//!
//! Operates **100% offline** with zero outbound network calls:
//! - [`ReplayFileAdapter`] pre-indexes a local `.dem` replay via [`DamageDecoder`]
//!   into a sorted `Vec<(f32, HeroDamageEvent)>` keyed by pause-accurate
//!   `game_time_sec` and serves O(log n) binary-search window queries across
//!   forward/backward seeks, pauses, and `demo_timescale`.
//! - [`find_matching_replay`] scans local `replays/*.dem` files newest-first
//!   using [`DamageDecoder::scan_demo_roster`] so `auto` mode identifies the
//!   active replay from Panorama's `/heartbeat?heroes=...` roster without
//!   full-indexing non-matching `.dem` files.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::damage::{DamageDecoder, DamageStats, ParseDemoError, TEAM_AMBER, TEAM_SAPPHIRE};
use crate::engine::{HeroDamageEvent, SLOT_COUNT};
use crate::source::{MatchSource, SourceKind, SourceMetadata, SourceStatus, from_decoded_event};

/// Standard number of spawned Heroes expected in a 6v6 Deadlock replay opening snapshot.
pub const DEFAULT_REPLAY_ROSTER_SIZE: usize = SLOT_COUNT;

/// Minimum resolved Hero IDs required to allow subset matching when 1–2 Hero
/// names in a 12-player `/heartbeat` roster fail to resolve (for example after
/// a brand-new Hero ships ahead of a built-in table update).
const MIN_PARTIAL_ROSTER_MATCH: usize = 10;

const REPLAYS_SUBPATH: [&str; 3] = ["game", "citadel", "replays"];

/// Result returned when [`find_matching_replay`] identifies a matching local `.dem` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayCandidate {
    /// Filesystem path to the matched `.dem` replay file.
    pub path: PathBuf,
    /// Discovered `(hero_id, team)` roster from the replay's opening snapshot.
    pub roster: Vec<(u32, u8)>,
}

/// Offline `.dem` replay adapter implementing [`MatchSource`].
///
/// Stores all qualifying **Hero Damage** events in a `game_time_sec`-sorted
/// timeline for stateless O(log n) window queries that work identically across
/// normal playback, `demo_timescale`, pauses, and forward/backward seeks.
#[derive(Debug, Clone)]
pub struct ReplayFileAdapter {
    label: String,
    path: Option<PathBuf>,
    roster: Vec<(u32, u8)>,
    stats: DamageStats,
    timeline: Vec<(f32, HeroDamageEvent)>,
    status: SourceStatus,
}

impl ReplayFileAdapter {
    /// Opens and pre-indexes a local `.dem` replay file completely offline.
    pub fn from_file(path: impl AsRef<Path>, min_damage: f32) -> Result<Self, ParseDemoError> {
        let path_ref = path.as_ref();
        let decoder = DamageDecoder::parse_demo_file(path_ref, min_damage)?;
        let label = path_ref
            .file_name()
            .and_then(|name| name.to_str())
            .map_or_else(|| path_ref.display().to_string(), str::to_owned);
        let roster = decoder.roster();
        let stats = decoder.stats();
        let events = decoder
            .into_events()
            .into_iter()
            .map(from_decoded_event)
            .collect();

        Ok(Self::from_events(
            label,
            Some(path_ref.to_path_buf()),
            roster,
            events,
            stats,
        ))
    }

    /// Pre-indexes a seekable `.dem` replay reader completely offline.
    pub fn from_reader<R: Read + Seek>(
        reader: R,
        label: impl Into<String>,
        min_damage: f32,
    ) -> Result<Self, ParseDemoError> {
        let decoder = DamageDecoder::parse_demo_reader(reader, min_damage)?;
        let roster = decoder.roster();
        let stats = decoder.stats();
        let events = decoder
            .into_events()
            .into_iter()
            .map(from_decoded_event)
            .collect();

        Ok(Self::from_events(label, None, roster, events, stats))
    }

    /// Constructs a [`ReplayFileAdapter`] directly from pre-decoded events,
    /// discarding non-finite timestamps and sorting stably by `game_time_sec`.
    #[must_use]
    pub fn from_events(
        label: impl Into<String>,
        path: Option<PathBuf>,
        roster: Vec<(u32, u8)>,
        events: Vec<HeroDamageEvent>,
        stats: DamageStats,
    ) -> Self {
        let mut timeline: Vec<(f32, HeroDamageEvent)> = events
            .into_iter()
            .filter(|ev| ev.game_time_sec.is_finite())
            .map(|ev| (ev.game_time_sec, ev))
            .collect();
        timeline.sort_by(|(a, _), (b, _)| a.total_cmp(b));

        Self {
            label: label.into(),
            path,
            roster,
            stats,
            timeline,
            status: SourceStatus::Ready,
        }
    }

    /// Returns the sorted `(game_time_sec, HeroDamageEvent)` timeline slice.
    #[must_use]
    pub fn timeline(&self) -> &[(f32, HeroDamageEvent)] {
        &self.timeline
    }

    /// Returns the total number of indexed **Hero Damage** events.
    #[must_use]
    pub fn len(&self) -> usize {
        self.timeline.len()
    }

    /// Returns `true` if no qualifying **Hero Damage** events were indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.timeline.is_empty()
    }

    /// Returns the discovered `(hero_id, team)` roster from this replay.
    #[must_use]
    pub fn roster(&self) -> &[(u32, u8)] {
        &self.roster
    }

    /// Returns the decode statistics accumulated while indexing this replay.
    #[must_use]
    pub const fn stats(&self) -> DamageStats {
        self.stats
    }

    /// Returns the filesystem path of this replay, if loaded from disk.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
}

impl MatchSource for ReplayFileAdapter {
    fn events_in_window(&self, start_time_sec: f32, end_time_sec: f32) -> Vec<HeroDamageEvent> {
        if self.status != SourceStatus::Ready
            || !start_time_sec.is_finite()
            || !end_time_sec.is_finite()
            || end_time_sec <= start_time_sec
        {
            return Vec::new();
        }

        // Half-open window (start_time_sec, end_time_sec]:
        // `lo` is the first entry strictly greater than `start_time_sec`,
        // `hi` is the first entry strictly greater than `end_time_sec`.
        let lo = self.timeline.partition_point(|(t, _)| *t <= start_time_sec);
        let hi = self.timeline.partition_point(|(t, _)| *t <= end_time_sec);
        self.timeline[lo..hi].iter().map(|(_, ev)| *ev).collect()
    }

    fn status(&self) -> SourceStatus {
        self.status.clone()
    }

    fn metadata(&self) -> SourceMetadata {
        SourceMetadata {
            kind: SourceKind::Replay,
            label: self.label.clone(),
            path: self.path.clone(),
            roster: self.roster.clone(),
            total_events: self.timeline.len(),
        }
    }

    fn shutdown(&mut self) {
        self.status = SourceStatus::Ended;
    }
}

/// Resolves the `game/citadel/replays` directory from a Deadlock installation
/// root (or accepts a `replays` directory directly).
#[must_use]
pub fn resolve_replays_dir(root: &Path) -> Option<PathBuf> {
    let mut standard = root.to_path_buf();
    for segment in REPLAYS_SUBPATH {
        standard.push(segment);
    }
    if standard.is_dir() {
        return Some(standard);
    }

    if root
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("replays"))
        && root.is_dir()
    {
        return Some(root.to_path_buf());
    }

    None
}

/// Checks whether a live Panorama `/heartbeat` 12-slot Hero roster matches a
/// replay's discovered `(hero_id, team)` roster.
///
/// Matches team partitions (`slots 0..6` vs `slots 6..12`) against
/// `(TEAM_AMBER, TEAM_SAPPHIRE)` in either left/right orientation so team-order
/// swaps never break matching while preventing false positives when the same
/// Heroes appear on different teams.
#[must_use]
pub fn rosters_match(
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    demo_roster: &[(u32, u8)],
) -> bool {
    let mut hb_left = BTreeSet::new();
    let mut hb_right = BTreeSet::new();
    for &id in &heartbeat_roster[..SLOT_COUNT / 2] {
        if let Some(hero_id) = id {
            hb_left.insert(hero_id);
        }
    }
    for &id in &heartbeat_roster[SLOT_COUNT / 2..] {
        if let Some(hero_id) = id {
            hb_right.insert(hero_id);
        }
    }

    let hb_total = hb_left.len() + hb_right.len();
    if hb_total == 0 || !hb_left.is_disjoint(&hb_right) {
        return false;
    }

    let mut demo_amber = BTreeSet::new();
    let mut demo_sapphire = BTreeSet::new();
    for &(hero_id, team) in demo_roster {
        if hero_id == 0 {
            continue;
        }
        match team {
            TEAM_AMBER => {
                demo_amber.insert(hero_id);
            }
            TEAM_SAPPHIRE => {
                demo_sapphire.insert(hero_id);
            }
            _ => {}
        }
    }

    let demo_total = demo_amber.len() + demo_sapphire.len();
    if demo_total == 0 || !demo_amber.is_disjoint(&demo_sapphire) {
        return false;
    }

    let exact_match = (hb_left == demo_amber && hb_right == demo_sapphire)
        || (hb_left == demo_sapphire && hb_right == demo_amber);
    if exact_match {
        return true;
    }

    // Allow partial resolution fallback when a full 12-Hero match has 1–2
    // unrecognized localized Hero names in `/heartbeat`.
    if demo_total == SLOT_COUNT && hb_total >= MIN_PARTIAL_ROSTER_MATCH {
        let subset_normal = hb_left.is_subset(&demo_amber) && hb_right.is_subset(&demo_sapphire);
        let subset_swapped = hb_left.is_subset(&demo_sapphire) && hb_right.is_subset(&demo_amber);
        return subset_normal || subset_swapped;
    }

    false
}

/// Scans `replays_dir` for `.dem` files ordered newest-first by modification
/// time and returns the first replay whose opening-snapshot Hero roster matches
/// `heartbeat_roster`.
///
/// Unreadable, corrupt, or non-matching `.dem` files are skipped gracefully
/// without full-indexing them.
pub fn find_matching_replay(
    replays_dir: &Path,
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
) -> io::Result<Option<ReplayCandidate>> {
    find_matching_replay_with_scanner(replays_dir, heartbeat_roster, |path| {
        DamageDecoder::scan_demo_roster(path, DEFAULT_REPLAY_ROSTER_SIZE)
    })
}

fn find_matching_replay_with_scanner<F, E>(
    replays_dir: &Path,
    heartbeat_roster: &[Option<u32>; SLOT_COUNT],
    mut scan_roster: F,
) -> io::Result<Option<ReplayCandidate>>
where
    F: FnMut(&Path) -> Result<Vec<(u32, u8)>, E>,
{
    if heartbeat_roster.iter().all(Option::is_none) {
        return Ok(None);
    }

    let candidates = list_dem_files_newest_first(replays_dir)?;
    for path in candidates {
        let Ok(roster) = scan_roster(&path) else {
            continue;
        };
        if rosters_match(heartbeat_roster, &roster) {
            return Ok(Some(ReplayCandidate { path, roster }));
        }
    }

    Ok(None)
}

fn list_dem_files_newest_first(replays_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    for entry_res in fs::read_dir(replays_dir)? {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        if !is_dem_file(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        entries.push((modified, path));
    }

    // Sort newest-first by mtime, breaking ties deterministically by filename descending.
    entries.sort_by(|(mtime_a, path_a), (mtime_b, path_b)| {
        mtime_b
            .cmp(mtime_a)
            .then_with(|| path_b.file_name().cmp(&path_a.file_name()))
    });

    Ok(entries.into_iter().map(|(_, path)| path).collect())
}

fn is_dem_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dem"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs::{self, File};
    use std::io::Write;
    use std::time::{Duration, Instant, SystemTime};

    use tempfile::tempdir;

    use super::*;
    use crate::config::Config;
    use crate::damage::DEFAULT_MIN_DAMAGE;
    use crate::engine::{HeartbeatSnapshot, HighlightEngine};

    const DEFAULT_REPLAY_135966048: &str = "/mnt/c/Program Files (x86)/Steam/steamapps/common/Deadlock/game/citadel/replays/135966048.dem";

    fn event(game_time_sec: f32, victim_hero_id: u32, damage_total: f32) -> HeroDamageEvent {
        HeroDamageEvent {
            game_time_sec,
            victim_hero_id,
            damage_total,
        }
    }

    fn roster_from_teams(left: &[u32], right: &[u32]) -> [Option<u32>; SLOT_COUNT] {
        let mut out = [None; SLOT_COUNT];
        for (idx, &hero_id) in left.iter().take(6).enumerate() {
            out[idx] = Some(hero_id);
        }
        for (idx, &hero_id) in right.iter().take(6).enumerate() {
            out[6 + idx] = Some(hero_id);
        }
        out
    }

    fn demo_roster_from_teams(amber: &[u32], sapphire: &[u32]) -> Vec<(u32, u8)> {
        let mut out: Vec<(u32, u8)> = amber
            .iter()
            .map(|&id| (id, TEAM_AMBER))
            .chain(sapphire.iter().map(|&id| (id, TEAM_SAPPHIRE)))
            .collect();
        out.sort_by_key(|&(id, _)| id);
        out
    }

    #[test]
    fn timeline_window_queries_exact_boundaries_empty_and_simultaneous() {
        // Deliberately unsorted events plus simultaneous teamfight hits and a non-finite entry.
        let adapter = ReplayFileAdapter::from_events(
            "synthetic.dem",
            None,
            demo_roster_from_teams(&[1, 2, 3, 4, 6, 7], &[8, 10, 11, 12, 13, 14]),
            vec![
                event(120.0, 2, 35.0),
                event(10.0, 1, 15.0),
                event(f32::NAN, 3, 20.0),
                event(120.0, 4, 42.0),
                event(120.0, 8, 55.0),
                event(50.5, 6, 12.0),
                event(f32::INFINITY, 7, 10.0),
                event(0.0, 10, 25.0),
            ],
            DamageStats::default(),
        );

        assert_eq!(adapter.status(), SourceStatus::Ready);
        assert_eq!(adapter.len(), 6);
        assert!(!adapter.is_empty());
        assert_eq!(adapter.metadata().kind, SourceKind::Replay);
        assert_eq!(adapter.metadata().label, "synthetic.dem");
        assert_eq!(adapter.metadata().total_events, 6);

        // Verify sorted order with simultaneous events preserved in original relative order.
        let times: Vec<f32> = adapter.timeline().iter().map(|(t, _)| *t).collect();
        assert_eq!(times, vec![0.0, 10.0, 50.5, 120.0, 120.0, 120.0]);

        // Exact half-open (start, end] boundaries:
        // Event at 0.0 is captured by (-0.001, 0.0] and excluded from (0.0, 10.0].
        assert_eq!(
            adapter.events_in_window(-0.001, 0.0),
            vec![event(0.0, 10, 25.0)]
        );
        assert_eq!(
            adapter.events_in_window(0.0, 10.0),
            vec![event(10.0, 1, 15.0)]
        );
        assert!(adapter.events_in_window(10.0, 50.49).is_empty());
        assert_eq!(
            adapter.events_in_window(10.0, 50.5),
            vec![event(50.5, 6, 12.0)]
        );

        // Simultaneous teamfight ticks at t = 120.0: all 3 returned once, zero duplicates after.
        let teamfight = adapter.events_in_window(119.5, 120.0);
        assert_eq!(
            teamfight,
            vec![
                event(120.0, 2, 35.0),
                event(120.0, 4, 42.0),
                event(120.0, 8, 55.0),
            ]
        );
        assert!(adapter.events_in_window(120.0, 125.0).is_empty());

        // Empty / invalid windows.
        assert!(adapter.events_in_window(100.0, 100.0).is_empty());
        assert!(adapter.events_in_window(120.0, 10.0).is_empty());
        assert!(adapter.events_in_window(-10.0, -1.0).is_empty());
        assert!(adapter.events_in_window(200.0, 300.0).is_empty());
        assert!(adapter.events_in_window(f32::NAN, 10.0).is_empty());
        assert!(adapter.events_in_window(0.0, f32::INFINITY).is_empty());
    }

    #[test]
    fn forward_and_backward_seeks_pause_and_shutdown_have_no_stale_leakage() {
        let mut adapter = ReplayFileAdapter::from_events(
            "seek-test.dem",
            None,
            demo_roster_from_teams(&[1, 2, 3, 4, 6, 7], &[8, 10, 11, 12, 13, 14]),
            vec![
                event(30.2, 1, 25.0),
                event(120.1, 2, 30.0),
                event(300.3, 3, 40.0),
            ],
            DamageStats::default(),
        );

        let roster = roster_from_teams(&[1, 2, 3, 4, 6, 7], &[8, 10, 11, 12, 13, 14]);
        let mut engine = HighlightEngine::new(&Config::default());

        // Normal playback at 120s.
        engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(120.0),
            wall_time_ms: 1_000,
            roster_hero_ids: roster,
            dead_mask: 0,
        });
        let hits = adapter.events_in_window(119.999, 120.2);
        assert_eq!(hits, vec![event(120.1, 2, 30.0)]);
        assert_eq!(engine.update(1_200, &hits), 1 << 1);

        // Backward seek to 30.0s: clears slot 1 immediately; querying around 30.2s returns slot 0 cleanly.
        let back_seek = engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(30.0),
            wall_time_ms: 1_300,
            roster_hero_ids: roster,
            dead_mask: 0,
        });
        assert!(back_seek.seek_detected);
        assert_eq!(back_seek.active_mask, 0);

        let back_hits = adapter.events_in_window(29.999, 30.3);
        assert_eq!(back_hits, vec![event(30.2, 1, 25.0)]);
        assert_eq!(engine.update(1_600, &back_hits), 1 << 0);

        // Pause at 30.0s: zero-width window returns empty and highlight expires cleanly after 1000 ms.
        assert!(adapter.events_in_window(30.3, 30.3).is_empty());
        assert_eq!(engine.evaluate_mask(2_500), 0);

        // Forward seek to 300.0s: query returns only 300.3s event with zero stale events from 30s/120s.
        let fwd_seek = engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(300.0),
            wall_time_ms: 3_000,
            roster_hero_ids: roster,
            dead_mask: 0,
        });
        assert!(fwd_seek.seek_detected);
        assert_eq!(fwd_seek.active_mask, 0);

        let fwd_hits = adapter.events_in_window(299.999, 300.4);
        assert_eq!(fwd_hits, vec![event(300.3, 3, 40.0)]);
        assert_eq!(engine.update(3_400, &fwd_hits), 1 << 2);

        // Shutdown marks source Ended and suppresses further queries idempotently.
        adapter.shutdown();
        adapter.shutdown();
        assert_eq!(adapter.status(), SourceStatus::Ended);
        assert!(adapter.events_in_window(0.0, 500.0).is_empty());
    }

    #[test]
    fn rosters_match_handles_exact_swapped_teams_and_partial_resolution() {
        let amber = [1, 2, 3, 4, 6, 7];
        let sapphire = [8, 10, 11, 12, 13, 14];
        let demo = demo_roster_from_teams(&amber, &sapphire);

        // Exact orientation and swapped team orientation both match.
        assert!(rosters_match(&roster_from_teams(&amber, &sapphire), &demo));
        assert!(rosters_match(&roster_from_teams(&sapphire, &amber), &demo));

        // Same 12 Heroes with swapped team memberships must NOT match.
        let wrong_partition = roster_from_teams(&[1, 2, 3, 4, 6, 8], &[7, 10, 11, 12, 13, 14]);
        assert!(!rosters_match(&wrong_partition, &demo));

        // Different Hero roster must NOT match.
        let different_match = roster_from_teams(&[1, 2, 3, 4, 6, 15], &[8, 10, 11, 12, 13, 14]);
        assert!(!rosters_match(&different_match, &demo));

        // 11 of 12 Heroes resolved (1 unrecognized localized name) still matches cleanly.
        let mut eleven_resolved = roster_from_teams(&amber, &sapphire);
        eleven_resolved[4] = None;
        assert!(rosters_match(&eleven_resolved, &demo));

        // Fewer than 10 resolved Heroes in a 12-Hero match does not falsely match.
        let mut nine_resolved = roster_from_teams(&amber, &sapphire);
        nine_resolved[0] = None;
        nine_resolved[1] = None;
        nine_resolved[6] = None;
        assert!(!rosters_match(&nine_resolved, &demo));

        // Empty heartbeat roster never matches.
        assert!(!rosters_match(&[None; SLOT_COUNT], &demo));
    }

    #[test]
    fn opening_snapshot_scan_selects_newest_matching_and_skips_corrupt_files() {
        let dir = tempdir().expect("tempdir");
        let base_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let target_amber = [1, 2, 3, 4, 6, 7];
        let target_sapphire = [8, 10, 11, 12, 13, 14];
        let other_amber = [15, 16, 17, 18, 19, 20];
        let other_sapphire = [25, 27, 31, 35, 50, 52];

        let target_hb = roster_from_teams(&target_amber, &target_sapphire);
        let target_demo_roster = demo_roster_from_teams(&target_amber, &target_sapphire);
        let other_demo_roster = demo_roster_from_teams(&other_amber, &other_sapphire);

        let files = [
            ("corrupt_newest.dem", 400u64, b"NOT_A_VALID_DEMO".as_slice()),
            ("other_match.dem", 300, b"OTHER_MATCH".as_slice()),
            ("matching_newer.dem", 200, b"MATCH_NEWER".as_slice()),
            ("matching_older.dem", 100, b"MATCH_OLDER".as_slice()),
            ("ignored_notes.txt", 500, b"not a dem".as_slice()),
        ];

        for (name, offset_secs, bytes) in files {
            let path = dir.path().join(name);
            let mut file = File::create(&path).expect("create fixture");
            file.write_all(bytes).expect("write fixture");
            file.set_modified(base_time + Duration::from_secs(offset_secs))
                .expect("set mtime");
        }

        // Subdirectory named with `.dem` must be ignored.
        fs::create_dir(dir.path().join("folder.dem")).expect("create dir");

        let scanned = RefCell::new(Vec::new());
        let matched = find_matching_replay_with_scanner(dir.path(), &target_hb, |path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            scanned.borrow_mut().push(name.clone());

            match name.as_str() {
                "corrupt_newest.dem" => Err("corrupt header"),
                "other_match.dem" => Ok(other_demo_roster.clone()),
                "matching_newer.dem" | "matching_older.dem" => Ok(target_demo_roster.clone()),
                _ => Err("unexpected file"),
            }
        })
        .expect("scan succeeds");

        let candidate = matched.expect("should match matching_newer.dem");
        assert_eq!(
            candidate.path.file_name().and_then(|n| n.to_str()),
            Some("matching_newer.dem")
        );
        assert_eq!(candidate.roster, target_demo_roster);

        // Verify strict newest-first order and early exit before touching matching_older.dem.
        assert_eq!(
            scanned.into_inner(),
            vec![
                "corrupt_newest.dem",
                "other_match.dem",
                "matching_newer.dem",
            ]
        );

        // Real DamageDecoder::scan_demo_roster gracefully skips corrupt files and returns Ok(None).
        let corrupt_only = tempdir().expect("tempdir");
        fs::write(corrupt_only.path().join("broken.dem"), b"BROKEN_MAGIC").expect("write broken");
        let none_found = find_matching_replay(corrupt_only.path(), &target_hb)
            .expect("corrupt .dem should be skipped cleanly");
        assert!(none_found.is_none());
    }

    #[test]
    fn resolve_replays_dir_handles_deadlock_root_and_direct_replays_dir() {
        let dir = tempdir().expect("tempdir");
        let nested = dir.path().join("game").join("citadel").join("replays");
        fs::create_dir_all(&nested).expect("create replays dir");

        assert_eq!(resolve_replays_dir(dir.path()), Some(nested.clone()));
        assert_eq!(resolve_replays_dir(&nested), Some(nested));
        assert_eq!(resolve_replays_dir(&dir.path().join("missing")), None);
    }

    #[test]
    #[ignore = "requires local Deadlock build-6895 replay 135966048.dem (or HDI_TEST_REPLAY / HDI_REPLAY_PATH)"]
    fn integration_real_replay_135966048_preindex_and_opening_snapshot_scan() {
        let replay_path = PathBuf::from(
            std::env::var("HDI_TEST_REPLAY")
                .or_else(|_| std::env::var("HDI_REPLAY_PATH"))
                .unwrap_or_else(|_| DEFAULT_REPLAY_135966048.to_owned()),
        );

        let start_full = Instant::now();
        let adapter = ReplayFileAdapter::from_file(&replay_path, DEFAULT_MIN_DAMAGE)
            .unwrap_or_else(|err| panic!("failed to index '{}': {err}", replay_path.display()));
        let full_elapsed = start_full.elapsed();

        assert_eq!(adapter.stats().decode_errors, 0, "expected 0 decode errors");
        assert_eq!(
            adapter.len(),
            17_497,
            "expected verified 17,497 qualifying Hero Damage events in 135966048.dem"
        );
        assert_eq!(adapter.roster().len(), 12, "expected 12 Heroes");

        // Verify sorted monotonic timeline and complete partitioning across 1s windows.
        let timeline = adapter.timeline();
        for pair in timeline.windows(2) {
            assert!(
                pair[0].0 <= pair[1].0,
                "timeline must be sorted: {} > {}",
                pair[0].0,
                pair[1].0
            );
        }

        let min_t = timeline.first().expect("non-empty").0;
        let max_t = timeline.last().expect("non-empty").0;
        let mut cursor = min_t - 1.0;
        let mut partitioned_count = 0usize;
        while cursor < max_t {
            let next = cursor + 1.0;
            partitioned_count += adapter.events_in_window(cursor, next).len();
            cursor = next;
        }
        assert_eq!(
            partitioned_count,
            adapter.len(),
            "contiguous half-open windows must cover every event exactly once"
        );

        // Verify backward and forward seek queries match direct slice lookup.
        let late_window = adapter.events_in_window(1800.0, 1810.0);
        let early_window = adapter.events_in_window(120.0, 130.0);
        let late_window_again = adapter.events_in_window(1800.0, 1810.0);
        assert_eq!(late_window, late_window_again);
        assert!(!early_window.is_empty() || !late_window.is_empty());

        // Verify opening-snapshot scan is dramatically faster than full parse and matches the roster.
        let amber: Vec<u32> = adapter
            .roster()
            .iter()
            .filter_map(|&(id, team)| (team == TEAM_AMBER).then_some(id))
            .collect();
        let sapphire: Vec<u32> = adapter
            .roster()
            .iter()
            .filter_map(|&(id, team)| (team == TEAM_SAPPHIRE).then_some(id))
            .collect();
        let heartbeat_roster = roster_from_teams(&amber, &sapphire);

        let start_scan = Instant::now();
        let scanned_roster =
            DamageDecoder::scan_demo_roster(&replay_path, DEFAULT_REPLAY_ROSTER_SIZE)
                .expect("opening snapshot scan must succeed");
        let scan_elapsed = start_scan.elapsed();

        assert!(rosters_match(&heartbeat_roster, &scanned_roster));
        assert!(
            scan_elapsed < full_elapsed,
            "opening snapshot scan ({scan_elapsed:?}) should be faster than full index ({full_elapsed:?})"
        );

        if let Some(replays_dir) = replay_path.parent() {
            let found = find_matching_replay(replays_dir, &heartbeat_roster)
                .expect("find_matching_replay must succeed")
                .expect("135966048.dem must be discovered by roster scan");
            assert_eq!(found.path, replay_path);
        }
    }
}
