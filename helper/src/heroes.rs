//! Multi-locale Deadlock **Hero Resolver** (`m_nHeroID` <-> displayed Hero name).
//!
//! Deadlock's Panorama top-bar streams the live left-to-right 12-Hero roster via
//! `/heartbeat?heroes=...` in whichever client language the **Spectator** or
//! **Caster** uses, while `haste` damage events identify victims by numeric
//! `m_nHeroID`. This module bridges the two completely offline:
//!
//! - Seeds a built-in canonical `m_nHeroID` <-> internal `hero_*` key <-> English
//!   display-name table covering Deadlock's playable roster (including build `6895`
//!   Heroes) so portable runs and unit tests work with zero external files.
//! - Optionally scans a local Deadlock installation's
//!   `game/citadel/resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_*.txt`
//!   files (supporting UTF-8 with/without BOM, UTF-16 LE/BE BOM, `//` comments,
//!   escaped quoted strings, and `:n` noun suffixes) and merges every discovered
//!   locale on top of the built-in fallback.
//! - Degrades gracefully without panicking if `deadlock_dir` is `None`, missing,
//!   or contains unreadable/malformed files.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Number of top-bar portrait slots tracked for a standard 6v6 Deadlock match.
pub const ROSTER_SLOTS: usize = 12;

const LOCALIZATION_SUBPATH: [&str; 5] = [
    "game",
    "citadel",
    "resource",
    "localization",
    "citadel_gc_hero_names",
];
const HERO_NAMES_FILE_PREFIX: &str = "citadel_gc_hero_names_";
const HERO_NAMES_ENGLISH_FILE: &str = "citadel_gc_hero_names_english.txt";
const MAX_KV_BLOCK_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy)]
struct BuiltinHero {
    hero_id: u32,
    internal_key: &'static str,
    display_name: &'static str,
}

/// Playable Deadlock Hero table derived from Valve's `heroes.vdata` and
/// `citadel_gc_english.txt` (38 playable Heroes, including build `6895`).
///
/// Always seeded ahead of [`BUILTIN_HERO_LABS`] and given priority so no
/// Hero Labs entry can ever shadow a playable Hero or locale override.
const BUILTIN_PLAYABLE_HEROES: &[BuiltinHero] = &[
    BuiltinHero {
        hero_id: 1,
        internal_key: "hero_inferno",
        display_name: "Infernus",
    },
    BuiltinHero {
        hero_id: 2,
        internal_key: "hero_gigawatt",
        display_name: "Seven",
    },
    BuiltinHero {
        hero_id: 3,
        internal_key: "hero_hornet",
        display_name: "Vindicta",
    },
    BuiltinHero {
        hero_id: 4,
        internal_key: "hero_ghost",
        display_name: "Lady Geist",
    },
    BuiltinHero {
        hero_id: 6,
        internal_key: "hero_atlas",
        display_name: "Abrams",
    },
    BuiltinHero {
        hero_id: 7,
        internal_key: "hero_wraith",
        display_name: "Wraith",
    },
    BuiltinHero {
        hero_id: 8,
        internal_key: "hero_forge",
        display_name: "McGinnis",
    },
    BuiltinHero {
        hero_id: 10,
        internal_key: "hero_chrono",
        display_name: "Paradox",
    },
    BuiltinHero {
        hero_id: 11,
        internal_key: "hero_dynamo",
        display_name: "Dynamo",
    },
    BuiltinHero {
        hero_id: 12,
        internal_key: "hero_kelvin",
        display_name: "Kelvin",
    },
    BuiltinHero {
        hero_id: 13,
        internal_key: "hero_haze",
        display_name: "Haze",
    },
    BuiltinHero {
        hero_id: 14,
        internal_key: "hero_astro",
        display_name: "Holliday",
    },
    BuiltinHero {
        hero_id: 15,
        internal_key: "hero_bebop",
        display_name: "Bebop",
    },
    BuiltinHero {
        hero_id: 16,
        internal_key: "hero_nano",
        display_name: "Calico",
    },
    BuiltinHero {
        hero_id: 17,
        internal_key: "hero_orion",
        display_name: "Grey Talon",
    },
    BuiltinHero {
        hero_id: 18,
        internal_key: "hero_krill",
        display_name: "Mo & Krill",
    },
    BuiltinHero {
        hero_id: 19,
        internal_key: "hero_shiv",
        display_name: "Shiv",
    },
    BuiltinHero {
        hero_id: 20,
        internal_key: "hero_tengu",
        display_name: "Ivy",
    },
    BuiltinHero {
        hero_id: 25,
        internal_key: "hero_warden",
        display_name: "Warden",
    },
    BuiltinHero {
        hero_id: 27,
        internal_key: "hero_yamato",
        display_name: "Yamato",
    },
    BuiltinHero {
        hero_id: 31,
        internal_key: "hero_lash",
        display_name: "Lash",
    },
    BuiltinHero {
        hero_id: 35,
        internal_key: "hero_viscous",
        display_name: "Viscous",
    },
    BuiltinHero {
        hero_id: 50,
        internal_key: "hero_synth",
        display_name: "Pocket",
    },
    BuiltinHero {
        hero_id: 52,
        internal_key: "hero_mirage",
        display_name: "Mirage",
    },
    BuiltinHero {
        hero_id: 58,
        internal_key: "hero_viper",
        display_name: "Vyper",
    },
    BuiltinHero {
        hero_id: 60,
        internal_key: "hero_magician",
        display_name: "Sinclair",
    },
    BuiltinHero {
        hero_id: 63,
        internal_key: "hero_vampirebat",
        display_name: "Mina",
    },
    BuiltinHero {
        hero_id: 64,
        internal_key: "hero_drifter",
        display_name: "Drifter",
    },
    BuiltinHero {
        hero_id: 65,
        internal_key: "hero_priest",
        display_name: "Venator",
    },
    BuiltinHero {
        hero_id: 66,
        internal_key: "hero_frank",
        display_name: "Victor",
    },
    BuiltinHero {
        hero_id: 67,
        internal_key: "hero_bookworm",
        display_name: "Paige",
    },
    BuiltinHero {
        hero_id: 69,
        internal_key: "hero_doorman",
        display_name: "The Doorman",
    },
    BuiltinHero {
        hero_id: 72,
        internal_key: "hero_punkgoat",
        display_name: "Billy",
    },
    BuiltinHero {
        hero_id: 76,
        internal_key: "hero_necro",
        display_name: "Graves",
    },
    BuiltinHero {
        hero_id: 77,
        internal_key: "hero_fencer",
        display_name: "Apollo",
    },
    BuiltinHero {
        hero_id: 79,
        internal_key: "hero_familiar",
        display_name: "Rem",
    },
    BuiltinHero {
        hero_id: 80,
        internal_key: "hero_werewolf",
        display_name: "Silver",
    },
    BuiltinHero {
        hero_id: 81,
        internal_key: "hero_unicorn",
        display_name: "Celeste",
    },
    BuiltinHero {
        hero_id: 84,
        internal_key: "hero_ratking",
        display_name: "Rat King",
    },
    BuiltinHero {
        hero_id: 85,
        internal_key: "hero_chessmaster",
        display_name: "Solomon",
    },
    BuiltinHero {
        hero_id: 86,
        internal_key: "hero_artist",
        display_name: "Violet",
    },
    BuiltinHero {
        hero_id: 87,
        internal_key: "hero_nurse",
        display_name: "Nurse Harrow",
    },
    BuiltinHero {
        hero_id: 88,
        internal_key: "hero_baba",
        display_name: "Baba",
    },
    BuiltinHero {
        hero_id: 89,
        internal_key: "hero_deadpack",
        display_name: "Deadman Danny",
    },
];

