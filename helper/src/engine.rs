//! Pure, I/O-free **Highlight Engine** state machine.
//!
//! Translates incoming **Hero Damage** events and Panorama `/heartbeat`
//! clock/roster/death snapshots into the 12-slot **Portrait Highlight** active
//! bitmask (`0..12`), enforcing all timing and edge-case rules without any
//! HTTP, filesystem, threading, wall-clock syscalls, or `haste` dependencies.

use std::collections::BTreeMap;

use crate::config::Config;

/// Number of top-bar Hero portrait slots in Deadlock (`0..12`).
pub const SLOT_COUNT: usize = 12;

/// Bitmask covering all 12 valid top-bar portrait slots (`bits 0..12`).
pub const ALL_SLOTS_MASK: u16 = (1u16 << SLOT_COUNT) - 1;

/// Maximum sub-second interpolation advance (in ms) while `#GameTime` has not
/// yet ticked to the next integer second. Clamping below `1000` ms ensures a
/// stalled/paused clock never extrapolates into subsequent seconds.
const MAX_SUBSECOND_INTERP_MS: u64 = 999;

/// Extra forward-jump allowance (in ms) beyond scaled wall-clock progression
/// before classifying a `#GameTime` increase as a replay seek.
const FORWARD_SEEK_JITTER_MS: i64 = 2_000;

/// Maximum normal playback speed multiplier tolerated before treating a
/// forward `#GameTime` jump as a replay seek (accommodates `2x` playback and
/// integer-second heartbeat quantization without masking real scrubs).
const FORWARD_SEEK_MAX_RATE: i64 = 2;

/// Canonical qualifying **Hero Damage** event consumed by [`HighlightEngine`].
///
/// Emitted by the Damage Decoder (`damage.rs`) and Match Source adapters
/// (`source/`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroDamageEvent {
    /// Pause-accurate match timestamp in seconds (`#GameTime` scale).
    pub game_time_sec: f32,
    /// Victim Hero ID (`m_nHeroID`) matching entries in [`HeartbeatSnapshot::roster_hero_ids`].
    pub victim_hero_id: u32,
    /// Total enemy Hero damage dealt (`health_lost + damage_absorbed`).
    pub damage_total: f32,
}

/// Snapshot of Panorama `/heartbeat` state with caller-injected monotonic wall time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeartbeatSnapshot {
    /// Parsed `#GameTime` in seconds (`None` or `< 0.0` indicates pre-game / inactive clock).
    pub clock_sec: Option<f32>,
    /// Monotonic wall-clock timestamp in milliseconds injected by the caller.
    pub wall_time_ms: u64,
    /// Hero ID currently displayed in each top-bar slot (`0..12`).
    pub roster_hero_ids: [Option<u32>; SLOT_COUNT],
    /// Bitmask of dead top-bar slots (bit `i` set means slot `i` has `.Dead`).
    pub dead_mask: u16,
}

/// Result returned by [`HighlightEngine::apply_heartbeat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatOutcome {
    /// Active 12-slot **Portrait Highlight** bitmask (`0..=0x0FFF`) at `snapshot.wall_time_ms`.
    pub active_mask: u16,
    /// `true` when this heartbeat triggered a replay seek reset (forward or backward jump).
    pub seek_detected: bool,
}

#[derive(Debug, Clone, Copy)]
struct ClockAnchor {
    /// Raw `#GameTime` (ms) that established the current sub-second interpolation anchor.
    raw_ms: i64,
    /// Caller `wall_time_ms` when `raw_ms` was first observed.
    anchor_wall_ms: u64,
    /// Caller `wall_time_ms` of the most recent heartbeat.
    last_heartbeat_wall_ms: u64,
}

impl ClockAnchor {
    fn new(raw_ms: i64, wall_time_ms: u64) -> Self {
        Self {
            raw_ms,
            anchor_wall_ms: wall_time_ms,
            last_heartbeat_wall_ms: wall_time_ms,
        }
    }

    fn is_seek(&self, new_raw_ms: i64, wall_time_ms: u64) -> bool {
        if new_raw_ms < self.raw_ms {
            // Backward jump in #GameTime -> replay seek backward.
            return true;
        }
        if new_raw_ms > self.raw_ms {
            let delta_clock_ms = new_raw_ms.saturating_sub(self.raw_ms);
            let delta_wall_ms = wall_time_ms.saturating_sub(self.last_heartbeat_wall_ms);
            let max_normal_advance_ms = (delta_wall_ms.min(i64::MAX as u64 / 4) as i64)
                .saturating_mul(FORWARD_SEEK_MAX_RATE)
                .saturating_add(FORWARD_SEEK_JITTER_MS);
            // Forward jump beyond normal playback progression -> replay seek forward.
            return delta_clock_ms > max_normal_advance_ms;
        }
        false
    }

    /// Advances the anchor with a new valid `#GameTime` heartbeat.
    ///
    /// Returns `(next_anchor, seek_detected)`.
    fn advance(self, new_raw_ms: i64, wall_time_ms: u64) -> (Self, bool) {
        if self.is_seek(new_raw_ms, wall_time_ms) {
            (Self::new(new_raw_ms, wall_time_ms), true)
        } else if new_raw_ms > self.raw_ms {
            // Normal forward #GameTime tick transition: re-anchor sub-second interpolation.
            (Self::new(new_raw_ms, wall_time_ms), false)
        } else {
            // #GameTime unchanged: preserve anchor for sub-second interpolation / pause expiry.
            (
                Self {
                    last_heartbeat_wall_ms: wall_time_ms,
                    ..self
                },
                false,
            )
        }
    }

    /// Returns the anchor's shifted `#GameTime` (ms) at `anchor_wall_ms`.
    fn effective_anchor_ms(&self, sync_offset_ms: i64) -> i64 {
        self.raw_ms.saturating_add(sync_offset_ms)
    }

