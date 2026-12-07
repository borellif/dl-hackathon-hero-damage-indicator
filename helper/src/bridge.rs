//! Localhost HTTP bridge server for Deadlock Panorama UI (`127.0.0.1` only).
//!
//! Deadlock's Panorama runtime removed `$.AsyncWebRequest`, so the **In-Game Mod**
//! communicates with `hdi-helper` over plain HTTP using hidden `<Image>` panels
//! (`Image.SetImage` + `ImageLoaded`) against `http://127.0.0.1:<port>`:
//!
//! - **Uplink (`GET /heartbeat?clock=<#GameTime>&slots=<n>&heroes=<csv>&dead=<mask>&t=<seq>`)**:
//!   Updates the latest parsed [`Heartbeat`] in [`BridgeState`] and returns
//!   `200 OK` with a valid 1×1 transparent PNG and `Cache-Control: no-store`.
//! - **Downlink (`GET /slot/{0..11}?t=<seq>`)**:
//!   Performs a lock-free atomic read of the 12-slot active bitmask and returns
//!   `200 OK` (1×1 transparent PNG, `Cache-Control: no-store`) when active, or
//!   `404 Not Found` (`Cache-Control: no-store`, empty body) when inactive.
//! - **Settings (`GET /settings?color=...&alpha=...&hold_ms=...&fade_ms=...&reset=1&t=<seq>`)**:
//!   Validates and clamps live in-game **Spectator** mod settings, updates
//!   [`BridgeState`] (which propagates `hold_ms` live into `HighlightEngine`),
//!   and returns `200 OK` (1×1 transparent PNG, `Cache-Control: no-store`).
//!
//! The server hardcodes [`Ipv4Addr::LOCALHOST`] (`127.0.0.1`) so it can never
//! bind `0.0.0.0`, `::`, or any external network interface.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Number of top-bar Hero portrait slots in a Deadlock match (6 per team).
pub const SLOT_COUNT: usize = 12;

/// Bitmask covering all 12 valid Hero portrait slots (`0x0FFF`).
pub const SLOT_MASK_ALL: u16 = (1 << SLOT_COUNT) - 1;

/// Default **Portrait Highlight** hex color (`#FF5A00` flame-orange).
pub const DEFAULT_HIGHLIGHT_COLOR: &str = "#FF5A00";

/// Default **Portrait Highlight** opacity percentage (`100%`).
pub const DEFAULT_HIGHLIGHT_ALPHA: u8 = 100;

/// Default **Portrait Highlight** live hold duration in milliseconds (`650 ms`).
pub const DEFAULT_HOLD_MS: u64 = 650;

/// Default **Portrait Highlight** fade-out animation duration in milliseconds (`350 ms`).
pub const DEFAULT_FADE_MS: u64 = 350;

/// Minimum allowed live hold duration from in-game settings (`100 ms`).
pub const MIN_HOLD_MS: u64 = 100;

/// Maximum allowed live hold duration from in-game settings (`3000 ms`).
pub const MAX_HOLD_MS: u64 = 3_000;

/// Minimum allowed fade-out duration from in-game settings (`0 ms`).
pub const MIN_FADE_MS: u64 = 0;

/// Maximum allowed fade-out duration from in-game settings (`1500 ms`).
pub const MAX_FADE_MS: u64 = 1_500;

/// Default minimum **Hero Damage** threshold in HP + shield points (`1 HP`).
pub const DEFAULT_MIN_DAMAGE_THRESHOLD: u32 = 1;

/// Minimum allowed **Hero Damage** threshold from in-game settings (`1 HP`).
pub const MIN_DAMAGE_THRESHOLD: u32 = 1;

/// Maximum allowed **Hero Damage** threshold from in-game settings (`100 HP`).
pub const MAX_DAMAGE_THRESHOLD: u32 = 100;

/// Valid 1×1 transparent RGBA PNG payload (68 bytes, verified chunk CRC-32s).
pub const TRANSPARENT_1X1_PNG: &[u8] = &[
    // PNG signature
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    // IHDR: width=1, height=1, bit_depth=8, color_type=6 (RGBA), compression=0, filter=0, interlace=0
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
    // IDAT: zlib-compressed single transparent RGBA scanline [0x00, 0, 0, 0, 0]
    0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x60, 0x00, 0x02, 0x00, 0x00,
    0x05, 0x00, 0x01, 0xE9, 0xFA, 0xDC, 0xD8, // IEND
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const WORKER_THREADS: usize = 24;
const MAX_QUEUED_CONNECTIONS: usize = 128;
const MAX_REQUEST_BYTES: usize = 8192;
const MAX_KEEPALIVE_REQUESTS: usize = 100;
const IO_TIMEOUT: Duration = Duration::from_secs(1);
const KEEPALIVE_IDLE_TIMEOUT: Duration = Duration::from_millis(250);
const GRACEFUL_DRAIN_TIMEOUT: Duration = Duration::from_millis(30);
const SHUTDOWN_WAKE_TIMEOUT: Duration = Duration::from_millis(200);

const OK_PNG_HEADERS: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: image/png\r\n\
Content-Length: 68\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\
\r\n";

const OK_PNG_KEEPALIVE_HEADERS: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: image/png\r\n\
Content-Length: 68\r\n\
Cache-Control: no-store\r\n\
Connection: keep-alive\r\n\
\r\n";

const _: () = assert!(TRANSPARENT_1X1_PNG.len() == 68);

const fn build_ok_png_response() -> [u8; OK_PNG_HEADERS.len() + TRANSPARENT_1X1_PNG.len()] {
    let mut out = [0u8; OK_PNG_HEADERS.len() + TRANSPARENT_1X1_PNG.len()];
    let mut i = 0;
    while i < OK_PNG_HEADERS.len() {
        out[i] = OK_PNG_HEADERS[i];
        i += 1;
    }
    let mut j = 0;
    while j < TRANSPARENT_1X1_PNG.len() {
        out[OK_PNG_HEADERS.len() + j] = TRANSPARENT_1X1_PNG[j];
        j += 1;
    }
    out
}

const fn build_ok_png_keepalive_response()
-> [u8; OK_PNG_KEEPALIVE_HEADERS.len() + TRANSPARENT_1X1_PNG.len()] {
    let mut out = [0u8; OK_PNG_KEEPALIVE_HEADERS.len() + TRANSPARENT_1X1_PNG.len()];
    let mut i = 0;
    while i < OK_PNG_KEEPALIVE_HEADERS.len() {
        out[i] = OK_PNG_KEEPALIVE_HEADERS[i];
        i += 1;
    }
    let mut j = 0;
    while j < TRANSPARENT_1X1_PNG.len() {
        out[OK_PNG_KEEPALIVE_HEADERS.len() + j] = TRANSPARENT_1X1_PNG[j];
        j += 1;
    }
    out
}

const OK_PNG_RESPONSE: [u8; OK_PNG_HEADERS.len() + TRANSPARENT_1X1_PNG.len()] =
    build_ok_png_response();

const OK_PNG_KEEPALIVE_RESPONSE: [u8; OK_PNG_KEEPALIVE_HEADERS.len() + TRANSPARENT_1X1_PNG.len()] =
    build_ok_png_keepalive_response();

const NOT_FOUND_RESPONSE: &[u8] = b"HTTP/1.1 404 Not Found\r\n\
Content-Length: 0\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\
\r\n";

const NOT_FOUND_KEEPALIVE_RESPONSE: &[u8] = b"HTTP/1.1 404 Not Found\r\n\
Content-Length: 0\r\n\
Cache-Control: no-store\r\n\
Connection: keep-alive\r\n\
\r\n";

const METHOD_NOT_ALLOWED_RESPONSE: &[u8] = b"HTTP/1.1 405 Method Not Allowed\r\n\
Allow: GET\r\n\
Content-Length: 0\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\
\r\n";

const BAD_REQUEST_RESPONSE: &[u8] = b"HTTP/1.1 400 Bad Request\r\n\
Content-Length: 0\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\
\r\n";

/// Latest parsed Panorama `/heartbeat` uplink payload.
#[derive(Debug, Clone, PartialEq)]
pub struct Heartbeat {
    /// Raw URL-decoded `#GameTime` string (for example `"14:22"` or `"-0:15"`).
    pub clock_raw: String,
    /// Parsed `#GameTime` in seconds via [`parse_game_clock`], if valid.
    pub clock_sec: Option<f32>,
    /// Number of top-bar Hero slots reported by Panorama (`slots`).
    pub slots: usize,
    /// URL-decoded Hero display names in left-to-right top-bar order (`heroes`).
    pub heroes: Vec<String>,
    /// 12-bit mask of `.Dead` Hero portrait slots (`dead`).
    pub dead_mask: u16,
    /// Monotonic sequence / cache-buster value (`t`).
    pub seq: u64,
    /// Local monotonic timestamp recorded when this heartbeat arrived.
    pub received_at: Instant,
}

/// Visual geometry for top-bar **Portrait Highlight** overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HighlightShape {
    /// Crisp 3px circular border + subtle translucent fill around `#HeroImageArea`.
    Circle,
    /// Bordered translucent spectate-style U-shaped wedge behind `#HeroBadge` (default).
    #[default]
    Wedge,
}