/// Hero Labs / experimental / upcoming Heroes present in `heroes.vdata`.
///
/// Seeded strictly after [`BUILTIN_PLAYABLE_HEROES`] and prevented from
/// shadowing any playable Hero name mapping.
const BUILTIN_HERO_LABS: &[BuiltinHero] = &[
    BuiltinHero {
        hero_id: 21,
        internal_key: "hero_kali",
        display_name: "Kali",
    },
    BuiltinHero {
        hero_id: 38,
        internal_key: "hero_gunslinger",
        display_name: "Gunslinger",
    },
    BuiltinHero {
        hero_id: 39,
        internal_key: "hero_yakuza",
        display_name: "The Boss",
    },
    BuiltinHero {
        hero_id: 47,
        internal_key: "hero_tokamak",
        display_name: "Tokamak",
    },
    BuiltinHero {
        hero_id: 48,
        internal_key: "hero_wrecker",
        display_name: "Wrecker",
    },
    BuiltinHero {
        hero_id: 49,
        internal_key: "hero_rutger",
        display_name: "Rutger",
    },
    BuiltinHero {
        hero_id: 51,
        internal_key: "hero_thumper",
        display_name: "Thumper",
    },
    BuiltinHero {
        hero_id: 53,
        internal_key: "hero_slork",
        display_name: "Fathom",
    },
    BuiltinHero {
        hero_id: 54,
        internal_key: "hero_cadence",
        display_name: "Cadence",
    },
    BuiltinHero {
        hero_id: 56,
        internal_key: "hero_bomber",
        display_name: "Bomber",
    },
    BuiltinHero {
        hero_id: 57,
        internal_key: "hero_shieldguy",
        display_name: "Shield Guy",
    },
    BuiltinHero {
        hero_id: 59,
        internal_key: "hero_vandal",
        display_name: "Vandal",
    },
    BuiltinHero {
        hero_id: 61,
        internal_key: "hero_trapper",
        display_name: "Trapper",
    },
    BuiltinHero {
        hero_id: 62,
        internal_key: "hero_operative",
        display_name: "Raven",
    },
    BuiltinHero {
        hero_id: 68,
        internal_key: "hero_boho",
        display_name: "Boho",
    },
    BuiltinHero {
        hero_id: 70,
        internal_key: "hero_skyrunner",
        display_name: "Skyrunner",
    },
    BuiltinHero {
        hero_id: 71,
        internal_key: "hero_swan",
        display_name: "Swan",
    },
    BuiltinHero {
        hero_id: 73,
        internal_key: "hero_druid",
        display_name: "Druid",
    },
    BuiltinHero {
        hero_id: 74,
        internal_key: "hero_graf",
        display_name: "Graf",
    },
    BuiltinHero {
        hero_id: 75,
        internal_key: "hero_fortuna",
        display_name: "Fortuna",
    },
    BuiltinHero {
        hero_id: 78,
        internal_key: "hero_airheart",
        display_name: "Airheart",
    },
    BuiltinHero {
        hero_id: 82,
        internal_key: "hero_opera",
        display_name: "Opera",
    },
];

fn all_builtin_heroes() -> impl Iterator<Item = &'static BuiltinHero> {
    BUILTIN_PLAYABLE_HEROES
        .iter()
        .chain(BUILTIN_HERO_LABS.iter())
}

fn is_playable_hero_id(hero_id: u32) -> bool {
    BUILTIN_PLAYABLE_HEROES
        .iter()
        .any(|entry| entry.hero_id == hero_id)
}

/// Multi-locale resolver mapping displayed Hero names and internal `hero_*`
/// tokens to canonical Deadlock `m_nHeroID` values.
#[derive(Debug, Clone)]
pub struct HeroResolver {
    /// Normalized display name (any loaded locale) or normalized internal key -> `m_nHeroID`.
    name_to_id: HashMap<String, u32>,
    /// Canonical lowercase internal `hero_*` key -> `m_nHeroID`.
    key_to_id: HashMap<&'static str, u32>,
    /// `m_nHeroID` -> canonical English display name for logs and diagnostics.
    id_to_display_name: HashMap<u32, String>,
    /// `m_nHeroID` -> canonical internal `hero_*` key.
    id_to_key: HashMap<u32, &'static str>,
    /// Count of external `citadel_gc_hero_names_*.txt` files successfully loaded.
    loaded_locale_files: usize,
}

impl Default for HeroResolver {
    fn default() -> Self {
        Self::with_builtin_fallback()
    }
}

impl HeroResolver {
    /// Builds a [`HeroResolver`] populated strictly from the built-in English
    /// fallback table with zero filesystem I/O.
    pub fn with_builtin_fallback() -> Self {
        let cap = BUILTIN_PLAYABLE_HEROES.len() + BUILTIN_HERO_LABS.len();
        let mut name_to_id = HashMap::with_capacity(cap * 2);
        let mut key_to_id = HashMap::with_capacity(cap);
        let mut id_to_display_name = HashMap::with_capacity(cap);
        let mut id_to_key = HashMap::with_capacity(cap);

        // Seed playable Heroes first, then Hero Labs entries via `or_insert` so
        // no Hero Labs entry can shadow a playable Hero.
        for entry in all_builtin_heroes() {
            key_to_id.entry(entry.internal_key).or_insert(entry.hero_id);
            id_to_key.entry(entry.hero_id).or_insert(entry.internal_key);
            id_to_display_name
                .entry(entry.hero_id)
                .or_insert_with(|| entry.display_name.to_string());

            name_to_id
                .entry(entry.internal_key.to_string())
                .or_insert(entry.hero_id);
            let normalized_display = normalize_name(entry.display_name);
            if !normalized_display.is_empty() {
                name_to_id
                    .entry(normalized_display)
                    .or_insert(entry.hero_id);
            }
        }

        Self {
            name_to_id,
            key_to_id,
            id_to_display_name,
            id_to_key,
            loaded_locale_files: 0,
        }
    }