    /// Returns the interpolated, `sync_offset_ms`-shifted match time (ms) at `wall_time_ms`.
    fn effective_time_ms(&self, wall_time_ms: u64, sync_offset_ms: i64) -> i64 {
        let elapsed_ms = wall_time_ms
            .saturating_sub(self.anchor_wall_ms)
            .min(MAX_SUBSECOND_INTERP_MS) as i64;
        self.raw_ms
            .saturating_add(elapsed_ms)
            .saturating_add(sync_offset_ms)
    }

    /// Computes the wall-clock expiration timestamp for an event at `event_game_time_ms`,
    /// or `None` if its hold window has already elapsed by `wall_time_ms`.
    fn event_expiry_wall_ms(
        &self,
        event_game_time_ms: i64,
        wall_time_ms: u64,
        sync_offset_ms: i64,
        hold_ms: u64,
    ) -> Option<u64> {
        let anchor_effective_ms = (self.raw_ms as i128) + (sync_offset_ms as i128);
        let delta_from_anchor_ms = (event_game_time_ms as i128) - anchor_effective_ms;
        let expires_at_i128 =
            (self.anchor_wall_ms as i128) + delta_from_anchor_ms + (hold_ms as i128);

        if expires_at_i128 > wall_time_ms as i128 {
            Some(expires_at_i128.min(u64::MAX as i128) as u64)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PendingEvent {
    game_time_ms: i64,
    victim_hero_id: u32,
    damage_total: f32,
}

/// Pure, deterministic state machine computing the 12-slot **Portrait Highlight** bitmask.
///
/// # Clock & `sync_offset_ms` Convention
///
/// Between 1-second `#GameTime` ticks, the engine linearly interpolates match time
/// from the most recent `#GameTime` transition anchor (clamped to `+999` ms so a
/// paused clock never extrapolates into future seconds), then applies `sync_offset_ms`:
///
/// ```text
/// effective_game_time_ms = raw_ms + min(wall_time_ms - anchor_wall_ms, 999) + sync_offset_ms
/// ```
///
/// - Positive `sync_offset_ms` shifts the engine clock *forward* (events at `T` activate
///   earlier relative to raw `#GameTime`).
/// - Negative `sync_offset_ms` shifts the engine clock *backward* (events at `T` activate
///   later relative to raw `#GameTime`).
#[derive(Debug, Clone)]
pub struct HighlightEngine {
    min_damage: f32,
    hold_ms: u64,
    sync_offset_ms: i64,
    clock: Option<ClockAnchor>,
    seek_floor_ms: Option<i64>,
    roster_hero_ids: [Option<u32>; SLOT_COUNT],
    dead_mask: u16,
    /// Active highlight expiry timestamps (`wall_time_ms`) keyed by `victim_hero_id`
    /// so mid-match Hero/lane swaps automatically remap active highlights to the new slot.
    active_until_ms: BTreeMap<u32, u64>,
    /// Qualifying events buffered until `effective_game_time_ms` reaches them.
    pending_events: Vec<PendingEvent>,
}

impl HighlightEngine {
    /// Creates a new [`HighlightEngine`] configured from [`Config`].
    pub fn new(config: &Config) -> Self {
        Self {
            min_damage: config.min_damage,
            hold_ms: config.hold_ms,
            sync_offset_ms: config.sync_offset_ms,
            clock: None,
            seek_floor_ms: None,
            roster_hero_ids: [None; SLOT_COUNT],
            dead_mask: 0,
            active_until_ms: BTreeMap::new(),
            pending_events: Vec::new(),
        }
    }

    /// Clears all active highlights and buffered future events without altering
    /// configuration or the current clock anchor.
    pub fn clear(&mut self) {
        self.active_until_ms.clear();
        self.pending_events.clear();
    }

    /// Returns the current live highlight hold duration in milliseconds.
    #[must_use]
    pub const fn hold_ms(&self) -> u64 {
        self.hold_ms
    }

    /// Updates the live highlight hold duration in milliseconds without resetting
    /// active highlights or requiring a helper restart.
    pub fn set_hold_ms(&mut self, hold_ms: u64) {
        self.hold_ms = hold_ms;
    }

    /// Returns the current live minimum **Hero Damage** threshold in HP + shield points.
    #[must_use]
    pub const fn min_damage(&self) -> f32 {
        self.min_damage
    }

    /// Updates the live minimum **Hero Damage** threshold without resetting
    /// buffered events or requiring a helper restart. Non-finite or negative
    /// values are ignored.
    pub fn set_min_damage(&mut self, min_damage: f32) {
        if min_damage.is_finite() && min_damage >= 0.0 {
            self.min_damage = min_damage;
        }
    }

    /// Applies a Panorama `/heartbeat` snapshot, updating roster slots, `.Dead` mask,
    /// sub-second `#GameTime` anchor, and seek/pre-game state.
    pub fn apply_heartbeat(&mut self, snapshot: HeartbeatSnapshot) -> HeartbeatOutcome {
        self.roster_hero_ids = snapshot.roster_hero_ids;
        self.dead_mask = snapshot.dead_mask & ALL_SLOTS_MASK;
        self.clear_dead_slot_highlights();

        let valid_clock_ms = snapshot
            .clock_sec
            .filter(|&sec| sec.is_finite() && sec >= 0.0)
            .and_then(sec_to_ms);

        let Some(new_raw_ms) = valid_clock_ms else {
            // Pre-game (< 0.0) or missing clock: clear active highlights while keeping
            // buffered `>= 0.0` events so pre-decoded match events fire cleanly at 0:00+.
            self.clock = None;
            self.seek_floor_ms = None;
            self.active_until_ms.clear();
            return HeartbeatOutcome {
                active_mask: 0,
                seek_detected: false,
            };
        };

        let (next_clock, seek_detected) = match self.clock {
            None => (ClockAnchor::new(new_raw_ms, snapshot.wall_time_ms), false),
            Some(prev) => prev.advance(new_raw_ms, snapshot.wall_time_ms),
        };

        if seek_detected {
            self.clear();
            self.seek_floor_ms = Some(next_clock.effective_anchor_ms(self.sync_offset_ms));
        }
        self.clock = Some(next_clock);

        let active_mask = self.evaluate_mask(snapshot.wall_time_ms);
        HeartbeatOutcome {
            active_mask,
            seek_detected,
        }
    }

    /// Ingests a single [`HeroDamageEvent`].
    ///
    /// Events with non-finite fields, negative damage, negative pre-game timestamps,
    /// or timestamps earlier than the active post-seek floor are ignored.
    /// Filtering against `min_damage` happens at evaluation time so live threshold
    /// changes (raising or lowering the slider mid-replay) apply immediately without
    /// re-indexing buffered events.
    pub fn ingest_event(&mut self, event: HeroDamageEvent) {
        if !event.damage_total.is_finite() || event.damage_total < 0.0 {
            return;
        }
        if !event.game_time_sec.is_finite() || event.game_time_sec < 0.0 {
            return;
        }
        let Some(game_time_ms) = sec_to_ms(event.game_time_sec) else {
            return;
        };
        if self.seek_floor_ms.is_some_and(|floor| game_time_ms < floor) {
            return;
        }

        self.pending_events.push(PendingEvent {
            game_time_ms,
            victim_hero_id: event.victim_hero_id,
            damage_total: event.damage_total,
        });
    }

    /// Ingests a batch of [`HeroDamageEvent`]s.
    pub fn ingest_events(&mut self, events: &[HeroDamageEvent]) {
        for &event in events {
            self.ingest_event(event);
        }
    }

    /// Convenience helper that ingests `events` and returns the active 12-slot
    /// bitmask evaluated at `wall_time_ms`.
    pub fn update(&mut self, wall_time_ms: u64, events: &[HeroDamageEvent]) -> u16 {
        self.ingest_events(events);
        self.evaluate_mask(wall_time_ms)
    }

    /// Evaluates buffered events and hold-timer expirations at `wall_time_ms`,
    /// returning the current 12-slot active bitmask (`bits 0..12`, `0..=0x0FFF`).
    pub fn evaluate_mask(&mut self, wall_time_ms: u64) -> u16 {
        // Expire highlights whose hold window has elapsed in wall time.
        self.active_until_ms
            .retain(|_, &mut expires_at| wall_time_ms < expires_at);

        let Some(clock) = self.clock else {
            return 0;
        };

        let effective_ms = clock.effective_time_ms(wall_time_ms, self.sync_offset_ms);
        let mut remaining = Vec::new();
        let pending = std::mem::take(&mut self.pending_events);

        for ev in pending {
            if ev.game_time_ms > effective_ms {
                remaining.push(ev);
                continue;
            }

            if !self.min_damage.is_finite() || ev.damage_total < self.min_damage {
                continue;
            }

            if self.is_hero_dead(ev.victim_hero_id) {
                continue;
            }

            if let Some(expires_at) = clock.event_expiry_wall_ms(
                ev.game_time_ms,
                wall_time_ms,
                self.sync_offset_ms,
                self.hold_ms,
            ) {
                self.active_until_ms
                    .entry(ev.victim_hero_id)
                    .and_modify(|existing| *existing = (*existing).max(expires_at))
                    .or_insert(expires_at);
            }
        }

        self.pending_events = remaining;
        self.compute_mask()
    }

    /// Returns the interpolated, `sync_offset_ms`-shifted match time in seconds at
    /// `wall_time_ms`, or `None` when no active non-negative `#GameTime` is available.
    pub fn effective_game_time_sec(&self, wall_time_ms: u64) -> Option<f32> {
        let clock = self.clock?;
        let ms = clock.effective_time_ms(wall_time_ms, self.sync_offset_ms);
        Some((ms as f64 / 1000.0) as f32)
    }

    fn clear_dead_slot_highlights(&mut self) {
        for (slot, hero_opt) in self.roster_hero_ids.iter().enumerate() {
            if (self.dead_mask & (1u16 << slot)) != 0
                && let Some(hero_id) = hero_opt
            {
                self.active_until_ms.remove(hero_id);
            }
        }
    }

    fn is_hero_dead(&self, hero_id: u32) -> bool {
        self.roster_hero_ids
            .iter()
            .enumerate()
            .any(|(slot, &id)| id == Some(hero_id) && (self.dead_mask & (1u16 << slot)) != 0)
    }

    fn compute_mask(&self) -> u16 {
        let mut mask = 0u16;
        for (slot, hero_opt) in self.roster_hero_ids.iter().enumerate() {
            let bit = 1u16 << slot;
            if (self.dead_mask & bit) != 0 {
                continue;
            }
            if let Some(hero_id) = hero_opt
                && self.active_until_ms.contains_key(hero_id)
            {
                mask |= bit;
            }
        }
        mask
    }
}

fn sec_to_ms(sec: f32) -> Option<i64> {
    if !sec.is_finite() {
        return None;
    }
    let scaled = (sec as f64) * 1000.0;
    if scaled < (i64::MIN / 4) as f64 || scaled > (i64::MAX / 4) as f64 {
        return None;
    }
    Some(scaled.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard_roster() -> [Option<u32>; SLOT_COUNT] {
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

    fn heartbeat(clock_sec: Option<f32>, wall_time_ms: u64, dead_mask: u16) -> HeartbeatSnapshot {
        HeartbeatSnapshot {
            clock_sec,
            wall_time_ms,
            roster_hero_ids: standard_roster(),
            dead_mask,
        }
    }

    fn damage(game_time_sec: f32, victim_hero_id: u32, damage_total: f32) -> HeroDamageEvent {
        HeroDamageEvent {
            game_time_sec,
            victim_hero_id,
            damage_total,
        }
    }

    #[test]
    fn hold_duration_and_timer_reset_on_sustained_damage() {
        let mut engine = HighlightEngine::new(&Config::default());

        // Single Hero Damage event stays active for 650 ms (default hold_ms) and clears at expiry.
        engine.apply_heartbeat(heartbeat(Some(100.0), 1_000, 0));
        engine.ingest_event(damage(100.0, 1, 25.0));

        assert_eq!(engine.evaluate_mask(1_000), 1 << 0);
        assert_eq!(engine.evaluate_mask(1_400), 1 << 0);
        assert_eq!(engine.evaluate_mask(1_649), 1 << 0);
        assert_eq!(engine.evaluate_mask(1_650), 0);

        // Repeated Hero Damage every 400 ms resets the 650 ms hold cleanly without flickering off.
        engine.apply_heartbeat(heartbeat(Some(104.0), 5_000, 0));
        engine.ingest_events(&[
            damage(104.0, 2, 12.0),
            damage(104.4, 2, 12.0),
            damage(104.8, 2, 12.0),
            damage(105.2, 2, 12.0),
        ]);

        assert_eq!(engine.evaluate_mask(5_000), 1 << 1);
        assert_eq!(engine.evaluate_mask(5_399), 1 << 1);
        assert_eq!(engine.evaluate_mask(5_400), 1 << 1);
        assert_eq!(engine.evaluate_mask(5_800), 1 << 1);

        let hb_105 = engine.apply_heartbeat(heartbeat(Some(105.0), 6_000, 0));
        assert!(!hb_105.seek_detected);
        assert_eq!(hb_105.active_mask, 1 << 1);

        assert_eq!(engine.evaluate_mask(6_200), 1 << 1);
        assert_eq!(engine.evaluate_mask(6_600), 1 << 1);

        // Last Hero Damage event fired at wall = 6_200 -> active through 6_849, expires cleanly at 6_850.
        assert_eq!(engine.evaluate_mask(6_849), 1 << 1);
        assert_eq!(engine.evaluate_mask(6_850), 0);
    }

    #[test]
    fn min_damage_threshold_filters_sub_threshold_events() {
        // Default min_damage = 1.0 ignores 0.99 and triggers on 1.0.
        let mut default_engine = HighlightEngine::new(&Config::default());
        default_engine.apply_heartbeat(heartbeat(Some(50.0), 1_000, 0));

        default_engine.ingest_event(damage(50.0, 1, 0.99));
        assert_eq!(default_engine.evaluate_mask(1_000), 0);

        default_engine.ingest_event(damage(50.0, 1, 1.0));
        assert_eq!(default_engine.evaluate_mask(1_000), 1 << 0);

        // Custom min_damage = 50.0 ignores 49.9 and triggers on 50.0.
        let custom_cfg = Config {
            min_damage: 50.0,
            ..Config::default()
        };
        let mut custom_engine = HighlightEngine::new(&custom_cfg);
        custom_engine.apply_heartbeat(heartbeat(Some(50.0), 1_000, 0));

        custom_engine.ingest_event(damage(50.0, 4, 49.9));
        assert_eq!(custom_engine.evaluate_mask(1_000), 0);

        custom_engine.ingest_event(damage(50.0, 4, 50.0));
        assert_eq!(custom_engine.evaluate_mask(1_000), 1 << 3);
    }

    #[test]
    fn immediate_clear_on_hero_death() {
        let mut engine = HighlightEngine::new(&Config::default());
        engine.apply_heartbeat(heartbeat(Some(100.0), 1_000, 0));
        engine.ingest_events(&[damage(100.0, 3, 40.0), damage(100.0, 5, 40.0)]);

        assert_eq!(engine.evaluate_mask(1_000), (1 << 2) | (1 << 4));

        // Slot 2 (hero 3) dies after only 200 ms -> clears immediately while slot 4 remains active.
        let outcome = engine.apply_heartbeat(heartbeat(Some(100.0), 1_200, 1 << 2));
        assert!(!outcome.seek_detected);
        assert_eq!(outcome.active_mask, 1 << 4);

        // Stale / lethal damage while dead is suppressed.
        engine.ingest_event(damage(100.3, 3, 100.0));
        assert_eq!(engine.evaluate_mask(1_300), 1 << 4);

        // Respawning later does not resurrect pre-death or while-dead highlights.
        let respawn = engine.apply_heartbeat(heartbeat(Some(100.0), 1_400, 0));
        assert_eq!(respawn.active_mask, 1 << 4);

        // Fresh damage after respawn highlights normally again.
        engine.ingest_event(damage(100.5, 3, 25.0));
        assert_eq!(engine.evaluate_mask(1_500), (1 << 2) | (1 << 4));
    }

    #[test]
    fn immediate_clear_on_replay_seek_forward_and_backward() {
        let mut engine = HighlightEngine::new(&Config::default());

        // Activate slot 0 at #GameTime = 120.0.
        engine.apply_heartbeat(heartbeat(Some(120.0), 1_000, 0));
        engine.ingest_events(&[damage(120.0, 1, 30.0), damage(120.5, 2, 30.0)]);
        assert_eq!(engine.evaluate_mask(1_200), 1 << 0);

        // Backward seek: 120.0 -> 45.0 immediately clears active & pending highlights.
        let back_seek = engine.apply_heartbeat(heartbeat(Some(45.0), 1_250, 0));
        assert!(back_seek.seek_detected);
        assert_eq!(back_seek.active_mask, 0);

        // Pre-seek stale event (< 45.0) is ignored; post-seek event at 45.1 activates cleanly.
        engine.ingest_events(&[damage(44.8, 1, 30.0), damage(45.1, 3, 30.0)]);
        assert_eq!(engine.evaluate_mask(1_250), 0);
        assert_eq!(engine.evaluate_mask(1_350), 1 << 2);

        // Forward seek: 45.0 -> 180.0 immediately clears active highlights.
        let fwd_seek = engine.apply_heartbeat(heartbeat(Some(180.0), 1_500, 0));
        assert!(fwd_seek.seek_detected);
        assert_eq!(fwd_seek.active_mask, 0);

        // Forward seek from 120.0 -> 180.0 directly.
        engine.apply_heartbeat(heartbeat(Some(120.0), 2_000, 0));
        engine.ingest_event(damage(120.0, 6, 45.0));
        assert_eq!(engine.evaluate_mask(2_100), 1 << 5);

        let fwd_seek_2 = engine.apply_heartbeat(heartbeat(Some(180.0), 2_250, 0));
        assert!(fwd_seek_2.seek_detected);
        assert_eq!(fwd_seek_2.active_mask, 0);

        // Re-syncs cleanly at the new timestamp.
        engine.ingest_event(damage(180.2, 7, 45.0));
        assert_eq!(engine.evaluate_mask(2_450), 1 << 6);
    }

    #[test]
    fn seek_floor_respects_negative_sync_offset_ms() {
        let cfg = Config {
            sync_offset_ms: -500,
            ..Config::default()
        };
        let mut engine = HighlightEngine::new(&cfg);

        engine.apply_heartbeat(heartbeat(Some(120.0), 1_000, 0));
        engine.ingest_event(damage(120.0, 1, 30.0));
        assert_eq!(engine.evaluate_mask(1_500), 1 << 0);

        // Backward seek to 45.0s with sync_offset_ms = -500 -> effective clock is 44.5s.
        let back_seek = engine.apply_heartbeat(heartbeat(Some(45.0), 2_000, 0));
        assert!(back_seek.seek_detected);
        assert_eq!(back_seek.active_mask, 0);

        // 44.4s is strictly before effective 44.5s (dropped); 44.5s and 44.8s are in [44.5s, 45.0s)
        // and must NOT be dropped.
        engine.ingest_events(&[
            damage(44.4, 1, 30.0),
            damage(44.5, 2, 30.0),
            damage(44.8, 3, 30.0),
        ]);

        assert_eq!(engine.evaluate_mask(2_000), 1 << 1);
        assert_eq!(engine.evaluate_mask(2_299), 1 << 1);
        assert_eq!(engine.evaluate_mask(2_300), (1 << 1) | (1 << 2));
        assert_eq!(engine.evaluate_mask(2_650), 1 << 2);
        assert_eq!(engine.evaluate_mask(2_949), 1 << 2);
        assert_eq!(engine.evaluate_mask(2_950), 0);

        // Forward seek to 180.0s -> effective clock is 179.5s.
        let fwd_seek = engine.apply_heartbeat(heartbeat(Some(180.0), 4_000, 0));
        assert!(fwd_seek.seek_detected);
        assert_eq!(fwd_seek.active_mask, 0);

        engine.ingest_events(&[damage(179.4, 4, 30.0), damage(179.8, 5, 30.0)]);
        assert_eq!(engine.evaluate_mask(4_000), 0);
        assert_eq!(engine.evaluate_mask(4_299), 0);
        assert_eq!(engine.evaluate_mask(4_300), 1 << 4);
    }

    #[test]
    fn seek_floor_respects_positive_sync_offset_ms() {
        let cfg = Config {
            sync_offset_ms: 500,
            ..Config::default()
        };
        let mut engine = HighlightEngine::new(&cfg);

        engine.apply_heartbeat(heartbeat(Some(120.0), 1_000, 0));
        engine.ingest_event(damage(120.5, 1, 30.0));
        assert_eq!(engine.evaluate_mask(1_000), 1 << 0);

        // Backward seek to 45.0s with sync_offset_ms = +500 -> effective clock is 45.5s.
        let back_seek = engine.apply_heartbeat(heartbeat(Some(45.0), 2_000, 0));
        assert!(back_seek.seek_detected);
        assert_eq!(back_seek.active_mask, 0);

        // Events in [45.0s, 45.5s) are already in the past in shifted coordinates and must NOT
        // activate; 45.5s activates immediately and 45.7s activates after 200 ms.
        engine.ingest_events(&[
            damage(45.0, 1, 30.0),
            damage(45.4, 2, 30.0),
            damage(45.5, 3, 30.0),
            damage(45.7, 4, 30.0),
        ]);

        assert_eq!(engine.evaluate_mask(2_000), 1 << 2);
        assert_eq!(engine.evaluate_mask(2_199), 1 << 2);
        assert_eq!(engine.evaluate_mask(2_200), (1 << 2) | (1 << 3));
        assert_eq!(engine.evaluate_mask(2_650), 1 << 3);
        assert_eq!(engine.evaluate_mask(2_849), 1 << 3);
        assert_eq!(engine.evaluate_mask(2_850), 0);

        // Forward seek to 180.0s -> effective clock is 180.5s.
        let fwd_seek = engine.apply_heartbeat(heartbeat(Some(180.0), 4_000, 0));
        assert!(fwd_seek.seek_detected);
        assert_eq!(fwd_seek.active_mask, 0);

        engine.ingest_events(&[damage(180.2, 5, 30.0), damage(180.6, 6, 30.0)]);
        assert_eq!(engine.evaluate_mask(4_000), 0);
        assert_eq!(engine.evaluate_mask(4_099), 0);
        assert_eq!(engine.evaluate_mask(4_100), 1 << 5);
    }

    #[test]
    fn clean_expiry_on_replay_pause() {
        let mut engine = HighlightEngine::new(&Config::default());

        engine.apply_heartbeat(heartbeat(Some(100.0), 1_000, 0));
        // Event at 100.0 fires now; future event at 101.0 must NOT fire while paused at 100.0.
        engine.ingest_events(&[damage(100.0, 1, 20.0), damage(101.0, 2, 20.0)]);

        assert_eq!(engine.evaluate_mask(1_000), 1 << 0);

        // #GameTime stays frozen at 100.0 across successive heartbeats.
        for wall in [1_250, 1_500, 1_649] {
            let outcome = engine.apply_heartbeat(heartbeat(Some(100.0), wall, 0));
            assert!(!outcome.seek_detected);
            assert_eq!(outcome.active_mask, 1 << 0);
        }

        // Wall time reaches and exceeds hold_ms (650 ms) -> expires cleanly to 0.
        let expired = engine.apply_heartbeat(heartbeat(Some(100.0), 1_650, 0));
        assert!(!expired.seek_detected);
        assert_eq!(expired.active_mask, 0);

        // Remains 0 indefinitely while paused; future event at 101.0 does not fire prematurely.
        let long_pause = engine.apply_heartbeat(heartbeat(Some(100.0), 4_000, 0));
        assert!(!long_pause.seek_detected);
        assert_eq!(long_pause.active_mask, 0);

        // Re-ingesting the old 100.0 event during the pause does not resurrect it.
        engine.ingest_event(damage(100.0, 1, 20.0));
        assert_eq!(engine.evaluate_mask(4_100), 0);

        // Once replay unpauses and advances to 101.0, the pending 101.0 event activates cleanly.
        let unpaused = engine.apply_heartbeat(heartbeat(Some(101.0), 4_250, 0));
        assert!(!unpaused.seek_detected);
        assert_eq!(unpaused.active_mask, 1 << 1);
    }

    #[test]
    fn sync_offset_ms_shifts_activation_window() {
        // Positive sync_offset_ms (+250 ms): event at T=100.0 activates 250 ms earlier
        // relative to raw #GameTime (at interpolated #GameTime = 99.75).
        let pos_cfg = Config {
            sync_offset_ms: 250,
            ..Config::default()
        };
        let mut pos_engine = HighlightEngine::new(&pos_cfg);
        pos_engine.apply_heartbeat(heartbeat(Some(99.0), 1_000, 0));
        pos_engine.ingest_event(damage(100.0, 1, 15.0));

        assert_eq!(pos_engine.evaluate_mask(1_749), 0);
        assert_eq!(pos_engine.evaluate_mask(1_750), 1 << 0);
        assert_eq!(pos_engine.evaluate_mask(2_399), 1 << 0);
        assert_eq!(pos_engine.evaluate_mask(2_400), 0);

        // Negative sync_offset_ms (-250 ms): event at T=100.0 activates 250 ms later
        // relative to raw #GameTime (at interpolated #GameTime = 100.25).
        let neg_cfg = Config {
            sync_offset_ms: -250,
            ..Config::default()
        };
        let mut neg_engine = HighlightEngine::new(&neg_cfg);
        neg_engine.apply_heartbeat(heartbeat(Some(100.0), 2_000, 0));
        neg_engine.ingest_event(damage(100.0, 1, 15.0));

        assert_eq!(neg_engine.evaluate_mask(2_000), 0);
        assert_eq!(neg_engine.evaluate_mask(2_249), 0);
        assert_eq!(neg_engine.evaluate_mask(2_250), 1 << 0);
        assert_eq!(neg_engine.evaluate_mask(2_899), 1 << 0);
        assert_eq!(neg_engine.evaluate_mask(2_900), 0);
    }

    #[test]
    fn uncapped_twelve_slot_teamfight() {
        let mut engine = HighlightEngine::new(&Config::default());
        engine.apply_heartbeat(heartbeat(Some(600.0), 10_000, 0));

        let events: Vec<HeroDamageEvent> = (1..=12)
            .map(|hero_id| damage(600.0, hero_id, 35.0))
            .collect();

        let mask = engine.update(10_000, &events);
        assert_eq!(mask, ALL_SLOTS_MASK);
        assert_eq!(mask, 0x0FFF);
        assert_eq!(mask.count_ones(), 12);
    }

    #[test]
    fn disconnected_alive_hero_highlights_and_pregame_stays_inactive() {
        let mut engine = HighlightEngine::new(&Config::default());

        // Missing clock (None) stays inactive.
        let missing = engine.apply_heartbeat(heartbeat(None, 1_000, 0));
        assert_eq!(missing.active_mask, 0);
        engine.ingest_event(damage(-5.0, 1, 50.0));
        assert_eq!(engine.evaluate_mask(1_000), 0);
        assert_eq!(engine.effective_game_time_sec(1_000), None);

        // Negative pre-game countdown clock (-0:15) stays inactive and drops negative events.
        let pregame = engine.apply_heartbeat(heartbeat(Some(-15.0), 1_250, 0));
        assert_eq!(pregame.active_mask, 0);
        engine.ingest_event(damage(-15.0, 2, 50.0));
        assert_eq!(engine.evaluate_mask(1_250), 0);
        assert_eq!(engine.effective_game_time_sec(1_250), None);

        // Match begins at 0:00: negative pre-game events do not leak, and an alive .Disconnected
        // Hero (present in roster_hero_ids, NOT masked in dead_mask) highlights normally.
        let match_start = engine.apply_heartbeat(heartbeat(Some(0.0), 2_000, 0));
        assert_eq!(match_start.active_mask, 0);

        engine.ingest_event(damage(0.2, 8, 22.0));
        assert_eq!(engine.evaluate_mask(2_200), 1 << 7);

        // Returning to pre-game / missing clock immediately clears active highlights.
        let back_to_lobby = engine.apply_heartbeat(heartbeat(None, 2_400, 0));
        assert_eq!(back_to_lobby.active_mask, 0);
    }

    #[test]
    fn predecoded_events_during_pregame_activate_at_match_start() {
        let mut engine = HighlightEngine::new(&Config::default());

        // Pre-decoded events ingested before any heartbeat stay buffered.
        engine.ingest_events(&[damage(0.0, 1, 25.0), damage(0.4, 2, 25.0)]);
        assert_eq!(engine.evaluate_mask(500), 0);

        // Missing clock heartbeat stays inactive while preserving buffered >= 0.0 events.
        let missing = engine.apply_heartbeat(heartbeat(None, 1_000, 0));
        assert_eq!(missing.active_mask, 0);
        engine.ingest_event(damage(0.0, 3, 25.0));
        assert_eq!(engine.evaluate_mask(1_000), 0);

        // Negative pre-game heartbeats stay inactive, filter < 0.0 events, and preserve >= 0.0 events.
        let pregame_1 = engine.apply_heartbeat(heartbeat(Some(-15.0), 1_250, 0));
        assert_eq!(pregame_1.active_mask, 0);
        engine.ingest_events(&[
            damage(-15.0, 4, 50.0),
            damage(0.0, 5, 25.0),
            damage(0.6, 6, 25.0),
        ]);
        assert_eq!(engine.evaluate_mask(1_250), 0);

        let pregame_2 = engine.apply_heartbeat(heartbeat(Some(-14.0), 2_250, 0));
        assert_eq!(pregame_2.active_mask, 0);

        // Once 0:00 starts, buffered 0.0 events activate immediately while -15.0 never leaks.
        let match_start = engine.apply_heartbeat(heartbeat(Some(0.0), 3_000, 0));
        assert!(!match_start.seek_detected);
        assert_eq!(match_start.active_mask, (1 << 0) | (1 << 2) | (1 << 4));

        // Buffered > 0.0 events activate at their exact sub-second timestamps.
        assert_eq!(engine.evaluate_mask(3_399), (1 << 0) | (1 << 2) | (1 << 4));
        assert_eq!(
            engine.evaluate_mask(3_400),
            (1 << 0) | (1 << 1) | (1 << 2) | (1 << 4)
        );
        assert_eq!(
            engine.evaluate_mask(3_600),
            (1 << 0) | (1 << 1) | (1 << 2) | (1 << 4) | (1 << 5)
        );
        // 0.0 events expire at 3_650 while 0.4 and 0.6 events remain active.
        assert_eq!(engine.evaluate_mask(3_650), (1 << 1) | (1 << 5));
    }

    #[test]
    fn mid_match_roster_swap_remaps_slot_index() {
        let mut engine = HighlightEngine::new(&Config::default());
        let mut roster = standard_roster();
        // Hero 1 starts at slot 0; Hero 6 starts at slot 5.
        engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(300.0),
            wall_time_ms: 1_000,
            roster_hero_ids: roster,
            dead_mask: 0,
        });

        engine.ingest_event(damage(300.0, 1, 30.0));
        assert_eq!(engine.evaluate_mask(1_000), 1 << 0);

        // Mid-match lane/hero swap: Hero 1 moves to slot 5, Hero 6 moves to slot 0.
        roster.swap(0, 5);
        let swap_outcome = engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(300.0),
            wall_time_ms: 1_300,
            roster_hero_ids: roster,
            dead_mask: 0,
        });
        assert!(!swap_outcome.seek_detected);
        // Active highlight for Hero 1 immediately moves from slot 0 to slot 5.
        assert_eq!(swap_outcome.active_mask, 1 << 5);

        // Subsequent damage to Hero 6 routes to its new slot (slot 0).
        engine.ingest_event(damage(300.5, 6, 30.0));
        assert_eq!(engine.evaluate_mask(1_500), (1 << 0) | (1 << 5));

        // Hero 1 dies in its new slot (slot 5) -> clears slot 5 without touching slot 0.
        let death_outcome = engine.apply_heartbeat(HeartbeatSnapshot {
            clock_sec: Some(300.0),
            wall_time_ms: 1_600,
            roster_hero_ids: roster,
            dead_mask: 1 << 5,
        });
        assert_eq!(death_outcome.active_mask, 1 << 0);
    }

    #[test]
    fn subsecond_interpolation_anchors_on_game_time_ticks() {
        let mut engine = HighlightEngine::new(&Config::default());

        engine.apply_heartbeat(heartbeat(Some(10.0), 1_000, 0));
        engine.ingest_events(&[
            damage(10.3, 1, 10.0),
            damage(10.75, 2, 10.0),
            damage(11.2, 3, 10.0),
        ]);

        assert_eq!(engine.evaluate_mask(1_299), 0);
        assert_eq!(engine.evaluate_mask(1_300), 1 << 0);
        assert_eq!(engine.evaluate_mask(1_749), 1 << 0);
        assert_eq!(engine.evaluate_mask(1_750), (1 << 0) | (1 << 1));

        // #GameTime ticks from 10.0 -> 11.0 at wall = 2_000, re-anchoring interpolation.
        // Slot 0 (fired at 1_300) expired at 1_950; slot 1 (fired at 1_750) remains active until 2_400.
        let tick = engine.apply_heartbeat(heartbeat(Some(11.0), 2_000, 0));
        assert!(!tick.seek_detected);
        assert_eq!(tick.active_mask, 1 << 1);
        assert_eq!(engine.effective_game_time_sec(2_000), Some(11.0));

        assert_eq!(engine.evaluate_mask(2_199), 1 << 1);
        assert_eq!(engine.evaluate_mask(2_200), (1 << 1) | (1 << 2));
        // Slot 1 (fired at 1_750) expires at 2_400 while slot 2 (fired at 2_200) stays active.
        assert_eq!(engine.evaluate_mask(2_400), 1 << 2);
    }

    #[test]
    fn out_of_order_older_event_does_not_shorten_active_timer() {
        let mut engine = HighlightEngine::new(&Config::default());
        engine.apply_heartbeat(heartbeat(Some(100.0), 1_000, 0));

        // Newer event at 100.6 activates at wall = 1_600 (expires at 2_250).
        engine.ingest_event(damage(100.6, 1, 20.0));
        assert_eq!(engine.evaluate_mask(1_600), 1 << 0);

        // Late-arriving older event at 100.1 (expires at 1_750) must not shorten 2_250.
        engine.ingest_event(damage(100.1, 1, 20.0));
        assert_eq!(engine.evaluate_mask(2_249), 1 << 0);
        assert_eq!(engine.evaluate_mask(2_250), 0);
    }

    #[test]
    fn defensive_edge_cases_never_panic() {
        // Zero hold_ms never activates.
        let zero_hold_cfg = Config {
            hold_ms: 0,
            ..Config::default()
        };
        let mut zero_engine = HighlightEngine::new(&zero_hold_cfg);
        zero_engine.apply_heartbeat(heartbeat(Some(10.0), 1_000, 0));
        zero_engine.ingest_event(damage(10.0, 1, 100.0));
        assert_eq!(zero_engine.evaluate_mask(1_000), 0);

        // Non-finite / negative values and non-monotonic wall_time_ms do not panic.
        let mut engine = HighlightEngine::new(&Config::default());
        assert_eq!(
            engine
                .apply_heartbeat(heartbeat(Some(f32::NAN), 1_000, 0xFFFF))
                .active_mask,
            0
        );
        assert_eq!(
            engine
                .apply_heartbeat(heartbeat(Some(f32::INFINITY), 1_100, 0))
                .active_mask,
            0
        );

        engine.apply_heartbeat(heartbeat(Some(20.0), 2_000, 0xF000));
        engine.ingest_events(&[
            damage(f32::NAN, 1, 50.0),
            damage(f32::INFINITY, 1, 50.0),
            damage(-1.0, 1, 50.0),
            damage(20.0, 1, f32::NAN),
            damage(20.0, 1, f32::INFINITY),
            damage(20.0, 1, -10.0),
            damage(20.0, 999, 50.0), // unknown hero not on roster
        ]);
        // Non-monotonic wall_time_ms < anchor_wall_ms saturates cleanly.
        assert_eq!(engine.evaluate_mask(1_500), 0);
        assert_eq!(engine.evaluate_mask(2_000), 0);
    }

    #[test]
    fn live_hold_ms_update_changes_subsequent_expiry_immediately() {
        let mut engine = HighlightEngine::new(&Config::default());
        assert_eq!(engine.hold_ms(), 650);

        engine.apply_heartbeat(heartbeat(Some(100.0), 1_000, 0));
        engine.set_hold_ms(1_500);
        assert_eq!(engine.hold_ms(), 1_500);

        engine.ingest_event(damage(100.0, 1, 25.0));
        assert_eq!(engine.evaluate_mask(1_000), 1 << 0);
        assert_eq!(engine.evaluate_mask(2_499), 1 << 0);
        assert_eq!(engine.evaluate_mask(2_500), 0);

        // Reset back to default 650 ms live without restart.
        engine.set_hold_ms(650);
        engine.apply_heartbeat(heartbeat(Some(104.0), 5_000, 0));
        engine.ingest_event(damage(104.0, 2, 25.0));
        assert_eq!(engine.evaluate_mask(5_649), 1 << 1);
        assert_eq!(engine.evaluate_mask(5_650), 0);
    }

    #[test]
    fn live_min_damage_update_filters_buffered_events_both_up_and_down() {
        let mut engine = HighlightEngine::new(&Config::default());
        assert_eq!(engine.min_damage(), 1.0);

        // Pre-buffer future replay events while clock is at 10s.
        engine.apply_heartbeat(heartbeat(Some(10.0), 1_000, 0));
        engine.ingest_events(&[
            damage(12.0, 1, 15.0), // below raised threshold (25)
            damage(12.0, 2, 30.0), // above raised threshold (25)
            damage(15.0, 3, 10.0), // should trigger once threshold is lowered back to 5
        ]);

        // Raise threshold to 25 HP before 12s arrives.
        engine.set_min_damage(25.0);
        assert_eq!(engine.min_damage(), 25.0);
        let outcome_12 = engine.apply_heartbeat(heartbeat(Some(12.0), 3_000, 0));
        assert_eq!(
            outcome_12.active_mask,
            1 << 1,
            "15 HP hit filtered, 30 HP hit triggers"
        );

        // Lower threshold to 5 HP before 15s arrives — buffered 10 HP event must still trigger.
        engine.set_min_damage(5.0);
        assert_eq!(engine.min_damage(), 5.0);
        let outcome_15 = engine.apply_heartbeat(heartbeat(Some(15.0), 6_000, 0));
        assert_eq!(
            outcome_15.active_mask,
            1 << 2,
            "lowering min_damage live preserves buffered replay events"
        );

        // Non-finite or negative updates are ignored.
        engine.set_min_damage(f32::NAN);
        engine.set_min_damage(-10.0);
        assert_eq!(engine.min_damage(), 5.0);
    }
}