impl HighlightShape {
    /// Canonical lowercase identifier used in query parameters and `hdi_settings.toml`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Wedge => "wedge",
        }
    }

    /// Parses `"circle"` or `"wedge"` (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("circle") {
            Some(Self::Circle)
        } else if trimmed.eq_ignore_ascii_case("wedge") {
            Some(Self::Wedge)
        } else {
            None
        }
    }
}

/// Validated in-game **Spectator** mod highlight settings synchronized over `GET /settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSettings {
    /// Uppercase 6-digit hex color (`#RRGGBB`, default `"#FF5A00"`).
    pub color: String,
    /// Highlight opacity percentage (`0..=100`, default `100`).
    pub alpha: u8,
    /// Live highlight hold duration in milliseconds (`100..=3000`, default `650`).
    pub hold_ms: u64,
    /// Panorama fade-out duration in milliseconds (`0..=1500`, default `350`).
    pub fade_ms: u64,
    /// Visual indicator shape (`Wedge` or `Circle`, default `Wedge`).
    pub shape: HighlightShape,
    /// Minimum **Hero Damage** threshold in HP + shield points (`1..=100`, default `1`).
    pub min_damage: u32,
}

impl Default for HighlightSettings {
    fn default() -> Self {
        Self {
            color: DEFAULT_HIGHLIGHT_COLOR.to_string(),
            alpha: DEFAULT_HIGHLIGHT_ALPHA,
            hold_ms: DEFAULT_HOLD_MS,
            fade_ms: DEFAULT_FADE_MS,
            shape: HighlightShape::default(),
            min_damage: DEFAULT_MIN_DAMAGE_THRESHOLD,
        }
    }
}

impl HighlightSettings {
    /// Returns a copy with all fields clamped/normalized to valid bounds.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        Self {
            color: normalize_hex_color(&self.color)
                .unwrap_or_else(|| DEFAULT_HIGHLIGHT_COLOR.to_string()),
            alpha: self.alpha.min(100),
            hold_ms: self.hold_ms.clamp(MIN_HOLD_MS, MAX_HOLD_MS),
            fade_ms: self.fade_ms.clamp(MIN_FADE_MS, MAX_FADE_MS),
            shape: self.shape,
            min_damage: self
                .min_damage
                .clamp(MIN_DAMAGE_THRESHOLD, MAX_DAMAGE_THRESHOLD),
        }
    }

    /// Serializes settings into a flat local TOML string (`hdi_settings.toml`).
    #[must_use]
    pub fn to_toml_string(&self) -> String {
        let clean = self.sanitized();
        format!(
            "# Auto-generated by hdi-helper in-game Spectator settings\n\
color = \"{}\"\n\
alpha = {}\n\
hold_ms = {}\n\
fade_ms = {}\n\
shape = \"{}\"\n\
min_damage = {}\n",
            clean.color,
            clean.alpha,
            clean.hold_ms,
            clean.fade_ms,
            clean.shape.as_str(),
            clean.min_damage
        )
    }

    /// Parses a flat local `hdi_settings.toml` string, falling back to defaults for
    /// any missing or invalid fields.
    #[must_use]
    pub fn from_toml_str(raw: &str) -> Self {
        let mut settings = Self::default();
        let input = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        for line in input.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                continue;
            };
            let key = raw_key.trim();
            let raw_val_trimmed = raw_val.trim();
            let val = if let Some(rest) = raw_val_trimmed.strip_prefix('"') {
                rest.split('"').next().unwrap_or("")
            } else if let Some(rest) = raw_val_trimmed.strip_prefix('\'') {
                rest.split('\'').next().unwrap_or("")
            } else {
                raw_val_trimmed.split('#').next().unwrap_or("").trim()
            };
            match key {
                "color" => {
                    if let Some(normalized) = normalize_hex_color(val) {
                        settings.color = normalized;
                    }
                }
                "alpha" => {
                    if let Ok(parsed) = val.parse::<i64>() {
                        settings.alpha = parsed.clamp(0, 100) as u8;
                    }
                }
                "hold_ms" => {
                    if let Ok(parsed) = val.parse::<i64>() {
                        settings.hold_ms =
                            parsed.clamp(MIN_HOLD_MS as i64, MAX_HOLD_MS as i64) as u64;
                    }
                }
                "fade_ms" => {
                    if let Ok(parsed) = val.parse::<i64>() {
                        settings.fade_ms =
                            parsed.clamp(MIN_FADE_MS as i64, MAX_FADE_MS as i64) as u64;
                    }
                }
                "shape" => {
                    if let Some(shape) = HighlightShape::parse(val) {
                        settings.shape = shape;
                    }
                }
                "min_damage" => {
                    if let Ok(parsed) = val.parse::<i64>() {
                        settings.min_damage = parsed
                            .clamp(MIN_DAMAGE_THRESHOLD as i64, MAX_DAMAGE_THRESHOLD as i64)
                            as u32;
                    }
                }
                _ => {}
            }
        }
        settings.sanitized()
    }

    /// Loads persisted settings from a local TOML file if present.
    #[must_use]
    pub fn load_from_path(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        Some(Self::from_toml_str(&raw))
    }

    /// Parses the `#RRGGBB` color into `(r, g, b)` bytes, falling back to `#FF5A00`.
    #[must_use]
    pub fn rgb_bytes(&self) -> (u8, u8, u8) {
        let normalized =
            normalize_hex_color(&self.color).unwrap_or_else(|| DEFAULT_HIGHLIGHT_COLOR.to_string());
        let hex = normalized.trim_start_matches('#');
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0xFF);
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0x5A);
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0x00);
        (r, g, b)
    }

    /// Saves settings to a local TOML file (never transmits off-host).
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        fs::write(path, self.to_toml_string())
    }
}