    /// Builds a [`HeroResolver`] by merging all `citadel_gc_hero_names_*.txt`
    /// localization files discovered under `deadlock_dir` on top of the built-in
    /// English fallback table.
    ///
    /// Expects `deadlock_dir` to point to a Deadlock installation root containing
    /// `game/citadel/resource/localization/citadel_gc_hero_names/` (or directly
    /// to a `citadel_gc_hero_names` directory). If `deadlock_dir` is `None`,
    /// missing, or unreadable, logs a clean warning (when a path was provided)
    /// and continues gracefully with the built-in fallback table.
    pub fn from_deadlock_dir(deadlock_dir: Option<&Path>) -> Self {
        let mut resolver = Self::with_builtin_fallback();

        let Some(root) = deadlock_dir else {
            return resolver;
        };

        let Some(loc_dir) = resolve_localization_dir(root) else {
            let expected = localization_dir_from_root(root);
            eprintln!(
                "hdi-helper: warning: hero localization directory not found at '{}'; using built-in English fallback",
                expected.display()
            );
            return resolver;
        };

        let entries = match fs::read_dir(&loc_dir) {
            Ok(entries) => entries,
            Err(err) => {
                eprintln!(
                    "hdi-helper: warning: failed to read hero localization directory '{}': {err}; using built-in English fallback",
                    loc_dir.display()
                );
                return resolver;
            }
        };

        let mut locale_paths = Vec::new();
        for entry_res in entries {
            let entry = match entry_res {
                Ok(entry) => entry,
                Err(err) => {
                    eprintln!(
                        "hdi-helper: warning: failed to inspect entry in '{}': {err}",
                        loc_dir.display()
                    );
                    continue;
                }
            };

            let path = entry.path();
            if is_hero_names_file(&path) && path.is_file() {
                locale_paths.push(path);
            }
        }

        // Load in deterministic lexicographical filename order.
        locale_paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

        for path in locale_paths {
            match resolver.load_locale_file(&path) {
                Ok(()) => resolver.loaded_locale_files += 1,
                Err(err) => {
                    eprintln!(
                        "hdi-helper: warning: failed to load hero localization file '{}': {err}",
                        path.display()
                    );
                }
            }
        }

        resolver
    }

    /// Resolves a displayed Hero name (in any loaded locale) or internal `hero_*`
    /// token to its canonical Deadlock `m_nHeroID`.
    ///
    /// Normalizes input by trimming/collapsing whitespace, stripping zero-width
    /// and control characters, and Unicode case-folding before lookup.
    pub fn resolve_name(&self, displayed_name: &str) -> Option<u32> {
        let normalized = normalize_name(displayed_name);
        if normalized.is_empty() {
            return None;
        }

        if let Some(&hero_id) = self.name_to_id.get(&normalized) {
            return Some(hero_id);
        }

        self.lookup_internal_key(&normalized)
    }

    /// Resolves a live left-to-right `/heartbeat?heroes=...` Hero roster into the
    /// 12-slot `[Option<u32>; 12]` array consumed by the Highlight Engine.
    ///
    /// Unknown or empty entries produce `None` in their slot; fewer than 12
    /// names pad remaining slots with `None`; more than 12 names truncate
    /// cleanly without panicking.
    pub fn resolve_roster(&self, hero_names: &[&str]) -> [Option<u32>; ROSTER_SLOTS] {
        let mut roster = [None; ROSTER_SLOTS];
        for (slot, name) in roster.iter_mut().zip(hero_names.iter()) {
            *slot = self.resolve_name(name);
        }
        roster
    }

    /// Returns the canonical English display name for `hero_id`, if known.
    pub fn display_name(&self, hero_id: u32) -> Option<&str> {
        self.id_to_display_name.get(&hero_id).map(String::as_str)
    }

    /// Returns the canonical internal `hero_*` key for `hero_id`, if known.
    pub fn hero_key(&self, hero_id: u32) -> Option<&'static str> {
        self.id_to_key.get(&hero_id).copied()
    }

    /// Returns the number of external `citadel_gc_hero_names_*.txt` files
    /// successfully merged on top of the built-in fallback table.
    pub fn loaded_locale_files(&self) -> usize {
        self.loaded_locale_files
    }

    fn load_locale_file(&mut self, path: &Path) -> Result<(), LocalizationError> {
        let bytes = fs::read(path).map_err(|err| LocalizationError::Io(err.to_string()))?;
        let text = decode_localization_bytes(&bytes)?;
        let doc = parse_keyvalues(&text)?;

        let is_english_file = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(HERO_NAMES_ENGLISH_FILE))
            || doc
                .language
                .as_deref()
                .is_some_and(|lang| lang.eq_ignore_ascii_case("english"));

        for (raw_key, raw_value) in doc.tokens {
            let Some(hero_id) = self.lookup_localization_key(&raw_key) else {
                continue;
            };

            let normalized_value = normalize_name(&raw_value);
            if normalized_value.is_empty() {
                continue;
            }

            // External locale files merge on top of the built-in fallback table
            // so localized playable-Hero names and updated official names
            // override pre-seeded entries, while preventing Hero Labs entries
            // from shadowing any playable Hero mapping.
            let existing_is_playable = self
                .name_to_id
                .get(&normalized_value)
                .is_some_and(|&existing_id| is_playable_hero_id(existing_id));
            if is_playable_hero_id(hero_id) || !existing_is_playable {
                self.name_to_id.insert(normalized_value, hero_id);
            }

            if is_english_file {
                let cleaned_display = clean_display_name(&raw_value);
                if !cleaned_display.is_empty() {
                    self.id_to_display_name.insert(hero_id, cleaned_display);
                }
            }
        }

        Ok(())
    }

    /// Matches a KeyValues localization token key against canonical internal
    /// `hero_*` keys (handling optional `#` prefix and Valve `:n` noun suffix
    /// while ignoring `[english]` reference keys, Rich Presence `Steam_RP_*`
    /// tokens, and non-name keys like `hero_atlas_search` or `hero_atlas_bio`).
    fn lookup_localization_key(&self, raw_key: &str) -> Option<u32> {
        let trimmed = raw_key.trim();
        if trimmed.is_empty() || trimmed.starts_with('[') {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        self.lookup_internal_key(&lower)
    }

    fn lookup_internal_key(&self, lowered_key: &str) -> Option<u32> {
        let stripped = lowered_key.strip_prefix('#').unwrap_or(lowered_key);
        let canonical = stripped.strip_suffix(":n").unwrap_or(stripped);
        self.key_to_id.get(canonical).copied()
    }
}

fn localization_dir_from_root(root: &Path) -> PathBuf {
    let mut path = root.to_path_buf();
    for segment in LOCALIZATION_SUBPATH {
        path.push(segment);
    }
    path
}

fn resolve_localization_dir(root: &Path) -> Option<PathBuf> {
    let standard = localization_dir_from_root(root);
    if standard.is_dir() {
        return Some(standard);
    }

    if root
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("citadel_gc_hero_names"))
        && root.is_dir()
    {
        return Some(root.to_path_buf());
    }

    None
}

fn is_hero_names_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    lower.starts_with(HERO_NAMES_FILE_PREFIX)
        && lower.ends_with(".txt")
        && lower.len() > HERO_NAMES_FILE_PREFIX.len() + ".txt".len()
}

/// Normalizes a Hero display name or internal key for case-, whitespace-,
/// invisible-character-, and combining-mark-consistent lookup.
fn normalize_name(input: &str) -> String {
    let cleaned = clean_display_name(input);
    let mut out = String::with_capacity(cleaned.len());

    for ch in cleaned.chars() {
        if matches!(ch, '\u{0300}'..='\u{036F}')
            && let Some(prev) = out.chars().next_back()
            && let Some(composed) = compose_combining_mark(prev, ch)
        {
            out.pop();
            out.push(composed);
            continue;
        }

        push_case_folded(&mut out, ch);
    }

    out
}

/// Cleans a canonical display name while preserving its original letter casing.
fn clean_display_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;

    for ch in input.chars() {
        if is_zero_width_or_format(ch) {
            continue;
        }
        // Check whitespace before control so `\t`, `\n`, `\r`, NBSP, and
        // ideographic spaces separate words instead of gluing them together.
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if ch.is_control() {
            continue;
        }

        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.push(ch);
    }

    out
}

/// Applies Unicode case-folding for a single character without external crates.
fn push_case_folded(out: &mut String, ch: char) {
    match ch {
        // Greek final sigma folds to medial sigma per Unicode CaseFolding.
        'ς' => out.push('σ'),
        // German sharp S (lowercase and capital) folds to "ss".
        'ß' | 'ẞ' => out.push_str("ss"),
        // Turkish capital dotted I folds to ASCII 'i' without a stray U+0307.
        'İ' => out.push('i'),
        _ => {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
}

/// Composes common lowercase base letters with Unicode combining diacritical
/// marks so decomposed (NFD) and precomposed (NFC) strings normalize identically.
fn compose_combining_mark(base: char, mark: char) -> Option<char> {
    let composed = match (base, mark) {
        // Combining grave accent (U+0300)
        ('a', '\u{0300}') => 'à',
        ('e', '\u{0300}') => 'è',
        ('i', '\u{0300}') => 'ì',
        ('o', '\u{0300}') => 'ò',
        ('u', '\u{0300}') => 'ù',
        // Combining acute accent / Greek tonos (U+0301)
        ('a', '\u{0301}') => 'á',
        ('e', '\u{0301}') => 'é',
        ('i', '\u{0301}') => 'í',
        ('o', '\u{0301}') => 'ó',
        ('u', '\u{0301}') => 'ú',
        ('y', '\u{0301}') => 'ý',
        ('c', '\u{0301}') => 'ć',
        ('n', '\u{0301}') => 'ń',
        ('s', '\u{0301}') => 'ś',
        ('z', '\u{0301}') => 'ź',
        ('α', '\u{0301}') => 'ά',
        ('ε', '\u{0301}') => 'έ',
        ('η', '\u{0301}') => 'ή',
        ('ι', '\u{0301}') => 'ί',
        ('ο', '\u{0301}') => 'ό',
        ('υ', '\u{0301}') => 'ύ',
        ('ω', '\u{0301}') => 'ώ',
        // Combining circumflex accent (U+0302)
        ('a', '\u{0302}') => 'â',
        ('e', '\u{0302}') => 'ê',
        ('i', '\u{0302}') => 'î',
        ('o', '\u{0302}') => 'ô',
        ('u', '\u{0302}') => 'û',
        // Combining tilde (U+0303)
        ('a', '\u{0303}') => 'ã',
        ('n', '\u{0303}') => 'ñ',
        ('o', '\u{0303}') => 'õ',
        // Combining macron (U+0304)
        ('a', '\u{0304}') => 'ā',
        ('e', '\u{0304}') => 'ē',
        ('i', '\u{0304}') => 'ī',
        ('o', '\u{0304}') => 'ō',
        ('u', '\u{0304}') => 'ū',
        // Combining breve (U+0306)
        ('a', '\u{0306}') => 'ă',
        ('g', '\u{0306}') => 'ğ',
        ('и', '\u{0306}') => 'й',
        // Combining dot above (U+0307)
        ('i', '\u{0307}') => 'i',
        ('z', '\u{0307}') => 'ż',
        // Combining diaeresis (U+0308)
        ('a', '\u{0308}') => 'ä',
        ('e', '\u{0308}') => 'ë',
        ('i', '\u{0308}') => 'ï',
        ('o', '\u{0308}') => 'ö',
        ('u', '\u{0308}') => 'ü',
        ('y', '\u{0308}') => 'ÿ',
        ('е', '\u{0308}') => 'ё',
        ('і', '\u{0308}') => 'ї',
        ('ι', '\u{0308}') => 'ϊ',
        ('υ', '\u{0308}') => 'ϋ',
        // Combining ring above (U+030A)
        ('a', '\u{030A}') => 'å',
        ('u', '\u{030A}') => 'ů',
        // Combining caron (U+030C)
        ('c', '\u{030C}') => 'č',
        ('d', '\u{030C}') => 'ď',
        ('e', '\u{030C}') => 'ě',
        ('n', '\u{030C}') => 'ň',
        ('r', '\u{030C}') => 'ř',
        ('s', '\u{030C}') => 'š',
        ('t', '\u{030C}') => 'ť',
        ('z', '\u{030C}') => 'ž',
        // Combining cedilla (U+0327)
        ('c', '\u{0327}') => 'ç',
        ('s', '\u{0327}') => 'ş',
        _ => return None,
    };
    Some(composed)
}

fn is_zero_width_or_format(ch: char) -> bool {
    matches!(
        ch,
        '\u{00AD}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LocalizationError {
    Io(String),
    Encoding(String),
    Parse { line: usize, message: String },
}

impl fmt::Display for LocalizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::Encoding(msg) => write!(f, "encoding error: {msg}"),
            Self::Parse { line, message } => {
                write!(f, "KeyValues parse error at line {line}: {message}")
            }
        }
    }
}

/// Decodes raw Valve localization file bytes supporting UTF-16 LE BOM,
/// UTF-16 BE BOM, UTF-8 BOM, and plain UTF-8.
fn decode_localization_bytes(bytes: &[u8]) -> Result<String, LocalizationError> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, true);
    }

    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, false);
    }

    let utf8_bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = std::str::from_utf8(utf8_bytes)
        .map_err(|err| LocalizationError::Encoding(format!("invalid UTF-8: {err}")))?;
    Ok(text.strip_prefix('\u{FEFF}').unwrap_or(text).to_string())
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, LocalizationError> {
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(LocalizationError::Encoding(
            "odd byte count in UTF-16 localization file".to_string(),
        ));
    }

    let mut units = Vec::with_capacity(pairs.len());
    for &pair in pairs {
        let code_unit = if little_endian {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        };
        units.push(code_unit);
    }

    let decoded = String::from_utf16(&units)
        .map_err(|err| LocalizationError::Encoding(format!("invalid UTF-16 sequence: {err}")))?;
    Ok(decoded
        .strip_prefix('\u{FEFF}')
        .unwrap_or(&decoded)
        .to_string())
}

#[derive(Debug, Default)]
struct ParsedKeyValues {
    language: Option<String>,
    tokens: Vec<(String, String)>,
}

/// Parses a Valve KeyValues (KV1) localization document (e.g.
/// `"lang" { "Language" "English" "Tokens" { "hero_atlas" "Abrams" } }`).
fn parse_keyvalues(src: &str) -> Result<ParsedKeyValues, LocalizationError> {
    let mut parser = KvParser::new(src);
    parser.skip_ws_and_comments();

    if parser.peek().is_none() {
        return Err(parser.err("empty KeyValues document"));
    }

    let _root_name = parser.read_string()?;
    parser.skip_ws_and_comments();
    parser.expect_byte(b'{')?;

    let mut doc = ParsedKeyValues::default();
    parser.parse_block(Some(&mut doc), false, 0)?;
    parser.skip_ws_and_comments();

    if parser.peek().is_some() {
        return Err(parser.err("unexpected trailing content after closing '}'"));
    }

    Ok(doc)
}

struct KvParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    idx: usize,
}

impl<'a> KvParser<'a> {
    fn new(src: &'a str) -> Self {
        let trimmed = src.strip_prefix('\u{FEFF}').unwrap_or(src);
        Self {
            src: trimmed,
            bytes: trimmed.as_bytes(),
            idx: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.idx).copied()
    }