/// Encodes a valid 1-bit indexed fully-transparent PNG with exact pixel dimensions
/// `(width, height)`. Used by `/settings/{rg,ba,timing}` so Deadlock Panorama can
/// hydrate persisted settings from `hdi-helper` over `<Image>` without `fetch()`.
#[must_use]
pub fn encode_transparent_1bit_png(width: u32, height: u32) -> Vec<u8> {
    let w = width.max(1);
    let h = height.max(1);

    let row_bytes = 1usize + (w as usize).div_ceil(8);
    let raw_len = row_bytes.saturating_mul(h as usize);

    // Build zlib stream with uncompressed DEFLATE stored blocks of all-zero bytes.
    let mut zlib = Vec::with_capacity(raw_len + 32);
    zlib.push(0x78);
    zlib.push(0x01);

    let mut remaining = raw_len;
    while remaining > 0 {
        let block_len = remaining.min(65_535);
        remaining -= block_len;
        let bfinal = u8::from(remaining == 0);
        zlib.push(bfinal);
        let len_u16 = block_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.resize(zlib.len() + block_len, 0u8);
    }

    // Adler-32 of `raw_len` zero bytes: s1 stays 1, s2 increments by 1 per byte mod 65521.
    let s1: u32 = 1;
    let s2: u32 = (raw_len as u64 % 65_521) as u32;
    let adler32 = (s2 << 16) | s1;
    zlib.extend_from_slice(&adler32.to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 96);
    out.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 1; // bit depth = 1
    ihdr[9] = 3; // color type = indexed palette
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"PLTE", &[0, 0, 0]);
    write_png_chunk(&mut out, b"tRNS", &[0]);
    write_png_chunk(&mut out, b"IDAT", &zlib);
    write_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32_two_slices(chunk_type, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_two_slices(a: &[u8], b: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in a.iter().chain(b.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Normalizes a 6-digit RGB hex color (`"#ff5a00"` or `"ff5a00"`) into `"#FF5A00"`.
#[must_use]
pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", hex.to_ascii_uppercase()))
}

/// Thread-safe shared state connecting [`BridgeServer`] to the highlight pipeline.
///
/// The 12-slot active bitmask is backed by an [`AtomicU16`] so the 10 Hz × 12-slot
/// `/slot/{0..11}` polling path executes completely lock-free.
#[derive(Debug, Default)]
pub struct BridgeState {
    active_mask: AtomicU16,
    latest_heartbeat: RwLock<Option<Heartbeat>>,
    heartbeat_count: AtomicU64,
    slot_200_count: AtomicU64,
    slot_404_count: AtomicU64,
    latest_settings: RwLock<HighlightSettings>,
    settings_version: AtomicU64,
}

impl BridgeState {
    /// Creates an empty [`BridgeState`] with all 12 slots inactive and no heartbeat yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`BridgeState`] pre-populated with initial [`HighlightSettings`].
    pub fn with_settings(settings: HighlightSettings) -> Self {
        Self {
            latest_settings: RwLock::new(settings.sanitized()),
            ..Self::default()
        }
    }

    /// Replaces the 12-slot active highlight bitmask (bits above slot 11 are cleared).
    pub fn set_active_mask(&self, mask: u16) {
        self.active_mask
            .store(mask & SLOT_MASK_ALL, Ordering::Release);
    }

    /// Returns the current 12-slot active highlight bitmask.
    pub fn active_mask(&self) -> u16 {
        self.active_mask.load(Ordering::Acquire) & SLOT_MASK_ALL
    }

    /// Replaces the 12-slot active state from a `[bool; 12]` array.
    pub fn set_active_slots(&self, slots: [bool; SLOT_COUNT]) {
        let mut mask = 0u16;
        for (idx, active) in slots.into_iter().enumerate() {
            if active {
                mask |= 1u16 << idx;
            }
        }
        self.set_active_mask(mask);
    }

    /// Returns the current active state of all 12 slots as `[bool; 12]`.
    pub fn active_slots(&self) -> [bool; SLOT_COUNT] {
        let mask = self.active_mask();
        let mut slots = [false; SLOT_COUNT];
        for (idx, slot) in slots.iter_mut().enumerate() {
            *slot = (mask & (1u16 << idx)) != 0;
        }
        slots
    }

    /// Returns `true` if `slot` is in `0..12` and its highlight bit is currently active.
    pub fn is_slot_active(&self, slot: usize) -> bool {
        slot < SLOT_COUNT && (self.active_mask.load(Ordering::Acquire) & (1u16 << slot)) != 0
    }

    /// Sets or clears a single slot bit (`0..12`). Out-of-range indices are ignored.
    pub fn set_slot_active(&self, slot: usize, active: bool) {
        if slot >= SLOT_COUNT {
            return;
        }
        let bit = 1u16 << slot;
        if active {
            self.active_mask.fetch_or(bit, Ordering::AcqRel);
        } else {
            self.active_mask.fetch_and(!bit, Ordering::AcqRel);
        }
    }

    /// Stores a newly received [`Heartbeat`] and increments [`Self::heartbeat_count`].
    pub fn record_heartbeat(&self, heartbeat: Heartbeat) {
        let mut guard = self
            .latest_heartbeat
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(heartbeat);
        self.heartbeat_count.fetch_add(1, Ordering::Release);
    }

    /// Returns a clone of the most recent [`Heartbeat`], if any has been received.
    pub fn latest_heartbeat(&self) -> Option<Heartbeat> {
        self.latest_heartbeat
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Returns the total number of `/heartbeat` requests received since creation.
    pub fn heartbeat_count(&self) -> u64 {
        self.heartbeat_count.load(Ordering::Acquire)
    }

    /// Returns the total number of `/slot/{0..11}` requests answered with `200 OK`.
    pub fn slot_200_count(&self) -> u64 {
        self.slot_200_count.load(Ordering::Acquire)
    }

    /// Returns the total number of `/slot/{0..11}` requests answered with `404 Not Found`.
    pub fn slot_404_count(&self) -> u64 {
        self.slot_404_count.load(Ordering::Acquire)
    }

    /// Replaces the stored [`HighlightSettings`] (sanitized) and increments [`Self::settings_version`].
    pub fn update_settings(&self, settings: HighlightSettings) {
        let mut guard = self
            .latest_settings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = settings.sanitized();
        self.settings_version.fetch_add(1, Ordering::Release);
    }

    /// Returns a clone of the current [`HighlightSettings`].
    pub fn settings(&self) -> HighlightSettings {
        self.latest_settings
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Returns the monotonic update count for `/settings` requests.
    pub fn settings_version(&self) -> u64 {
        self.settings_version.load(Ordering::Acquire)
    }
}

/// Parses a Panorama `#GameTime` clock string into seconds.
///
/// Supports `MM:SS`, `H:MM:SS`, and negative pre-game strings (such as `"-0:15"`).
/// Returns `None` for empty, malformed, or out-of-range (`>= 60` seconds/minutes) inputs.
pub fn parse_game_clock(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (negative, unsigned) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };

    if unsigned.is_empty() {
        return None;
    }

    let mut parts = unsigned.split(':');
    let first = parts.next()?;
    let second = parts.next()?;
    let third = parts.next();

    // Reject 4+ colon-separated segments.
    if parts.next().is_some() {
        return None;
    }

    let total_secs: u64 = match third {
        None => {
            let minutes = parse_ascii_u64(first)?;
            let seconds = parse_ascii_u64(second)?;
            if seconds >= 60 {
                return None;
            }
            minutes.checked_mul(60)?.checked_add(seconds)?
        }
        Some(secs_part) => {
            let hours = parse_ascii_u64(first)?;
            let minutes = parse_ascii_u64(second)?;
            let seconds = parse_ascii_u64(secs_part)?;
            if minutes >= 60 || seconds >= 60 {
                return None;
            }
            hours
                .checked_mul(3600)?
                .checked_add(minutes.checked_mul(60)?)?
                .checked_add(seconds)?
        }
    };

    let signed_secs = if negative && total_secs > 0 {
        -(total_secs as f32)
    } else {
        total_secs as f32
    };

    signed_secs.is_finite().then_some(signed_secs)
}

fn parse_ascii_u64(segment: &str) -> Option<u64> {
    if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    segment.parse::<u64>().ok()
}

struct QueueInner {
    streams: VecDeque<TcpStream>,
    closed: bool,
}

struct ConnectionQueue {
    inner: Mutex<QueueInner>,
    ready: Condvar,
}

impl ConnectionQueue {
    fn new() -> Self {
        Self {
            inner: Mutex::new(QueueInner {
                streams: VecDeque::with_capacity(MAX_QUEUED_CONNECTIONS),
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    fn push(&self, stream: TcpStream) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.closed || guard.streams.len() >= MAX_QUEUED_CONNECTIONS {
            return;
        }
        guard.streams.push_back(stream);
        self.ready.notify_one();
    }

    fn pop(&self) -> Option<TcpStream> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(stream) = guard.streams.pop_front() {
                return Some(stream);
            }
            if guard.closed {
                return None;
            }
            guard = self
                .ready
                .wait(guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn close(&self) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.closed = true;
        guard.streams.clear();
        self.ready.notify_all();
    }
}

struct WorkerPoolGuard<'a> {
    queue: &'a ConnectionQueue,
    threads: Vec<JoinHandle<()>>,
}

impl<'a> WorkerPoolGuard<'a> {
    fn new(queue: &'a ConnectionQueue, capacity: usize) -> Self {
        Self {
            queue,
            threads: Vec::with_capacity(capacity),
        }
    }

    fn push(&mut self, handle: JoinHandle<()>) {
        self.threads.push(handle);
    }

    fn disarm(mut self) -> Vec<JoinHandle<()>> {
        std::mem::take(&mut self.threads)
    }
}

impl Drop for WorkerPoolGuard<'_> {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.queue.close();
            for handle in self.threads.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

/// Cloneable handle that triggers a clean shutdown of a running [`BridgeServer`]
/// without owning it (for example from a Ctrl-C or window-close handler).
#[derive(Clone)]
pub struct ShutdownHandle {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    queue: Arc<ConnectionQueue>,
}

impl ShutdownHandle {
    /// Signals the associated [`BridgeServer`] to stop accepting connections and
    /// exit its background threads. Safe to call multiple times from any thread.
    pub fn shutdown(&self) {
        let already_shutdown = self.shutdown.swap(true, Ordering::AcqRel);
        self.queue.close();
        if !already_shutdown {
            // Wake the blocking `TcpListener::accept` immediately with a local connection.
            let _ = TcpStream::connect_timeout(&self.local_addr, SHUTDOWN_WAKE_TIMEOUT);
        }
    }

    /// Returns `true` if shutdown has already been triggered.
    pub fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::Acquire)
    }
}

impl std::fmt::Debug for ShutdownHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShutdownHandle")
            .field("local_addr", &self.local_addr)
            .field("is_shutdown", &self.is_shutdown())
            .finish()
    }
}

/// Strict loopback-only (`127.0.0.1`) HTTP bridge server for Panorama UI.
///
/// Dropping [`BridgeServer`], calling [`BridgeServer::shutdown`], or triggering
/// a cloned [`ShutdownHandle`] stops the accept thread and worker pool cleanly
/// without hanging or leaking sockets.
pub struct BridgeServer {
    shutdown_handle: ShutdownHandle,
    accept_thread: Option<JoinHandle<()>>,
    worker_threads: Vec<JoinHandle<()>>,
}

impl BridgeServer {
    /// Binds strictly to `127.0.0.1:<port>` (pass `0` for an OS-assigned ephemeral port)
    /// and starts serving Panorama bridge requests in background threads.
    pub fn bind(port: u16, state: Arc<BridgeState>) -> io::Result<Self> {
        let bind_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = TcpListener::bind(bind_addr)?;
        let local_addr = listener.local_addr()?;
        debug_assert_eq!(local_addr.ip(), Ipv4Addr::LOCALHOST);

        let shutdown = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(ConnectionQueue::new());

        let mut workers = WorkerPoolGuard::new(&queue, WORKER_THREADS);
        for worker_idx in 0..WORKER_THREADS {
            let worker_queue = Arc::clone(&queue);
            let worker_state = Arc::clone(&state);
            let worker_shutdown = Arc::clone(&shutdown);
            let handle = thread::Builder::new()
                .name(format!("hdi-bridge-worker-{worker_idx}"))
                .spawn(move || {
                    while let Some(stream) = worker_queue.pop() {
                        handle_connection(stream, &worker_state, &worker_shutdown);
                    }
                })?;
            workers.push(handle);
        }

        let accept_shutdown = Arc::clone(&shutdown);
        let accept_queue = Arc::clone(&queue);
        let accept_thread = Some(
            thread::Builder::new()
                .name("hdi-bridge-accept".to_string())
                .spawn(move || {
                    accept_loop(listener, &accept_shutdown, &accept_queue);
                })?,
        );

        let worker_threads = workers.disarm();
        let shutdown_handle = ShutdownHandle {
            local_addr,
            shutdown,
            queue,
        };

        Ok(Self {
            shutdown_handle,
            accept_thread,
            worker_threads,
        })
    }

    /// Returns the actual bound loopback socket address (`127.0.0.1:<port>`).
    pub fn local_addr(&self) -> SocketAddr {
        self.shutdown_handle.local_addr
    }

    /// Returns the bound TCP port (useful when started with ephemeral port `0`).
    pub fn port(&self) -> u16 {
        self.shutdown_handle.local_addr.port()
    }

    /// Returns a cloneable [`ShutdownHandle`] that can stop this server without owning it.
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown_handle.clone()
    }

    /// Gracefully stops the listener and joins all background threads.
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if self.accept_thread.is_none() && self.worker_threads.is_empty() {
            return;
        }

        self.shutdown_handle.shutdown();

        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        for handle in self.worker_threads.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

fn accept_loop(listener: TcpListener, shutdown: &AtomicBool, queue: &ConnectionQueue) {
    loop {
        if shutdown.load(Ordering::Acquire) {
            break;
        }

        match listener.accept() {
            Ok((stream, _peer)) => {
                if shutdown.load(Ordering::Acquire) {
                    drop(stream);
                    break;
                }
                queue.push(stream);
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

enum RequestRead {
    Empty,
    TooLarge,
    Head(String),
}

enum RouteOutcome {
    OkPng,
    DynamicPng(Vec<u8>),
    NotFound,
    MethodNotAllowed,
    BadRequest,
}

fn handle_connection(mut stream: TcpStream, state: &BridgeState, shutdown: &AtomicBool) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut buf = [0u8; MAX_REQUEST_BYTES];
    let mut buffered_len = 0usize;

    for req_idx in 0..MAX_KEEPALIVE_REQUESTS {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        let read_timeout = if req_idx == 0 {
            IO_TIMEOUT
        } else {
            KEEPALIVE_IDLE_TIMEOUT
        };
        let _ = stream.set_read_timeout(Some(read_timeout));

        let (outcome, keep_alive) =
            match read_http_request_head(&mut stream, &mut buf, &mut buffered_len) {
                Ok(RequestRead::Empty) => return,
                Ok(RequestRead::TooLarge) => (RouteOutcome::BadRequest, false),
                Ok(RequestRead::Head(head)) => {
                    let outcome = route_request(&head, state);
                    let can_keep_alive = matches!(
                        outcome,
                        RouteOutcome::OkPng | RouteOutcome::DynamicPng(_) | RouteOutcome::NotFound
                    ) && wants_keep_alive(&head)
                        && !shutdown.load(Ordering::Acquire)
                        && req_idx + 1 < MAX_KEEPALIVE_REQUESTS;
                    (outcome, can_keep_alive)
                }
                Err(_) => return,
            };

        let write_ok = match (outcome, keep_alive) {
            (RouteOutcome::OkPng, true) => {
                stream.write_all(&OK_PNG_KEEPALIVE_RESPONSE).is_ok() && stream.flush().is_ok()
            }
            (RouteOutcome::OkPng, false) => {
                stream.write_all(&OK_PNG_RESPONSE).is_ok() && stream.flush().is_ok()
            }
            (RouteOutcome::DynamicPng(png), ka) => {
                let conn = if ka { "keep-alive" } else { "close" };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: {conn}\r\n\r\n",
                    png.len()
                );
                stream.write_all(header.as_bytes()).is_ok()
                    && stream.write_all(&png).is_ok()
                    && stream.flush().is_ok()
            }
            (RouteOutcome::NotFound, true) => {
                stream.write_all(NOT_FOUND_KEEPALIVE_RESPONSE).is_ok() && stream.flush().is_ok()
            }
            (RouteOutcome::NotFound, false) => {
                stream.write_all(NOT_FOUND_RESPONSE).is_ok() && stream.flush().is_ok()
            }
            (RouteOutcome::MethodNotAllowed, _) => {
                stream.write_all(METHOD_NOT_ALLOWED_RESPONSE).is_ok() && stream.flush().is_ok()
            }
            (RouteOutcome::BadRequest, _) => {
                stream.write_all(BAD_REQUEST_RESPONSE).is_ok() && stream.flush().is_ok()
            }
        };

        if !write_ok {
            return;
        }

        if !keep_alive {
            // Full Winsock graceful shutdown for Connection: close responses.
            let _ = stream.shutdown(Shutdown::Write);
            let _ = stream.set_read_timeout(Some(GRACEFUL_DRAIN_TIMEOUT));
            let mut discard = [0u8; 512];
            let mut drained = 0usize;
            while drained < MAX_REQUEST_BYTES {
                match stream.read(&mut discard) {
                    Ok(0) => break,
                    Ok(n) => drained += n,
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            return;
        }
    }
}

fn read_http_request_head(
    stream: &mut TcpStream,
    buf: &mut [u8; MAX_REQUEST_BYTES],
    buffered_len: &mut usize,
) -> io::Result<RequestRead> {
    loop {
        if let Some(end) = find_header_end(&buf[..*buffered_len]) {
            let head = String::from_utf8_lossy(&buf[..end]).into_owned();
            let remaining = *buffered_len - end;
            if remaining > 0 {
                buf.copy_within(end..*buffered_len, 0);
            }
            *buffered_len = remaining;
            return Ok(RequestRead::Head(head));
        }
        if *buffered_len >= buf.len() {
            *buffered_len = 0;
            return Ok(RequestRead::TooLarge);
        }

        match stream.read(&mut buf[*buffered_len..]) {
            Ok(0) => {
                if *buffered_len == 0 {
                    return Ok(RequestRead::Empty);
                }
                let head = String::from_utf8_lossy(&buf[..*buffered_len]).into_owned();
                *buffered_len = 0;
                return Ok(RequestRead::Head(head));
            }
            Ok(n) => {
                *buffered_len += n;
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

fn wants_keep_alive(request_head: &str) -> bool {
    let mut lines = request_head.lines();
    let Some(first_line) = lines.next() else {
        return false;
    };
    let is_http_11 = first_line
        .trim_end_matches('\r')
        .split_whitespace()
        .nth(2)
        .is_some_and(|v| v == "HTTP/1.1");

    let mut has_keep_alive = false;
    for line in lines {
        let trimmed = line.trim_end_matches('\r');
        if let Some((name, value)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("connection")
        {
            for token in value.split(',') {
                let tok = token.trim();
                if tok.eq_ignore_ascii_case("close") {
                    return false;
                }
                if tok.eq_ignore_ascii_case("keep-alive") {
                    has_keep_alive = true;
                }
            }
        }
    }

    is_http_11 || has_keep_alive
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    for idx in 0..buf.len() {
        if idx + 4 <= buf.len() && &buf[idx..idx + 4] == b"\r\n\r\n" {
            return Some(idx + 4);
        }
        if idx + 2 <= buf.len() && &buf[idx..idx + 2] == b"\n\n" {
            return Some(idx + 2);
        }
    }
    None
}

fn route_request(request_head: &str, state: &BridgeState) -> RouteOutcome {
    let Some(raw_first_line) = request_head.lines().next() else {
        return RouteOutcome::BadRequest;
    };
    let first_line = raw_first_line.trim_end_matches('\r');
    let mut parts = first_line.split_whitespace();
    let Some(method) = parts.next() else {
        return RouteOutcome::BadRequest;
    };
    let Some(target) = parts.next() else {
        return RouteOutcome::BadRequest;
    };
    let Some(version) = parts.next() else {
        return RouteOutcome::BadRequest;
    };
    if !version.starts_with("HTTP/") || parts.next().is_some() {
        return RouteOutcome::BadRequest;
    }

    if method != "GET" {
        return RouteOutcome::MethodNotAllowed;
    }

    let without_fragment = target.split_once('#').map_or(target, |(before, _)| before);
    let (path, query) = without_fragment
        .split_once('?')
        .map_or((without_fragment, ""), |(p, q)| (p, q));

    if path == "/heartbeat" {
        let heartbeat = parse_heartbeat_query(query, Instant::now());
        state.record_heartbeat(heartbeat);
        return RouteOutcome::OkPng;
    }

    if path == "/settings" {
        let updated = apply_settings_query(query, &state.settings());
        state.update_settings(updated);
        return RouteOutcome::OkPng;
    }

    if path == "/settings/rg" {
        let (r, g, _) = state.settings().rgb_bytes();
        let png = encode_transparent_1bit_png((u32::from(r) + 1) * 2, (u32::from(g) + 1) * 2);
        return RouteOutcome::DynamicPng(png);
    }

    if path == "/settings/ba" {
        let s = state.settings();
        let (_, _, b) = s.rgb_bytes();
        let alpha_and_shape = u32::from(s.alpha)
            + if s.shape == HighlightShape::Wedge {
                128
            } else {
                0
            };
        let png = encode_transparent_1bit_png((u32::from(b) + 1) * 2, (alpha_and_shape + 1) * 2);
        return RouteOutcome::DynamicPng(png);
    }

    if path == "/settings/timing" {
        let s = state.settings();
        let hold_step = ((s.hold_ms / 10) as u32 + 1) * 2;
        let fade_step = ((s.fade_ms / 10) as u32 + 1) * 2;
        let png = encode_transparent_1bit_png(hold_step, fade_step);
        return RouteOutcome::DynamicPng(png);
    }

    if path == "/settings/filter" {
        let s = state.settings();
        let min_dmg_dim = (s.min_damage + 1) * 2;
        let png = encode_transparent_1bit_png(min_dmg_dim, 2);
        return RouteOutcome::DynamicPng(png);
    }

    if let Some(slot_index) = parse_slot_index(path) {
        if state.is_slot_active(slot_index) {
            state.slot_200_count.fetch_add(1, Ordering::Relaxed);
            return RouteOutcome::OkPng;
        }
        state.slot_404_count.fetch_add(1, Ordering::Relaxed);
        return RouteOutcome::NotFound;
    }

    RouteOutcome::NotFound
}

fn parse_slot_index(path: &str) -> Option<usize> {
    let raw_slot = path.strip_prefix("/slot/")?;
    if raw_slot.is_empty()
        || (raw_slot.len() > 1 && raw_slot.starts_with('0'))
        || !raw_slot.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let slot = raw_slot.parse::<usize>().ok()?;
    (slot < SLOT_COUNT).then_some(slot)
}

fn apply_settings_query(query: &str, current: &HighlightSettings) -> HighlightSettings {
    let mut next = current.sanitized();
    let mut reset_requested = false;

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == "reset" {
            let val = percent_decode(raw_value);
            let trimmed = val.trim();
            if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
                reset_requested = true;
            }
        }
    }

    if reset_requested {
        return HighlightSettings::default();
    }

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let decoded = percent_decode(raw_value);
        let trimmed = decoded.trim();
        match key {
            "color" => {
                if let Some(normalized) = normalize_hex_color(trimmed) {
                    next.color = normalized;
                }
            }
            "alpha" => {
                if let Ok(parsed) = trimmed.parse::<i64>() {
                    next.alpha = parsed.clamp(0, 100) as u8;
                }
            }
            "hold_ms" => {
                if let Ok(parsed) = trimmed.parse::<i64>() {
                    next.hold_ms = parsed.clamp(MIN_HOLD_MS as i64, MAX_HOLD_MS as i64) as u64;
                }
            }
            "fade_ms" => {
                if let Ok(parsed) = trimmed.parse::<i64>() {
                    next.fade_ms = parsed.clamp(MIN_FADE_MS as i64, MAX_FADE_MS as i64) as u64;
                }
            }
            "shape" => {
                if let Some(shape) = HighlightShape::parse(trimmed) {
                    next.shape = shape;
                }
            }
            "min_damage" => {
                if let Ok(parsed) = trimmed.parse::<i64>() {
                    next.min_damage = parsed
                        .clamp(MIN_DAMAGE_THRESHOLD as i64, MAX_DAMAGE_THRESHOLD as i64)
                        as u32;
                }
            }
            _ => {}
        }
    }

    next.sanitized()
}

fn parse_heartbeat_query(query: &str, received_at: Instant) -> Heartbeat {
    let mut clock_raw = String::new();
    let mut slots = 0usize;
    let mut heroes = Vec::new();
    let mut dead_mask = 0u16;
    let mut seq = 0u64;

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "clock" => {
                clock_raw = percent_decode(raw_value);
            }
            "slots" => {
                slots = percent_decode(raw_value)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0);
            }
            "heroes" => {
                heroes = parse_heroes_csv(raw_value);
            }
            "dead" => {
                dead_mask =
                    percent_decode(raw_value).trim().parse::<u16>().unwrap_or(0) & SLOT_MASK_ALL;
            }
            "t" => {
                seq = percent_decode(raw_value).trim().parse::<u64>().unwrap_or(0);
            }
            _ => {}
        }
    }

    let clock_sec = parse_game_clock(&clock_raw);

    Heartbeat {
        clock_raw,
        clock_sec,
        slots,
        heroes,
        dead_mask,
        seq,
        received_at,
    }
}

fn parse_heroes_csv(raw_value: &str) -> Vec<String> {
    if raw_value.is_empty() {
        return Vec::new();
    }
    if raw_value.contains(',') {
        raw_value.split(',').map(percent_decode).collect()
    } else {
        percent_decode(raw_value)
            .split(',')
            .map(str::to_string)
            .collect()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;

    while idx < bytes.len() {
        match bytes[idx] {
            b'%' if idx + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (from_hex(bytes[idx + 1]), from_hex(bytes[idx + 2])) {
                    out.push((hi << 4) | lo);
                    idx += 3;
                    continue;
                }
                out.push(b'%');
                idx += 1;
            }
            b'+' => {
                out.push(b' ');
                idx += 1;
            }
            byte => {
                out.push(byte);
                idx += 1;
            }
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    struct HttpResponse {
        status_line: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl HttpResponse {
        fn status_code(&self) -> u16 {
            self.status_line
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse::<u16>().ok())
                .expect("valid HTTP status line")
        }

        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    fn send_raw_request(addr: SocketAddr, raw_request: &[u8]) -> HttpResponse {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
            .expect("connect to local bridge server");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .expect("set write timeout");
        stream.write_all(raw_request).expect("write HTTP request");
        stream.flush().expect("flush HTTP request");

        let mut raw_response = Vec::new();
        stream
            .read_to_end(&mut raw_response)
            .expect("read HTTP response");

        let split_at = raw_response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("HTTP header/body delimiter");
        let header_str = std::str::from_utf8(&raw_response[..split_at]).expect("UTF-8 headers");
        let body = raw_response[split_at + 4..].to_vec();

        let mut lines = header_str.split("\r\n");
        let status_line = lines.next().expect("status line").to_string();
        let headers = lines
            .filter_map(|line| {
                let (k, v) = line.split_once(':')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect();

        HttpResponse {
            status_line,
            headers,
            body,
        }
    }

    fn http_get(addr: SocketAddr, target: &str) -> HttpResponse {
        let req = format!("GET {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        send_raw_request(addr, req.as_bytes())
    }

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        !crc
    }

    #[test]
    fn heartbeat_updates_clock_roster_and_dead_mask() {
        let state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        let resp = http_get(
            server.local_addr(),
            "/heartbeat?clock=14:22&slots=12&heroes=Abrams,Mo%20%26%20Krill,Seven&dead=5&t=101",
        );

        assert_eq!(resp.status_code(), 200);
        assert_eq!(resp.header("content-type"), Some("image/png"));
        assert_eq!(resp.header("cache-control"), Some("no-store"));
        assert!(resp.body.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(resp.body, TRANSPARENT_1X1_PNG);

        let hb = state
            .latest_heartbeat()
            .expect("heartbeat should be recorded");
        assert_eq!(hb.clock_raw, "14:22");
        assert_eq!(hb.clock_sec, Some(862.0));
        assert_eq!(hb.slots, 12);
        assert_eq!(hb.heroes, vec!["Abrams", "Mo & Krill", "Seven"]);
        assert_eq!(hb.dead_mask, 5);
        assert_eq!(hb.seq, 101);
        assert_eq!(state.heartbeat_count(), 1);

        server.shutdown();
    }

    #[test]
    fn slot_returns_200_valid_png_when_active_and_404_when_inactive() {
        let state = Arc::new(BridgeState::new());
        state.set_active_mask((1 << 0) | (1 << 11));
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        for (slot, seq) in [(0usize, 1u64), (11usize, 2u64)] {
            let resp = http_get(server.local_addr(), &format!("/slot/{slot}?t={seq}"));
            assert_eq!(resp.status_code(), 200, "slot {slot} should be active");
            assert_eq!(resp.header("content-type"), Some("image/png"));
            assert_eq!(resp.header("cache-control"), Some("no-store"));
            assert!(resp.body.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(resp.body, TRANSPARENT_1X1_PNG);
        }

        for slot in 1..=10 {
            let seq = slot + 2;
            let resp = http_get(server.local_addr(), &format!("/slot/{slot}?t={seq}"));
            assert_eq!(resp.status_code(), 404, "slot {slot} should be inactive");
            assert_eq!(resp.header("cache-control"), Some("no-store"));
            assert!(resp.body.is_empty());
        }

        server.shutdown();
    }

    #[test]
    fn out_of_range_slots_and_unknown_routes_return_404() {
        let state = Arc::new(BridgeState::new());
        state.set_active_mask(u16::MAX);
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        for target in [
            "/slot/12",
            "/slot/12?t=99",
            "/slot/-1",
            "/slot/+0",
            "/slot/notanumber",
            "/slot/abc",
            "/slot/",
            "/slot/0/extra",
            "/unknown",
            "/",
        ] {
            let resp = http_get(server.local_addr(), target);
            assert_eq!(
                resp.status_code(),
                404,
                "expected 404 for target '{target}'"
            );
            assert_eq!(resp.header("cache-control"), Some("no-store"));
            assert!(resp.body.is_empty());
        }

        server.shutdown();
    }

    #[test]
    fn parse_game_clock_formats() {
        assert_eq!(parse_game_clock("0:00"), Some(0.0));
        assert_eq!(parse_game_clock("09:05"), Some(545.0));
        assert_eq!(parse_game_clock("12:34"), Some(754.0));
        assert_eq!(parse_game_clock("1:02:03"), Some(3723.0));
        assert_eq!(parse_game_clock("1:05:09"), Some(3909.0));
        assert_eq!(parse_game_clock("-0:15"), Some(-15.0));
        assert_eq!(parse_game_clock("-0:20"), Some(-20.0));
        assert_eq!(parse_game_clock(" -0:00 "), Some(0.0));

        assert_eq!(parse_game_clock(""), None);
        assert_eq!(parse_game_clock("   "), None);
        assert_eq!(parse_game_clock("invalid"), None);
        assert_eq!(parse_game_clock("42"), None);
        assert_eq!(parse_game_clock("0:60"), None);
        assert_eq!(parse_game_clock("1:60:00"), None);
        assert_eq!(parse_game_clock("0:-15"), None);
        assert_eq!(parse_game_clock("0:+15"), None);
        assert_eq!(parse_game_clock("--0:15"), None);
        assert_eq!(parse_game_clock("1:02:03:04"), None);
    }

    #[test]
    fn server_binds_strictly_to_loopback() {
        let state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, state).expect("bind loopback ephemeral port");
        let addr = server.local_addr();

        assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(addr.port(), 0);
        assert_eq!(server.port(), addr.port());

        let shutdown_start = Instant::now();
        server.shutdown();
        assert!(
            shutdown_start.elapsed() < Duration::from_secs(2),
            "shutdown should complete promptly without hanging"
        );

        // Listener socket is closed once shutdown returns.
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_err());
    }

    #[test]
    fn png_payload_has_valid_header_dimensions_and_crcs() {
        assert_eq!(&TRANSPARENT_1X1_PNG[..8], b"\x89PNG\r\n\x1a\n");

        let mut cursor = 8usize;
        let mut saw_ihdr = false;
        let mut saw_idat = false;
        let mut saw_iend = false;

        while cursor < TRANSPARENT_1X1_PNG.len() {
            let chunk_len = u32::from_be_bytes(
                TRANSPARENT_1X1_PNG[cursor..cursor + 4]
                    .try_into()
                    .expect("chunk length"),
            ) as usize;
            let chunk_type = &TRANSPARENT_1X1_PNG[cursor + 4..cursor + 8];
            let chunk_data = &TRANSPARENT_1X1_PNG[cursor + 8..cursor + 8 + chunk_len];
            let expected_crc = u32::from_be_bytes(
                TRANSPARENT_1X1_PNG[cursor + 8 + chunk_len..cursor + 12 + chunk_len]
                    .try_into()
                    .expect("chunk crc"),
            );
            let actual_crc = crc32_ieee(&TRANSPARENT_1X1_PNG[cursor + 4..cursor + 8 + chunk_len]);
            assert_eq!(
                actual_crc, expected_crc,
                "CRC mismatch for chunk {:?}",
                chunk_type
            );

            match chunk_type {
                b"IHDR" => {
                    saw_ihdr = true;
                    assert_eq!(chunk_len, 13);
                    assert_eq!(&chunk_data[0..4], &1u32.to_be_bytes());
                    assert_eq!(&chunk_data[4..8], &1u32.to_be_bytes());
                    assert_eq!(chunk_data[8], 8);
                    assert_eq!(chunk_data[9], 6);
                }
                b"IDAT" => saw_idat = true,
                b"IEND" => {
                    saw_iend = true;
                    assert_eq!(chunk_len, 0);
                }
                _ => {}
            }

            cursor += 12 + chunk_len;
        }

        assert_eq!(cursor, TRANSPARENT_1X1_PNG.len());
        assert!(saw_ihdr && saw_idat && saw_iend);
    }

    #[test]
    fn heartbeat_handles_utf8_percent_encoding_negative_clock_and_empty_params() {
        let state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        // Encoded UTF-8 ("Абрамс" = %D0%90%D0%B1%D1%80%D0%B0%D0%BC%D1%81) and negative clock (-0:20).
        let resp = http_get(
            server.local_addr(),
            "/heartbeat?clock=-0%3A20&slots=2&heroes=%D0%90%D0%B1%D1%80%D0%B0%D0%BC%D1%81,Mo+%26+Krill&dead=0&t=7",
        );
        assert_eq!(resp.status_code(), 200);

        let hb = state.latest_heartbeat().expect("first heartbeat");
        assert_eq!(hb.clock_raw, "-0:20");
        assert_eq!(hb.clock_sec, Some(-20.0));
        assert_eq!(hb.heroes, vec!["Абрамс", "Mo & Krill"]);
        assert_eq!(hb.seq, 7);

        // Missing/empty query parameters must not panic and should reset safely.
        let resp_empty = http_get(server.local_addr(), "/heartbeat");
        assert_eq!(resp_empty.status_code(), 200);

        let hb2 = state.latest_heartbeat().expect("second heartbeat");
        assert_eq!(hb2.clock_raw, "");
        assert_eq!(hb2.clock_sec, None);
        assert_eq!(hb2.slots, 0);
        assert!(hb2.heroes.is_empty());
        assert_eq!(hb2.dead_mask, 0);
        assert_eq!(hb2.seq, 0);
        assert_eq!(state.heartbeat_count(), 2);

        server.shutdown();
    }

    #[test]
    fn non_get_methods_and_malformed_requests_do_not_panic() {
        let state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        let post_resp = send_raw_request(
            server.local_addr(),
            b"POST /heartbeat HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n",
        );
        assert_eq!(post_resp.status_code(), 405);
        assert_eq!(post_resp.header("allow"), Some("GET"));
        assert_eq!(post_resp.header("cache-control"), Some("no-store"));

        let bad_resp = send_raw_request(server.local_addr(), b"GARBAGE_LINE\r\n\r\n");
        assert_eq!(bad_resp.status_code(), 400);

        let oversized = vec![b'A'; MAX_REQUEST_BYTES + 128];
        let oversized_resp = send_raw_request(server.local_addr(), &oversized);
        assert_eq!(oversized_resp.status_code(), 400);

        // Server remains healthy after malformed requests.
        state.set_slot_active(3, true);
        let healthy = http_get(server.local_addr(), "/slot/3?t=1");
        assert_eq!(healthy.status_code(), 200);

        server.shutdown();
    }

    #[test]
    fn concurrent_requests_and_slot_array_api() {
        let state = Arc::new(BridgeState::new());
        let mut expected = [false; SLOT_COUNT];
        expected[2] = true;
        expected[5] = true;
        expected[9] = true;
        state.set_active_slots(expected);
        assert_eq!(state.active_slots(), expected);

        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");
        let addr = server.local_addr();

        let mut clients = Vec::new();
        for slot in 0..SLOT_COUNT {
            clients.push(thread::spawn(move || {
                for seq in 0..4 {
                    let resp = http_get(addr, &format!("/slot/{slot}?t={seq}"));
                    let expected_status = if matches!(slot, 2 | 5 | 9) { 200 } else { 404 };
                    assert_eq!(resp.status_code(), expected_status);
                }
            }));
        }

        for client in clients {
            client.join().expect("client thread should succeed");
        }

        // Rely on Drop for cleanup to verify Drop shuts down cleanly too.
        drop(server);
    }

    #[test]
    fn heartbeat_masks_dead_mask_to_twelve_bits() {
        let state = Arc::new(BridgeState::new());
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        let resp_all = http_get(
            server.local_addr(),
            "/heartbeat?clock=1:00&slots=12&dead=65535&t=1",
        );
        assert_eq!(resp_all.status_code(), 200);
        assert_eq!(
            state
                .latest_heartbeat()
                .expect("all-bits heartbeat")
                .dead_mask,
            SLOT_MASK_ALL
        );

        // Bit 12 (4096) alone must be masked off cleanly to 0.
        let resp_high_only = http_get(
            server.local_addr(),
            "/heartbeat?clock=1:01&slots=12&dead=4096&t=2",
        );
        assert_eq!(resp_high_only.status_code(), 200);
        assert_eq!(
            state
                .latest_heartbeat()
                .expect("high-bit-only heartbeat")
                .dead_mask,
            0
        );

        // 0xF005 (61445) keeps only the low 12 bits (0x0005).
        let resp_mixed = http_get(
            server.local_addr(),
            "/heartbeat?clock=1:02&slots=12&dead=61445&t=3",
        );
        assert_eq!(resp_mixed.status_code(), 200);
        assert_eq!(
            state.latest_heartbeat().expect("mixed heartbeat").dead_mask,
            0x0005
        );

        server.shutdown();
    }

    #[test]
    fn leading_zero_slot_paths_return_404() {
        let state = Arc::new(BridgeState::new());
        state.set_active_mask(SLOT_MASK_ALL);
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");

        for canonical in ["/slot/0", "/slot/1", "/slot/10", "/slot/11"] {
            let resp = http_get(server.local_addr(), canonical);
            assert_eq!(
                resp.status_code(),
                200,
                "canonical path '{canonical}' should return 200"
            );
        }

        for non_canonical in [
            "/slot/00",
            "/slot/01",
            "/slot/00?t=1",
            "/slot/01?t=2",
            "/slot/001",
            "/slot/010",
            "/slot/011",
        ] {
            let resp = http_get(server.local_addr(), non_canonical);
            assert_eq!(
                resp.status_code(),
                404,
                "leading-zero path '{non_canonical}' should return 404"
            );
            assert_eq!(resp.header("cache-control"), Some("no-store"));
            assert!(resp.body.is_empty());
        }

        server.shutdown();
    }

    #[test]
    fn shutdown_handle_stops_server_cleanly() {
        let state = Arc::new(BridgeState::new());
        state.set_slot_active(0, true);
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind bridge");
        let addr = server.local_addr();
        let handle = server.shutdown_handle();
        let handle_clone = handle.clone();

        assert!(!handle.is_shutdown());
        assert_eq!(http_get(addr, "/slot/0?t=1").status_code(), 200);

        let trigger = thread::spawn(move || {
            handle_clone.shutdown();
        });
        trigger.join().expect("shutdown trigger thread");
        assert!(handle.is_shutdown());

        // Calling shutdown repeatedly via the handle is safe and idempotent.
        handle.shutdown();

        let deadline = Instant::now() + Duration::from_secs(2);
        while TcpStream::connect_timeout(&addr, Duration::from_millis(50)).is_ok() {
            assert!(
                Instant::now() < deadline,
                "server should stop accepting connections after handle.shutdown()"
            );
            thread::sleep(Duration::from_millis(10));
        }

        let teardown_start = Instant::now();
        server.shutdown();
        assert!(
            teardown_start.elapsed() < Duration::from_secs(2),
            "subsequent server.shutdown() should complete promptly"
        );
    }

    #[test]
    fn keep_alive_serves_multiple_requests_on_single_connection() {
        let state = Arc::new(BridgeState::new());
        state.set_slot_active(4, true);
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind loopback");
        let addr = server.local_addr();

        let mut stream =
            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).expect("connect keep-alive");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set read timeout");

        // Pipeline two HTTP/1.1 requests on a single TCP connection (second with Connection: close).
        let combined = format!(
            "GET /slot/4?t=1 HTTP/1.1\r\nHost: {addr}\r\nConnection: keep-alive\r\n\r\n\
             GET /slot/5?t=2 HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(combined.as_bytes()).expect("write");
        stream.flush().expect("flush");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read both responses");
        let expected_len = OK_PNG_KEEPALIVE_RESPONSE.len() + NOT_FOUND_RESPONSE.len();
        assert_eq!(raw.len(), expected_len);
        assert_eq!(
            &raw[..OK_PNG_KEEPALIVE_RESPONSE.len()],
            &OK_PNG_KEEPALIVE_RESPONSE
        );
        assert_eq!(&raw[OK_PNG_KEEPALIVE_RESPONSE.len()..], NOT_FOUND_RESPONSE);
        assert_eq!(state.slot_200_count(), 1);
        assert_eq!(state.slot_404_count(), 1);

        server.shutdown();
    }

    #[test]
    fn settings_endpoint_parses_clamps_and_resets_defaults() {
        let state = Arc::new(BridgeState::new());
        assert_eq!(state.settings(), HighlightSettings::default());
        assert_eq!(state.settings_version(), 0);

        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind loopback");
        let addr = server.local_addr();

        // Valid update with URL-encoded '#' color, opacity, hold_ms, fade_ms, wedge shape, and min_damage.
        let resp = send_raw_request(
            addr,
            b"GET /settings?color=%2300e5ff&alpha=75&hold_ms=1200&fade_ms=500&shape=wedge&min_damage=25&t=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(resp.status_code(), 200);
        assert_eq!(resp.body, TRANSPARENT_1X1_PNG);
        assert_eq!(state.settings_version(), 1);
        assert_eq!(
            state.settings(),
            HighlightSettings {
                color: "#00E5FF".to_string(),
                alpha: 75,
                hold_ms: 1200,
                fade_ms: 500,
                shape: HighlightShape::Wedge,
                min_damage: 25,
            }
        );

        // Out-of-range values clamp cleanly; invalid color and shape preserve previous values.
        let resp2 = send_raw_request(
            addr,
            b"GET /settings?color=nothex&alpha=250&hold_ms=99999&fade_ms=-20&shape=triangle&min_damage=999&t=2 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(resp2.status_code(), 200);
        assert_eq!(state.settings_version(), 2);
        assert_eq!(
            state.settings(),
            HighlightSettings {
                color: "#00E5FF".to_string(),
                alpha: 100,
                hold_ms: MAX_HOLD_MS,
                fade_ms: MIN_FADE_MS,
                shape: HighlightShape::Wedge,
                min_damage: MAX_DAMAGE_THRESHOLD,
            }
        );

        // Lower bound clamping on hold_ms, alpha, & min_damage, plus explicit circle shape.
        let resp3 = send_raw_request(
            addr,
            b"GET /settings?color=22aa44&alpha=-5&hold_ms=10&fade_ms=9999&shape=circle&min_damage=0&t=3 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(resp3.status_code(), 200);
        assert_eq!(
            state.settings(),
            HighlightSettings {
                color: "#22AA44".to_string(),
                alpha: 0,
                hold_ms: MIN_HOLD_MS,
                fade_ms: MAX_FADE_MS,
                shape: HighlightShape::Circle,
                min_damage: MIN_DAMAGE_THRESHOLD,
            }
        );

        // reset=1 restores exact production defaults (#FF5A00, 100%, 650ms, 350ms, Wedge, 1 HP).
        let resp_reset = send_raw_request(
            addr,
            b"GET /settings?reset=1&t=4 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(resp_reset.status_code(), 200);
        assert_eq!(state.settings(), HighlightSettings::default());
        assert_eq!(state.settings().color, "#FF5A00");
        assert_eq!(state.settings().alpha, 100);
        assert_eq!(state.settings().hold_ms, 650);
        assert_eq!(state.settings().fade_ms, 350);
        assert_eq!(state.settings().shape, HighlightShape::Wedge);
        assert_eq!(state.settings().min_damage, 1);

        server.shutdown();
    }

    #[test]
    fn highlight_settings_toml_round_trip_and_sanitization() {
        let custom = HighlightSettings {
            color: "#33bbff".to_string(),
            alpha: 80,
            hold_ms: 950,
            fade_ms: 450,
            shape: HighlightShape::Circle,
            min_damage: 35,
        };
        let toml = custom.to_toml_string();
        let parsed = HighlightSettings::from_toml_str(&toml);
        assert_eq!(
            parsed,
            HighlightSettings {
                color: "#33BBFF".to_string(),
                alpha: 80,
                hold_ms: 950,
                fade_ms: 450,
                shape: HighlightShape::Circle,
                min_damage: 35,
            }
        );

        let malformed = "color = \"bad\"\nalpha = 999\nhold_ms = 5\nfade_ms = 9999\nshape = \"hexagon\"\nmin_damage = 500\n";
        let sanitized = HighlightSettings::from_toml_str(malformed);
        assert_eq!(sanitized.color, DEFAULT_HIGHLIGHT_COLOR);
        assert_eq!(sanitized.alpha, 100);
        assert_eq!(sanitized.hold_ms, MIN_HOLD_MS);
        assert_eq!(sanitized.fade_ms, MAX_FADE_MS);
        assert_eq!(sanitized.shape, HighlightShape::Wedge);
        assert_eq!(sanitized.min_damage, MAX_DAMAGE_THRESHOLD);
    }

    #[test]
    fn settings_sync_png_endpoints_encode_exact_persisted_dimensions() {
        let persisted = HighlightSettings {
            color: "#12AB34".to_string(),
            alpha: 75,
            hold_ms: 1_250,
            fade_ms: 450,
            shape: HighlightShape::Wedge,
            min_damage: 45,
        };
        let state = Arc::new(BridgeState::with_settings(persisted));
        let server = BridgeServer::bind(0, Arc::clone(&state)).expect("bind loopback");
        let addr = server.local_addr();

        let parse_png_dims = |body: &[u8]| -> (u32, u32) {
            assert!(body.len() > 33, "PNG too small");
            assert_eq!(
                &body[0..8],
                &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
            );
            assert_eq!(&body[12..16], b"IHDR");
            let w = u32::from_be_bytes([body[16], body[17], body[18], body[19]]);
            let h = u32::from_be_bytes([body[20], body[21], body[22], body[23]]);
            assert_eq!(&body[body.len() - 8..body.len() - 4], b"IEND");
            (w, h)
        };

        let rg = send_raw_request(
            addr,
            b"GET /settings/rg?t=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(rg.status_code(), 200);
        assert_eq!(parse_png_dims(&rg.body), ((0x12 + 1) * 2, (0xAB + 1) * 2));

        let ba = send_raw_request(
            addr,
            b"GET /settings/ba?t=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(ba.status_code(), 200);
        assert_eq!(
            parse_png_dims(&ba.body),
            ((0x34 + 1) * 2, (75 + 128 + 1) * 2)
        );

        let timing = send_raw_request(
            addr,
            b"GET /settings/timing?t=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(timing.status_code(), 200);
        assert_eq!(parse_png_dims(&timing.body), ((125 + 1) * 2, (45 + 1) * 2));

        let filter = send_raw_request(
            addr,
            b"GET /settings/filter?t=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(filter.status_code(), 200);
        assert_eq!(parse_png_dims(&filter.body), ((45 + 1) * 2, 2));

        server.shutdown();
    }
}