    fn advance(&mut self, n: usize) {
        self.idx = self.idx.saturating_add(n);
    }

    fn line_number(&self) -> usize {
        let prefix = self.bytes.get(..self.idx).unwrap_or(self.bytes);
        prefix.iter().filter(|&&b| b == b'\n').count() + 1
    }

    fn err(&self, message: impl Into<String>) -> LocalizationError {
        LocalizationError::Parse {
            line: self.line_number(),
            message: message.into(),
        }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                self.advance(1);
            }

            if self
                .bytes
                .get(self.idx..)
                .is_some_and(|rest| rest.starts_with(b"//"))
            {
                self.advance(2);
                while let Some(b) = self.peek() {
                    self.advance(1);
                    if b == b'\n' {
                        break;
                    }
                }
            } else {
                return;
            }
        }
    }

    fn skip_horizontal_ws(&mut self) {
        while self.peek().is_some_and(|b| matches!(b, b' ' | b'\t')) {
            self.advance(1);
        }
    }

    /// Skips an optional unquoted Valve conditional tag like `[$WIN32]` or
    /// `[!$OSX]` that may follow a value on the same line.
    fn skip_optional_conditional_tag(&mut self) {
        let saved = self.idx;
        self.skip_horizontal_ws();
        if self.peek() == Some(b'[') {
            self.advance(1);
            while let Some(b) = self.peek() {
                if b == b'\n' || b == b'\r' {
                    self.idx = saved;
                    return;
                }
                self.advance(1);
                if b == b']' {
                    return;
                }
            }
            self.idx = saved;
        } else {
            self.idx = saved;
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), LocalizationError> {
        if self.peek() == Some(expected) {
            self.advance(1);
            Ok(())
        } else {
            Err(self.err(format!("expected '{}'", expected as char)))
        }
    }

    fn slice(&self, start: usize, end: usize) -> Result<&'a str, LocalizationError> {
        self.src
            .get(start..end)
            .ok_or_else(|| self.err("invalid UTF-8 boundary while slicing token"))
    }

    fn read_string(&mut self) -> Result<String, LocalizationError> {
        let Some(first) = self.peek() else {
            return Err(self.err("unexpected end of input"));
        };

        if first == b'"' {
            return self.read_quoted_string();
        }

        // Unquoted bareword token.
        let start = self.idx;
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b'"') {
                break;
            }
            if b == b'/'
                && self
                    .bytes
                    .get(self.idx..)
                    .is_some_and(|rest| rest.starts_with(b"//"))
            {
                break;
            }
            self.advance(1);
        }

        if self.idx == start {
            return Err(self.err("expected string token"));
        }

        Ok(self.slice(start, self.idx)?.to_string())
    }

    fn read_quoted_string(&mut self) -> Result<String, LocalizationError> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        let mut segment_start = self.idx;

        while let Some(b) = self.peek() {
            match b {
                b'"' => {
                    out.push_str(self.slice(segment_start, self.idx)?);
                    self.advance(1);
                    return Ok(out);
                }
                b'\\' => {
                    out.push_str(self.slice(segment_start, self.idx)?);
                    self.advance(1);
                    let Some(esc) = self.peek() else {
                        return Err(self.err("unterminated escape sequence in string"));
                    };
                    self.advance(1);
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        // Match Valve's lenient KV1 behavior for unknown escapes.
                        other if other.is_ascii() => {
                            out.push('\\');
                            out.push(other as char);
                        }
                        _ => {
                            // Backslash followed by a multi-byte UTF-8 character:
                            // preserve the backslash and let the loop copy the char.
                            out.push('\\');
                            self.idx -= 1;
                        }
                    }
                    segment_start = self.idx;
                }
                _ => {
                    self.advance(1);
                }
            }
        }

        Err(self.err("unterminated quoted string"))
    }

    /// Walks a KeyValues `{ ... }` block.
    ///
    /// When `doc` is `Some` and `in_tokens` is `false` (root `"lang"` block),
    /// only `"Language"` is captured and only direct `"Tokens"` sub-blocks are
    /// traversed with `in_tokens = true`; all other root-level keys and
    /// sub-blocks are ignored. When `doc` is `None`, the block is validated and
    /// skipped.
    fn parse_block(
        &mut self,
        mut doc: Option<&mut ParsedKeyValues>,
        in_tokens: bool,
        depth: usize,
    ) -> Result<(), LocalizationError> {
        if depth > MAX_KV_BLOCK_DEPTH {
            return Err(self.err("maximum KeyValues nesting depth exceeded"));
        }

        loop {
            self.skip_ws_and_comments();
            match self.peek() {
                Some(b'}') => {
                    self.advance(1);
                    return Ok(());
                }
                None => return Err(self.err("unterminated KeyValues block (missing '}')")),
                _ => {}
            }

            let key = self.read_string()?;
            self.skip_ws_and_comments();

            if self.peek() == Some(b'{') {
                self.advance(1);
                if !in_tokens && key.eq_ignore_ascii_case("Tokens") {
                    self.parse_block(doc.as_deref_mut(), true, depth + 1)?;
                } else {
                    self.parse_block(None, false, depth + 1)?;
                }
            } else {
                let value = self.read_string()?;
                self.skip_optional_conditional_tag();
                if let Some(doc) = doc.as_deref_mut() {
                    if in_tokens {
                        doc.tokens.push((key, value));
                    } else if key.eq_ignore_ascii_case("Language") && doc.language.is_none() {
                        doc.language = Some(value);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use tempfile::tempdir;

    fn encode_utf16_le_with_bom(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn encode_utf16_be_with_bom(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        bytes
    }

    fn create_localization_dir(root: &Path) -> PathBuf {
        let loc_dir = localization_dir_from_root(root);
        fs::create_dir_all(&loc_dir).expect("create localization dir");
        loc_dir
    }

    #[test]
    fn parses_multi_locale_keyvalues_files() {
        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());

        // 1. Plain UTF-8 English fixture
        let english_kv = r#"
// English hero names
"lang"
{
    "Language"  "English"
    "Tokens"
    {
        "hero_atlas"    "Abrams" // frontline bruiser
        "hero_ghost"    "Lady Geist"
        "hero_doorman"  "The Doorman"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_english.txt"),
            english_kv.as_bytes(),
        )
        .expect("write english");

        // 2. UTF-8 with BOM Spanish fixture (using :n noun suffix & accented characters)
        let spanish_kv = "\u{FEFF}\"lang\"\r\n{\r\n\t\"Language\"\t\"Spanish\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"[english]hero_atlas\"\t\"Abrams\"\r\n\t\t\"hero_atlas:n\"\t\"Abráms\"\r\n\t\t\"hero_ghost\"\t\"Dama Geist\"\r\n\t\t\"hero_doorman\"\t\"El Portero\"\r\n\t}\r\n}\r\n";
        fs::write(
            loc_dir.join("citadel_gc_hero_names_spanish.txt"),
            spanish_kv.as_bytes(),
        )
        .expect("write spanish");

        // 3. UTF-16 LE with BOM Japanese fixture
        let japanese_kv = r#"
"lang"
{
    "Language"  "Japanese"
    "Tokens"
    {
        // Japanese localized display names
        "hero_atlas"    "エイブラムス"
        "hero_ghost"    "レディ・ガイスト"
        "hero_doorman"  "ドアマン"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_japanese.txt"),
            encode_utf16_le_with_bom(japanese_kv),
        )
        .expect("write japanese");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver.loaded_locale_files(), 3);

        // Abrams (hero_id = 6) resolves identically across all 3 locales.
        assert_eq!(resolver.resolve_name("Abrams"), Some(6));
        assert_eq!(resolver.resolve_name("Abráms"), Some(6));
        assert_eq!(resolver.resolve_name("ABRÁMS"), Some(6));
        assert_eq!(resolver.resolve_name("エイブラムス"), Some(6));

        // Lady Geist (hero_id = 4) across all 3 locales.
        assert_eq!(resolver.resolve_name("Lady Geist"), Some(4));
        assert_eq!(resolver.resolve_name("Dama Geist"), Some(4));
        assert_eq!(resolver.resolve_name("レディ・ガイスト"), Some(4));

        // The Doorman (hero_id = 69, build 6895) across all 3 locales.
        assert_eq!(resolver.resolve_name("The Doorman"), Some(69));
        assert_eq!(resolver.resolve_name("El Portero"), Some(69));
        assert_eq!(resolver.resolve_name("ドアマン"), Some(69));

        // Canonical display_name remains English even with non-English locales loaded.
        assert_eq!(resolver.display_name(6), Some("Abrams"));
        assert_eq!(resolver.display_name(4), Some("Lady Geist"));
        assert_eq!(resolver.display_name(69), Some("The Doorman"));
    }

    #[test]
    fn normalizes_case_and_whitespace() {
        let resolver = HeroResolver::with_builtin_fallback();

        // Case and whitespace normalization on English names
        assert_eq!(resolver.resolve_name("  abrams "), Some(6));
        assert_eq!(resolver.resolve_name("ABRAMS"), Some(6));
        assert_eq!(resolver.resolve_name("Mo  &  Krill"), Some(18));
        assert_eq!(resolver.resolve_name("\tMo\t&\r\nKrill  "), Some(18));
        assert_eq!(resolver.resolve_name("Mo\u{00A0}&\u{3000}Krill"), Some(18));
        assert_eq!(resolver.resolve_name("  grey   talon  "), Some(17));
        assert_eq!(resolver.resolve_name("LADY\tGEIST"), Some(4));

        // Zero-width and control characters stripped cleanly
        assert_eq!(
            resolver.resolve_name("\u{FEFF}\u{200B}Abrams\u{200C}\u{0007}"),
            Some(6)
        );
        assert_eq!(
            resolver.resolve_name("\u{200E}The \u{200B}Doorman\u{2060}"),
            Some(69)
        );

        // Direct internal hero_* keys (including # prefix and :n noun suffix)
        assert_eq!(resolver.resolve_name("hero_atlas"), Some(6));
        assert_eq!(resolver.resolve_name("  HERO_ATLAS  "), Some(6));
        assert_eq!(resolver.resolve_name("#hero_atlas"), Some(6));
        assert_eq!(resolver.resolve_name("hero_atlas:n"), Some(6));
        assert_eq!(resolver.resolve_name("#hero_krill:n"), Some(18));
        assert_eq!(resolver.resolve_name("hero_necro"), Some(76));

        // Empty / control-only inputs resolve to None
        assert_eq!(resolver.resolve_name(""), None);
        assert_eq!(resolver.resolve_name("   \t\r\n  "), None);
        assert_eq!(resolver.resolve_name("\u{200B}\u{FEFF}\0"), None);
    }

    #[test]
    fn builtin_english_fallback_without_deadlock_dir() {
        let resolver = HeroResolver::from_deadlock_dir(None);
        assert_eq!(resolver.loaded_locale_files(), 0);

        // Core Deadlock roster + build 6895 Heroes resolve without touching disk
        let expected_samples: &[(u32, &str, &str)] = &[
            (1, "hero_inferno", "Infernus"),
            (2, "hero_gigawatt", "Seven"),
            (3, "hero_hornet", "Vindicta"),
            (4, "hero_ghost", "Lady Geist"),
            (6, "hero_atlas", "Abrams"),
            (7, "hero_wraith", "Wraith"),
            (8, "hero_forge", "McGinnis"),
            (10, "hero_chrono", "Paradox"),
            (11, "hero_dynamo", "Dynamo"),
            (12, "hero_kelvin", "Kelvin"),
            (13, "hero_haze", "Haze"),
            (14, "hero_astro", "Holliday"),
            (15, "hero_bebop", "Bebop"),
            (16, "hero_nano", "Calico"),
            (17, "hero_orion", "Grey Talon"),
            (18, "hero_krill", "Mo & Krill"),
            (19, "hero_shiv", "Shiv"),
            (20, "hero_tengu", "Ivy"),
            (25, "hero_warden", "Warden"),
            (27, "hero_yamato", "Yamato"),
            (31, "hero_lash", "Lash"),
            (35, "hero_viscous", "Viscous"),
            (50, "hero_synth", "Pocket"),
            (52, "hero_mirage", "Mirage"),
            (58, "hero_viper", "Vyper"),
            (60, "hero_magician", "Sinclair"),
            (63, "hero_vampirebat", "Mina"),
            (64, "hero_drifter", "Drifter"),
            (65, "hero_priest", "Venator"),
            (66, "hero_frank", "Victor"),
            (67, "hero_bookworm", "Paige"),
            (69, "hero_doorman", "The Doorman"),
            (72, "hero_punkgoat", "Billy"),
            (76, "hero_necro", "Graves"),
            (77, "hero_fencer", "Apollo"),
            (79, "hero_familiar", "Rem"),
            (80, "hero_werewolf", "Silver"),
            (81, "hero_unicorn", "Celeste"),
        ];

        for &(hero_id, key, name) in expected_samples {
            assert_eq!(resolver.resolve_name(name), Some(hero_id), "name={name}");
            assert_eq!(resolver.resolve_name(key), Some(hero_id), "key={key}");
            assert_eq!(resolver.display_name(hero_id), Some(name), "id={hero_id}");
            assert_eq!(resolver.hero_key(hero_id), Some(key), "id={hero_id}");
        }

        // Verify built-in table has zero duplicate IDs, keys, or normalized names
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        let mut seen_names = HashSet::new();
        for entry in all_builtin_heroes() {
            assert!(
                seen_ids.insert(entry.hero_id),
                "duplicate hero_id {}",
                entry.hero_id
            );
            assert!(
                seen_keys.insert(entry.internal_key),
                "duplicate internal_key {}",
                entry.internal_key
            );
            assert!(
                seen_names.insert(normalize_name(entry.display_name)),
                "duplicate display_name {}",
                entry.display_name
            );
        }

        assert_eq!(resolver.display_name(9999), None);
        assert_eq!(resolver.hero_key(9999), None);
    }

    #[test]
    fn mid_match_hero_and_lane_swap_remapping() {
        let resolver = HeroResolver::with_builtin_fallback();

        let initial_roster = [
            "Abrams",
            "Seven",
            "Haze",
            "Mo & Krill",
            "Lady Geist",
            "The Doorman",
            "Infernus",
            "Vindicta",
            "McGinnis",
            "Bebop",
            "Shiv",
            "Graves",
        ];

        let initial_ids = resolver.resolve_roster(&initial_roster);
        assert_eq!(
            initial_ids,
            [
                Some(6),  // slot 0: Abrams
                Some(2),  // slot 1: Seven
                Some(13), // slot 2: Haze
                Some(18), // slot 3: Mo & Krill
                Some(4),  // slot 4: Lady Geist
                Some(69), // slot 5: The Doorman
                Some(1),  // slot 6: Infernus
                Some(3),  // slot 7: Vindicta
                Some(8),  // slot 8: McGinnis
                Some(15), // slot 9: Bebop
                Some(19), // slot 10: Shiv
                Some(76), // slot 11: Graves
            ]
        );

        // Simulate lane swap on Amber Hand (slots 0 <-> 3, 1 <-> 5) and
        // mid-match Hero/lane swap on Sapphire Flame (slots 6 <-> 11, slot 8 replaced by Pocket).
        let swapped_roster = [
            "Mo & Krill",
            "The Doorman",
            "Haze",
            "Abrams",
            "Lady Geist",
            "Seven",
            "Graves",
            "Vindicta",
            "Pocket",
            "Bebop",
            "Shiv",
            "Infernus",
        ];

        let swapped_ids = resolver.resolve_roster(&swapped_roster);
        assert_eq!(
            swapped_ids,
            [
                Some(18), // slot 0: Mo & Krill (moved from 3)
                Some(69), // slot 1: The Doorman (moved from 5)
                Some(13), // slot 2: Haze (unchanged)
                Some(6),  // slot 3: Abrams (moved from 0)
                Some(4),  // slot 4: Lady Geist (unchanged)
                Some(2),  // slot 5: Seven (moved from 1)
                Some(76), // slot 6: Graves (moved from 11)
                Some(3),  // slot 7: Vindicta (unchanged)
                Some(50), // slot 8: Pocket (replaced McGinnis)
                Some(15), // slot 9: Bebop (unchanged)
                Some(19), // slot 10: Shiv (unchanged)
                Some(1),  // slot 11: Infernus (moved from 6)
            ]
        );
    }

    #[test]
    fn handles_unknown_empty_and_overlong_rosters_safely() {
        let resolver = HeroResolver::with_builtin_fallback();

        // Empty roster -> all None
        assert_eq!(resolver.resolve_roster(&[]), [None; 12]);

        // Fewer than 12 names with unknown and empty slots -> pads remainder with None
        let partial = ["Abrams", "Unknown Hero", "", "  seven  ", "NotARealHero"];
        assert_eq!(
            resolver.resolve_roster(&partial),
            [
                Some(6),
                None,
                None,
                Some(2),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ]
        );

        // Overlong roster (>12 names) -> truncates cleanly at 12 without panicking
        let overlong = [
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
            "Shiv",   // 13th (truncated)
            "Lash",   // 14th (truncated)
            "Pocket", // 15th (truncated)
        ];
        assert_eq!(
            resolver.resolve_roster(&overlong),
            [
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
            ]
        );
    }

    #[test]
    fn missing_or_nonexistent_deadlock_dir_degrades_gracefully() {
        let dir = tempdir().expect("tempdir");

        // Case 1: Path does not exist at all
        let nonexistent = dir.path().join("does_not_exist");
        let resolver = HeroResolver::from_deadlock_dir(Some(&nonexistent));
        assert_eq!(resolver.loaded_locale_files(), 0);
        assert_eq!(resolver.resolve_name("Abrams"), Some(6));
        assert_eq!(resolver.resolve_name("Mo & Krill"), Some(18));

        // Case 2: Existing directory missing the localization subdirectory
        let resolver_empty = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver_empty.loaded_locale_files(), 0);
        assert_eq!(resolver_empty.resolve_name("The Doorman"), Some(69));
    }

    #[test]
    fn keyvalues_edge_cases_escapes_comments_utf16be_and_corrupt_files() {
        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());

        // Fixture exercising escaped quotes/backslashes, comments inside/outside quotes,
        // conditional tags, nested non-Tokens blocks, non-name hero_*_search keys,
        // and Cyrillic Unicode case-folding via UTF-16 BE BOM.
        let russian_kv = r#"
// Leading comment
"lang"
{
    "Language"  "Russian"
    "Metadata"
    {
        "Nested" { "Ignored" "Value" }
    }
    "Tokens"
    {
        "hero_ghost"        "Леди Гайст" [$WIN32] // inline comment
        "hero_atlas"        "Абрамс \"Синий\" // Тест"
        "hero_atlas_search" "ShouldNotMapToAbrams"
        "hero_krill"        "Мо и Крилл"
        "hero_inferno"      ""
        "unknown_token"     "Abrams"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_russian.txt"),
            encode_utf16_be_with_bom(russian_kv),
        )
        .expect("write russian");

        // Malformed / truncated UTF-16 file alongside the valid file must be skipped cleanly
        fs::write(
            loc_dir.join("citadel_gc_hero_names_broken.txt"),
            [0xFF, 0xFE, 0x41],
        )
        .expect("write broken utf16");

        // Malformed KeyValues syntax file must be skipped cleanly
        fs::write(
            loc_dir.join("citadel_gc_hero_names_corrupt.txt"),
            b"\"lang\" { \"Tokens\" { \"hero_atlas\" \"unterminated }",
        )
        .expect("write corrupt kv");

        // Unrelated file in same directory must be ignored
        fs::write(
            loc_dir.join("other_file.txt"),
            b"\"lang\" { \"Tokens\" { \"hero_atlas\" \"ShouldIgnore\" } }",
        )
        .expect("write unrelated");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        // Only the valid russian file is counted as loaded.
        assert_eq!(resolver.loaded_locale_files(), 1);

        // Cyrillic case-folding works
        assert_eq!(resolver.resolve_name("Леди Гайст"), Some(4));
        assert_eq!(resolver.resolve_name("ЛЕДИ ГАЙСТ"), Some(4));
        assert_eq!(resolver.resolve_name("мо  и  крилл"), Some(18));

        // Escaped quotes and literal `//` inside quotes preserved
        assert_eq!(resolver.resolve_name(r#"Абрамс "Синий" // Тест"#), Some(6));

        // Non-display search keys and unrelated files did not pollute mappings
        assert_eq!(resolver.resolve_name("ShouldNotMapToAbrams"), None);
        assert_eq!(resolver.resolve_name("ShouldIgnore"), None);

        // Built-in English fallback remains intact
        assert_eq!(resolver.resolve_name("Abrams"), Some(6));
        assert_eq!(resolver.resolve_name("Infernus"), Some(1));
    }

    #[test]
    fn supports_passing_localization_dir_directly() {
        let dir = tempdir().expect("tempdir");
        let loc_dir = dir.path().join("citadel_gc_hero_names");
        fs::create_dir_all(&loc_dir).expect("create dir");
        fs::write(
            loc_dir.join("citadel_gc_hero_names_korean.txt"),
            "\"lang\" { \"Language\" \"Korean\" \"Tokens\" { \"hero_atlas\" \"에이브람스\" } }",
        )
        .expect("write korean");

        let resolver = HeroResolver::from_deadlock_dir(Some(&loc_dir));
        assert_eq!(resolver.loaded_locale_files(), 1);
        assert_eq!(resolver.resolve_name("에이브람스"), Some(6));
    }

    #[test]
    fn external_locale_overrides_builtin_fallback_and_blocks_hero_labs_shadowing() {
        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());

        // Built-in fallback maps "Fortuna" -> Hero Labs 75 and "Abrams" -> playable 6.
        let baseline = HeroResolver::with_builtin_fallback();
        assert_eq!(baseline.resolve_name("Fortuna"), Some(75));
        assert_eq!(baseline.resolve_name("Abrams"), Some(6));

        // 1. External English file overrides a built-in name mapping (e.g. an
        //    official Hero rename) and updates canonical display_name.
        let english_kv = r#"
"lang"
{
    "Language"  "English"
    "Tokens"
    {
        "hero_atlas"    "Abrams"
        "hero_astro"    "Fortuna"
        "hero_inferno"  "Abrams"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_english.txt"),
            english_kv.as_bytes(),
        )
        .expect("write english");

        // 2. Subsequent locale file tries to map Hero Labs entries onto playable
        //    Hero names ("Fortuna" -> hero_fortuna 75, "Haze" -> hero_opera 82).
        //    Neither may shadow a playable Hero or locale override.
        let z_locale_kv = r#"
"lang"
{
    "Language"  "Spanish"
    "Tokens"
    {
        "hero_fortuna"  "Fortuna"
        "hero_opera"    "Haze"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_spanish.txt"),
            z_locale_kv.as_bytes(),
        )
        .expect("write spanish");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver.loaded_locale_files(), 2);

        // External playable Hero overrides built-in Hero Labs entry ("Fortuna": 75 -> 14)
        // and survives a later Hero Labs entry with the same name.
        assert_eq!(resolver.resolve_name("Fortuna"), Some(14));
        assert_eq!(resolver.display_name(14), Some("Fortuna"));

        // External playable Hero overrides built-in playable entry ("Abrams": 6 -> 1).
        assert_eq!(resolver.resolve_name("Abrams"), Some(1));
        assert_eq!(resolver.display_name(1), Some("Abrams"));

        // Hero Labs entry cannot shadow built-in playable Hero "Haze" (13).
        assert_eq!(resolver.resolve_name("Haze"), Some(13));
    }

    #[test]
    fn rich_presence_tokens_do_not_clobber_display_name() {
        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());

        let english_kv = r##"
"lang"
{
    "Language"  "English"
    "Tokens"
    {
        "hero_atlas"            "Abrams"
        "Steam_RP_hero_atlas"   "Playing as Abrams"
        "Steam_RP_hero_ghost:n" "In Match: Lady Geist"
        "#Steam_RP_hero_haze"   "Sneaking as Haze"
    }
}
"##;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_english.txt"),
            english_kv.as_bytes(),
        )
        .expect("write english");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver.loaded_locale_files(), 1);

        // Canonical display names remain untouched by Steam_RP_* tokens.
        assert_eq!(resolver.display_name(6), Some("Abrams"));
        assert_eq!(resolver.display_name(4), Some("Lady Geist"));
        assert_eq!(resolver.display_name(13), Some("Haze"));

        // Rich Presence strings are not indexed as Hero names.
        assert_eq!(resolver.resolve_name("Playing as Abrams"), None);
        assert_eq!(resolver.resolve_name("In Match: Lady Geist"), None);
        assert_eq!(resolver.resolve_name("Sneaking as Haze"), None);
        assert_eq!(resolver.resolve_name("Steam_RP_hero_atlas"), None);
    }

    #[test]
    fn keyvalues_ignores_stray_root_keys_outside_tokens() {
        let kv = r#"
"lang"
{
    "Language"      "English"
    "hero_atlas"    "StrayRootAbrams"
    "hero_ghost"    "StrayRootGeist"
    "Metadata"
    {
        "hero_haze" "NestedMetadataHaze"
        "Tokens"
        {
            "hero_bebop" "NestedTokensBebop"
        }
    }
    "Tokens"
    {
        "hero_atlas"    "Abrams"
        "hero_inferno"  "Infernus"
    }
}
"#;

        let doc = parse_keyvalues(kv).expect("parse kv");
        assert_eq!(doc.language.as_deref(), Some("English"));
        assert_eq!(
            doc.tokens,
            vec![
                ("hero_atlas".to_string(), "Abrams".to_string()),
                ("hero_inferno".to_string(), "Infernus".to_string()),
            ]
        );

        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());
        fs::write(
            loc_dir.join("citadel_gc_hero_names_english.txt"),
            kv.as_bytes(),
        )
        .expect("write english");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver.resolve_name("StrayRootAbrams"), None);
        assert_eq!(resolver.resolve_name("StrayRootGeist"), None);
        assert_eq!(resolver.resolve_name("NestedMetadataHaze"), None);
        assert_eq!(resolver.resolve_name("NestedTokensBebop"), None);
        assert_eq!(resolver.display_name(6), Some("Abrams"));
        assert_eq!(resolver.display_name(4), Some("Lady Geist"));
    }

    #[test]
    fn unicode_case_folding_and_combining_marks_normalize_consistently() {
        // Greek final sigma (ς) folds identically to medial sigma (σ) and uppercase (Σ).
        assert_eq!(normalize_name("Άβραμς"), normalize_name("ΆΒΡΑΜΣ"));
        assert_eq!(normalize_name("Άβραμς"), normalize_name("άβραμσ"));
        // Decomposed NFD Greek tonos matches precomposed NFC.
        assert_eq!(normalize_name("Α\u{0301}βραμς"), normalize_name("ΆΒΡΑΜΣ"));

        // Decomposed NFD Latin accents match precomposed NFC across cases.
        assert_eq!(normalize_name("Abra\u{0301}ms"), normalize_name("Abráms"));
        assert_eq!(normalize_name("ABRA\u{0301}MS"), normalize_name("ABRÁMS"));

        // German sharp S (ß / ẞ) folds to "ss", Turkish İ folds cleanly to "i".
        assert_eq!(normalize_name("Groß"), normalize_name("GROSS"));
        assert_eq!(normalize_name("Groẞ"), normalize_name("gross"));
        assert_eq!(normalize_name("İnfernus"), normalize_name("infernus"));

        // End-to-end locale lookup with Greek final sigma & NFD combining marks.
        let dir = tempdir().expect("tempdir");
        let loc_dir = create_localization_dir(dir.path());
        let greek_kv = r#"
"lang"
{
    "Language"  "Greek"
    "Tokens"
    {
        "hero_atlas"    "Άβραμς"
        "hero_inferno"  "Ινφέρνους"
    }
}
"#;
        fs::write(
            loc_dir.join("citadel_gc_hero_names_greek.txt"),
            greek_kv.as_bytes(),
        )
        .expect("write greek");

        let resolver = HeroResolver::from_deadlock_dir(Some(dir.path()));
        assert_eq!(resolver.resolve_name("Άβραμς"), Some(6));
        assert_eq!(resolver.resolve_name("ΆΒΡΑΜΣ"), Some(6));
        assert_eq!(resolver.resolve_name("Α\u{0301}βραμσ"), Some(6));
        assert_eq!(resolver.resolve_name("ΙΝΦΈΡΝΟΥΣ"), Some(1));
    }
}
