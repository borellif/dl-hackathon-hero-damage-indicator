use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Empirically calibrated default live SourceTV & replay visual sync offset (ms).
///
/// Locked at `0 ms` during `HDI-010` Scenario C live Watch-tab calibration (2026-12-05,
/// Deadlock matches `149200598` and `149322083`): both the **Spectator** client and
/// `LiveSourceTvAdapter` anchor on the same pause-accurate `#GameTime` clock while the
/// 30s rolling ring buffer smooths 3-second CDN fragments ahead of client playback.
/// Users can still override this via `--sync-offset-ms` or `hdi.toml`.
pub const DEFAULT_SYNC_OFFSET_MS: i64 = 0;

/// Locked runtime configuration for `hdi-helper`.
///
/// Precedence order (lowest to highest):
/// 1. [`Config::default`]
/// 2. Optional `hdi.toml` (or explicit `--config <path>`)
/// 3. CLI flag overrides
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub min_damage: f32,
    pub hold_ms: u64,
    pub sync_offset_ms: i64,
    pub port: u16,
    pub deadlock_dir: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub broadcast: Option<String>,
    pub headless: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            min_damage: 1.0,
            hold_ms: 650,
            sync_offset_ms: DEFAULT_SYNC_OFFSET_MS,
            port: 18791,
            deadlock_dir: None,
            replay: None,
            broadcast: None,
            headless: false,
        }
    }
}

/// Outcome returned by [`Config::load`].
#[derive(Debug, Clone, PartialEq)]
pub enum CliOutcome {
    Run(Config),
    Help(String),
}

/// Errors produced while loading, parsing, or validating [`Config`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Io { path: PathBuf, message: String },
    Toml { line: usize, message: String },
    Cli(String),
    Validation(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "failed to read '{}': {message}", path.display())
            }
            Self::Toml { line, message } => {
                write!(f, "TOML parse error at line {line}: {message}")
            }
            Self::Cli(message) => write!(f, "CLI argument error: {message}"),
            Self::Validation(message) => write!(f, "invalid configuration: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Default)]
struct CliOverrides {
    config_path: Option<PathBuf>,
    min_damage: Option<f32>,
    hold_ms: Option<u64>,
    sync_offset_ms: Option<i64>,
    port: Option<u16>,
    deadlock_dir: Option<PathBuf>,
    replay: Option<PathBuf>,
    broadcast: Option<String>,
    headless: Option<bool>,
}

enum ParsedCli {
    Help,
    Run(CliOverrides),
}

/// Returns CLI usage and configuration help text.
pub fn help_text() -> String {
    let defaults = Config::default();
    format!(
        "\
hdi-helper {} — Deadlock Hero Damage Indicator (Spectator-only helper)

USAGE:
    hdi-helper [OPTIONS] [REPLAY.dem]

ARGS:
    [REPLAY.dem]                 Optional positional .dem replay path (drag-and-drop; equivalent to --replay)

OPTIONS:
    -h, --help                   Show this help message and exit
    --config <PATH>              Path to a TOML config file (default: optional ./hdi.toml)
    --min-damage <F32>           Minimum hero damage threshold to highlight (default: {})
    --hold-ms <U64>              Highlight hold duration in milliseconds (default: {})
    --sync-offset-ms <I64>       Audio/HUD sync offset in milliseconds (default: {})
    --port <U16>                 Localhost bridge HTTP port (default: {})
    --deadlock-dir <PATH>        Path to Deadlock installation directory
    --replay <PATH>              Path to a local .dem replay file
    --broadcast <URL>            SourceTV broadcast URL
    --headless                   Run in terminal-only mode (default on Linux/WSL; opt-in on Windows)

PRECEDENCE:
    Built-in defaults < hdi.toml (or --config) < CLI flags
",
        env!("CARGO_PKG_VERSION"),
        defaults.min_damage,
        defaults.hold_ms,
        defaults.sync_offset_ms,
        defaults.port,
    )
}

impl Config {
    /// Parses a flat `hdi.toml` string into a validated [`Config`].
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        let mut config = Self::default();
        config.apply_toml_str(input)?;
        config.validate()?;
        Ok(config)
    }

    /// Loads configuration from optional `default_toml_path` and CLI arguments.
    pub fn load<I, S>(default_toml_path: Option<&Path>, args: I) -> Result<CliOutcome, ConfigError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let overrides = match parse_cli(args)? {
            ParsedCli::Help => return Ok(CliOutcome::Help(help_text())),
            ParsedCli::Run(overrides) => overrides,
        };

        let mut config = Self::default();

        if let Some(ref explicit_path) = overrides.config_path {
            let content = read_toml_file(explicit_path)?;
            config.apply_toml_str(&content)?;
        } else if let Some(default_path) = default_toml_path {
            match fs::read_to_string(default_path) {
                Ok(content) => config.apply_toml_str(&content)?,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(ConfigError::Io {
                        path: default_path.to_path_buf(),
                        message: err.to_string(),
                    });
                }
            }
        }

        apply_cli_overrides(&mut config, overrides);
        config.validate()?;
        Ok(CliOutcome::Run(config))
    }

    /// Validates configuration invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.port == 0 {
            return Err(ConfigError::Validation(
                "port must be between 1 and 65535 (got 0)".to_string(),
            ));
        }

        if self.min_damage.is_nan() || !self.min_damage.is_finite() || self.min_damage < 0.0 {
            return Err(ConfigError::Validation(format!(
                "min_damage must be a finite non-negative number (got {})",
                self.min_damage
            )));
        }

        if let Some(ref dir) = self.deadlock_dir
            && dir.as_os_str().is_empty()
        {
            return Err(ConfigError::Validation(
                "deadlock_dir must not be empty".to_string(),
            ));
        }

        if let Some(ref replay) = self.replay
            && replay.as_os_str().is_empty()
        {
            return Err(ConfigError::Validation(
                "replay path must not be empty".to_string(),
            ));
        }

        if let Some(ref broadcast) = self.broadcast
            && broadcast.trim().is_empty()
        {
            return Err(ConfigError::Validation(
                "broadcast URL must not be empty".to_string(),
            ));
        }

        Ok(())
    }

    /// Returns `true` when the compact native Windows status window should be opened.
    ///
    /// On Linux/WSL this is always `false`; on Windows it is `true` unless `--headless`
    /// (or `headless = true` in `hdi.toml`) is configured.
    #[must_use]
    pub const fn should_use_status_window(&self) -> bool {
        cfg!(windows) && !self.headless
    }

    /// Formats a human-readable startup summary of all active configuration fields.
    pub fn format_summary(&self) -> String {
        let deadlock_dir = self
            .deadlock_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<auto>".to_string());
        let replay = self
            .replay
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".to_string());
        let broadcast = self.broadcast.as_deref().unwrap_or("<none>");

        format!(
            "\
hdi-helper {} initialized (Spectator-only mode; 127.0.0.1 loopback bridge, no memory reading or active-play hooks)
  bridge_listen : 127.0.0.1:{}
  min_damage    : {}
  hold_ms       : {}
  sync_offset_ms: {}
  deadlock_dir  : {}
  replay        : {}
  broadcast     : {}
  headless      : {}",
            env!("CARGO_PKG_VERSION"),
            self.port,
            self.min_damage,
            self.hold_ms,
            self.sync_offset_ms,
            deadlock_dir,
            replay,
            broadcast,
            self.headless,
        )
    }

    fn apply_toml_str(&mut self, raw: &str) -> Result<(), ConfigError> {
        let input = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let mut seen_keys = HashSet::new();

        for (idx, line) in input.lines().enumerate() {
            let line_num = idx + 1;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }

            if trimmed.starts_with('[') {
                return Err(ConfigError::Toml {
                    line: line_num,
                    message: "TOML table headers ([...]) are not supported; only flat key = value pairs are allowed".to_string(),
                });
            }

            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                return Err(ConfigError::Toml {
                    line: line_num,
                    message: "expected 'key = value' assignment".to_string(),
                });
            };

            let key = raw_key.trim();
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(ConfigError::Toml {
                    line: line_num,
                    message: format!("invalid key '{key}'"),
                });
            }

            if !seen_keys.insert(key.to_string()) {
                return Err(ConfigError::Toml {
                    line: line_num,
                    message: format!("duplicate key '{key}'"),
                });
            }

            let val_part = raw_val.trim_start();
            if val_part.is_empty() || val_part.starts_with('#') {
                return Err(ConfigError::Toml {
                    line: line_num,
                    message: format!("missing value for key '{key}'"),
                });
            }

            let parsed_value = parse_toml_value(val_part, line_num)?;
            self.apply_toml_kv(key, parsed_value, line_num)?;
        }

        Ok(())
    }

    fn apply_toml_kv(
        &mut self,
        key: &str,
        value: TomlValue,
        line: usize,
    ) -> Result<(), ConfigError> {
        match key {
            "min_damage" => {
                let raw_num = match value {
                    TomlValue::Unquoted(s) => s,
                    TomlValue::String(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'min_damage' expects a float or integer, got string"
                                .to_string(),
                        });
                    }
                };
                let cleaned = normalize_toml_number(&raw_num, line)?;
                let parsed = cleaned.parse::<f32>().map_err(|_| ConfigError::Toml {
                    line,
                    message: format!("invalid float '{raw_num}' for 'min_damage'"),
                })?;
                self.min_damage = parsed;
            }
            "hold_ms" => {
                let raw_num = match value {
                    TomlValue::Unquoted(s) => s,
                    TomlValue::String(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'hold_ms' expects an unsigned integer, got string"
                                .to_string(),
                        });
                    }
                };
                let cleaned = normalize_toml_number(&raw_num, line)?;
                let parsed = cleaned.parse::<u64>().map_err(|_| ConfigError::Toml {
                    line,
                    message: format!("invalid unsigned integer '{raw_num}' for 'hold_ms'"),
                })?;
                self.hold_ms = parsed;
            }
            "sync_offset_ms" => {
                let raw_num = match value {
                    TomlValue::Unquoted(s) => s,
                    TomlValue::String(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'sync_offset_ms' expects a signed integer, got string"
                                .to_string(),
                        });
                    }
                };
                let cleaned = normalize_toml_number(&raw_num, line)?;
                let parsed = cleaned.parse::<i64>().map_err(|_| ConfigError::Toml {
                    line,
                    message: format!("invalid integer '{raw_num}' for 'sync_offset_ms'"),
                })?;
                self.sync_offset_ms = parsed;
            }
            "port" => {
                let raw_num = match value {
                    TomlValue::Unquoted(s) => s,
                    TomlValue::String(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'port' expects an integer in 1..=65535, got string"
                                .to_string(),
                        });
                    }
                };
                let cleaned = normalize_toml_number(&raw_num, line)?;
                let parsed = cleaned.parse::<u16>().map_err(|_| ConfigError::Toml {
                    line,
                    message: format!("invalid port '{raw_num}' for 'port'"),
                })?;
                self.port = parsed;
            }
            "deadlock_dir" => {
                let s = match value {
                    TomlValue::String(s) => s,
                    TomlValue::Unquoted(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'deadlock_dir' expects a quoted string".to_string(),
                        });
                    }
                };
                self.deadlock_dir = Some(PathBuf::from(s));
            }
            "replay" => {
                let s = match value {
                    TomlValue::String(s) => s,
                    TomlValue::Unquoted(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'replay' expects a quoted string".to_string(),
                        });
                    }
                };
                self.replay = Some(PathBuf::from(s));
            }
            "broadcast" => {
                let s = match value {
                    TomlValue::String(s) => s,
                    TomlValue::Unquoted(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'broadcast' expects a quoted string".to_string(),
                        });
                    }
                };
                self.broadcast = Some(s);
            }
            "headless" => {
                let raw_bool = match value {
                    TomlValue::Unquoted(s) => s,
                    TomlValue::String(_) => {
                        return Err(ConfigError::Toml {
                            line,
                            message: "'headless' expects a boolean (true or false), got string"
                                .to_string(),
                        });
                    }
                };
                match raw_bool.as_str() {
                    "true" => self.headless = true,
                    "false" => self.headless = false,
                    _ => {
                        return Err(ConfigError::Toml {
                            line,
                            message: format!(
                                "invalid boolean '{raw_bool}' for 'headless' (expected true or false)"
                            ),
                        });
                    }
                }
            }
            _ => {
                return Err(ConfigError::Toml {
                    line,
                    message: format!("unknown configuration key '{key}'"),
                });
            }
        }
        Ok(())
    }
}

enum TomlValue {
    String(String),
    Unquoted(String),
}

fn parse_toml_value(input: &str, line: usize) -> Result<TomlValue, ConfigError> {
    if let Some(rest) = input.strip_prefix('"') {
        parse_basic_string(rest, line).map(TomlValue::String)
    } else if let Some(rest) = input.strip_prefix('\'') {
        parse_literal_string(rest, line).map(TomlValue::String)
    } else {
        let without_comment = match input.find('#') {
            Some(idx) => &input[..idx],
            None => input,
        };
        let token = without_comment.trim();
        if token.is_empty() {
            return Err(ConfigError::Toml {
                line,
                message: "missing value".to_string(),
            });
        }
        if token.split_whitespace().count() > 1 {
            return Err(ConfigError::Toml {
                line,
                message: format!("unexpected trailing tokens in value '{token}'"),
            });
        }
        Ok(TomlValue::Unquoted(token.to_string()))
    }
}

fn parse_basic_string(rest: &str, line: usize) -> Result<String, ConfigError> {
    let mut out = String::new();
    let mut chars = rest.char_indices();
    let mut closed_at = None;

    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => {
                closed_at = Some(idx + ch.len_utf8());
                break;
            }
            '\\' => {
                let Some((_, esc)) = chars.next() else {
                    return Err(ConfigError::Toml {
                        line,
                        message: "unterminated escape sequence in basic string".to_string(),
                    });
                };
                match esc {
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => {
                        return Err(ConfigError::Toml {
                            line,
                            message: format!("unsupported escape sequence '\\{other}'"),
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }

    let Some(end_idx) = closed_at else {
        return Err(ConfigError::Toml {
            line,
            message: "unclosed basic string literal".to_string(),
        });
    };

    let trailing = rest[end_idx..].trim_start();
    if !trailing.is_empty() && !trailing.starts_with('#') {
        return Err(ConfigError::Toml {
            line,
            message: format!("unexpected trailing characters after string: '{trailing}'"),
        });
    }

    Ok(out)
}

fn parse_literal_string(rest: &str, line: usize) -> Result<String, ConfigError> {
    let Some(close_idx) = rest.find('\'') else {
        return Err(ConfigError::Toml {
            line,
            message: "unclosed literal string".to_string(),
        });
    };

    let value = rest[..close_idx].to_string();
    let trailing = rest[close_idx + 1..].trim_start();
    if !trailing.is_empty() && !trailing.starts_with('#') {
        return Err(ConfigError::Toml {
            line,
            message: format!("unexpected trailing characters after string: '{trailing}'"),
        });
    }

    Ok(value)
}

fn normalize_toml_number(raw: &str, line: usize) -> Result<String, ConfigError> {
    if raw.starts_with('_') || raw.ends_with('_') || raw.contains("__") {
        return Err(ConfigError::Toml {
            line,
            message: format!("malformed numeric literal '{raw}'"),
        });
    }
    Ok(raw.replace('_', ""))
}

fn read_toml_file(path: &Path) -> Result<String, ConfigError> {
    fs::read_to_string(path).map_err(|err| ConfigError::Io {
        path: path.to_path_buf(),
        message: err.to_string(),
    })
}

fn parse_cli<I, S>(args: I) -> Result<ParsedCli, ConfigError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut iter = args.into_iter();
    let mut overrides = CliOverrides::default();
    let mut positional_replay_seen = false;

    while let Some(arg_os) = iter.next() {
        let arg_ref = arg_os.as_ref();
        let is_flag = arg_ref.to_str().is_some_and(|s| s.starts_with('-'));

        if !is_flag {
            let path = Path::new(arg_ref);
            let is_dem = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dem"));
            if !is_dem {
                return Err(ConfigError::Cli(format!(
                    "unexpected positional argument '{}'",
                    path.display()
                )));
            }
            if positional_replay_seen || overrides.replay.is_some() {
                return Err(ConfigError::Cli(
                    "multiple replay paths specified; pass either --replay <PATH> or a single <FILE.dem>"
                        .to_string(),
                ));
            }
            overrides.replay = Some(path.to_path_buf());
            positional_replay_seen = true;
            continue;
        }

        let arg = arg_ref
            .to_str()
            .ok_or_else(|| ConfigError::Cli("non-UTF-8 CLI flag encountered".to_string()))?;

        if arg == "-h" || arg == "--help" {
            return Ok(ParsedCli::Help);
        }

        if let Some((flag, inline_val)) = arg.split_once('=') {
            if flag == "--replay" && positional_replay_seen {
                return Err(ConfigError::Cli(
                    "multiple replay paths specified; pass either --replay <PATH> or a single <FILE.dem>"
                        .to_string(),
                ));
            }
            apply_cli_flag_str(&mut overrides, flag, inline_val)?;
            continue;
        }

        match arg {
            "--headless" => {
                overrides.headless = Some(true);
            }
            "--config" => {
                let val = next_cli_os(&mut iter, "--config")?;
                if val.is_empty() {
                    return Err(ConfigError::Cli(
                        "--config requires a non-empty path".to_string(),
                    ));
                }
                overrides.config_path = Some(PathBuf::from(val));
            }
            "--deadlock-dir" => {
                let val = next_cli_os(&mut iter, "--deadlock-dir")?;
                overrides.deadlock_dir = Some(PathBuf::from(val));
            }
            "--replay" => {
                if positional_replay_seen {
                    return Err(ConfigError::Cli(
                        "multiple replay paths specified; pass either --replay <PATH> or a single <FILE.dem>"
                            .to_string(),
                    ));
                }
                let val = next_cli_os(&mut iter, "--replay")?;
                overrides.replay = Some(PathBuf::from(val));
            }
            "--min-damage" | "--hold-ms" | "--sync-offset-ms" | "--port" | "--broadcast" => {
                let val_os = next_cli_os(&mut iter, arg)?;
                let val = val_os.to_str().ok_or_else(|| {
                    ConfigError::Cli(format!("non-UTF-8 value passed to '{arg}'"))
                })?;
                apply_cli_flag_str(&mut overrides, arg, val)?;
            }
            other => {
                return Err(ConfigError::Cli(format!("unknown flag '{other}'")));
            }
        }
    }

    Ok(ParsedCli::Run(overrides))
}

fn next_cli_os<I, S>(iter: &mut I, flag: &str) -> Result<std::ffi::OsString, ConfigError>
where
    I: Iterator<Item = S>,
    S: AsRef<OsStr>,
{
    iter.next()
        .map(|s| s.as_ref().to_os_string())
        .ok_or_else(|| ConfigError::Cli(format!("flag '{flag}' requires a value")))
}

fn apply_cli_flag_str(
    overrides: &mut CliOverrides,
    flag: &str,
    val: &str,
) -> Result<(), ConfigError> {
    match flag {
        "--config" => {
            if val.is_empty() {
                return Err(ConfigError::Cli(
                    "--config requires a non-empty path".to_string(),
                ));
            }
            overrides.config_path = Some(PathBuf::from(val));
        }
        "--min-damage" => {
            let parsed = val.parse::<f32>().map_err(|_| {
                ConfigError::Cli(format!("invalid float '{val}' for '--min-damage'"))
            })?;
            overrides.min_damage = Some(parsed);
        }
        "--hold-ms" => {
            let parsed = val.parse::<u64>().map_err(|_| {
                ConfigError::Cli(format!("invalid unsigned integer '{val}' for '--hold-ms'"))
            })?;
            overrides.hold_ms = Some(parsed);
        }
        "--sync-offset-ms" => {
            let parsed = val.parse::<i64>().map_err(|_| {
                ConfigError::Cli(format!(
                    "invalid signed integer '{val}' for '--sync-offset-ms'"
                ))
            })?;
            overrides.sync_offset_ms = Some(parsed);
        }
        "--port" => {
            let parsed = val
                .parse::<u16>()
                .map_err(|_| ConfigError::Cli(format!("invalid port '{val}' for '--port'")))?;
            overrides.port = Some(parsed);
        }
        "--deadlock-dir" => {
            overrides.deadlock_dir = Some(PathBuf::from(val));
        }
        "--replay" => {
            overrides.replay = Some(PathBuf::from(val));
        }
        "--broadcast" => {
            overrides.broadcast = Some(val.to_string());
        }
        "--headless" => {
            return Err(ConfigError::Cli(
                "'--headless' is a boolean switch and does not take a value".to_string(),
            ));
        }
        other => {
            return Err(ConfigError::Cli(format!("unknown flag '{other}'")));
        }
    }

    Ok(())
}

fn apply_cli_overrides(config: &mut Config, overrides: CliOverrides) {
    if let Some(min_damage) = overrides.min_damage {
        config.min_damage = min_damage;
    }
    if let Some(hold_ms) = overrides.hold_ms {
        config.hold_ms = hold_ms;
    }
    if let Some(sync_offset_ms) = overrides.sync_offset_ms {
        config.sync_offset_ms = sync_offset_ms;
    }
    if let Some(port) = overrides.port {
        config.port = port;
    }
    if let Some(deadlock_dir) = overrides.deadlock_dir {
        config.deadlock_dir = Some(deadlock_dir);
    }
    if let Some(replay) = overrides.replay {
        config.replay = Some(replay);
    }
    if let Some(broadcast) = overrides.broadcast {
        config.broadcast = Some(broadcast);
    }
    if let Some(headless) = overrides.headless {
        config.headless = headless;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn default_config_matches_locked_spec() {
        let cfg = Config::default();
        assert_eq!(cfg.min_damage, 1.0);
        assert_eq!(cfg.hold_ms, 650);
        assert_eq!(cfg.sync_offset_ms, 0);
        assert_eq!(cfg.port, 18791);
        assert!(cfg.deadlock_dir.is_none());
        assert!(cfg.replay.is_none());
        assert!(cfg.broadcast.is_none());
        assert!(!cfg.headless);
        assert_eq!(cfg.should_use_status_window(), cfg!(windows));
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn loads_partial_and_full_hdi_toml() {
        let dir = tempdir().expect("tempdir");

        let partial_path = dir.path().join("partial.toml");
        fs::write(
            &partial_path,
            "\u{FEFF}# Partial override\r\nport = 19000 # trailing comment\r\nmin_damage = 5\r\n",
        )
        .expect("write partial");

        let outcome =
            Config::load(Some(&partial_path), std::iter::empty::<&str>()).expect("load partial");
        let CliOutcome::Run(partial_cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert_eq!(partial_cfg.port, 19000);
        assert_eq!(partial_cfg.min_damage, 5.0);
        assert_eq!(partial_cfg.hold_ms, 650);
        assert_eq!(partial_cfg.sync_offset_ms, 0);
        assert!(partial_cfg.deadlock_dir.is_none());
        assert!(partial_cfg.replay.is_none());
        assert!(partial_cfg.broadcast.is_none());

        let full_path = dir.path().join("full.toml");
        fs::write(
            &full_path,
            "\u{FEFF}min_damage = 25.5\r\n\
             hold_ms = 2500\r\n\
             sync_offset_ms = -150\r\n\
             port = 28791\r\n\
             deadlock_dir = \"C:\\\\Deadlock\\\\\" # escaped backslash before quote\r\n\
             replay = 'C:\\Program Files (x86)\\Steam\\replays\\match.dem'\r\n\
             broadcast = \"http://127.0.0.1:8080/tv\"\r\n",
        )
        .expect("write full");

        let outcome =
            Config::load(Some(&full_path), std::iter::empty::<&str>()).expect("load full");
        let CliOutcome::Run(full_cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert_eq!(full_cfg.min_damage, 25.5);
        assert_eq!(full_cfg.hold_ms, 2500);
        assert_eq!(full_cfg.sync_offset_ms, -150);
        assert_eq!(full_cfg.port, 28791);
        assert_eq!(full_cfg.deadlock_dir, Some(PathBuf::from(r"C:\Deadlock\")));
        assert_eq!(
            full_cfg.replay,
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\replays\match.dem"
            ))
        );
        assert_eq!(
            full_cfg.broadcast.as_deref(),
            Some("http://127.0.0.1:8080/tv")
        );
    }

    #[test]
    fn cli_flags_override_toml_values() {
        let dir = tempdir().expect("tempdir");
        let toml_path = dir.path().join("hdi.toml");
        fs::write(
            &toml_path,
            "min_damage = 12.0\n\
             hold_ms = 2000\n\
             sync_offset_ms = 120\n\
             port = 9999\n\
             deadlock_dir = '/toml/deadlock'\n\
             replay = '/toml/match.dem'\n\
             broadcast = 'http://toml.local/tv'\n",
        )
        .expect("write toml");

        // Override port back to default 18791 to verify Option<T> overlay does not skip defaults,
        // and pass negative token for --sync-offset-ms while leaving --broadcast untouched.
        let outcome = Config::load(
            Some(&toml_path),
            [
                "--port",
                "18791",
                "--hold-ms",
                "750",
                "--min-damage",
                "3.5",
                "--sync-offset-ms",
                "-250",
                "--deadlock-dir",
                "/cli/deadlock",
                "--replay",
                "/cli/override.dem",
            ],
        )
        .expect("load with overrides");

        let CliOutcome::Run(cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert_eq!(cfg.port, 18791);
        assert_eq!(cfg.hold_ms, 750);
        assert_eq!(cfg.min_damage, 3.5);
        assert_eq!(cfg.sync_offset_ms, -250);
        assert_eq!(cfg.deadlock_dir, Some(PathBuf::from("/cli/deadlock")));
        assert_eq!(cfg.replay, Some(PathBuf::from("/cli/override.dem")));
        assert_eq!(cfg.broadcast.as_deref(), Some("http://toml.local/tv"));
    }

    #[test]
    fn missing_optional_toml_falls_back_to_defaults() {
        let dir = tempdir().expect("tempdir");
        let missing_path = dir.path().join("does-not-exist.toml");

        let outcome = Config::load(Some(&missing_path), std::iter::empty::<&str>())
            .expect("missing optional toml should succeed");
        assert_eq!(outcome, CliOutcome::Run(Config::default()));
    }

    #[test]
    fn rejects_invalid_toml_and_invalid_values() {
        // Malformed TOML, [table] headers, unknown keys, duplicate keys
        assert!(Config::from_toml_str("not_an_assignment").is_err());
        assert!(Config::from_toml_str("port = \"unclosed").is_err());
        assert!(Config::from_toml_str("port = 18791 trailing").is_err());
        assert!(Config::from_toml_str("deadlock_dir = \"bad\\qescape\"").is_err());
        assert!(Config::from_toml_str("[section]\nport = 18791").is_err());
        assert!(Config::from_toml_str("unknown_key = 42").is_err());
        assert!(Config::from_toml_str("port = 18791\nport = 18792").is_err());

        // Type mismatches and invalid semantic values in TOML
        assert!(Config::from_toml_str("port = 0").is_err());
        assert!(Config::from_toml_str("port = \"abc\"").is_err());
        assert!(Config::from_toml_str("hold_ms = -5").is_err());
        assert!(Config::from_toml_str("min_damage = -1.0").is_err());
        assert!(Config::from_toml_str("min_damage = nan").is_err());
        assert!(Config::from_toml_str("min_damage = inf").is_err());
        assert!(Config::from_toml_str("min_damage = \"nan\"").is_err());
        assert!(Config::from_toml_str("deadlock_dir = \"\"").is_err());
        assert!(Config::from_toml_str("replay = ''").is_err());
        assert!(Config::from_toml_str("broadcast = \"   \"").is_err());

        // Invalid semantic values and flags via CLI
        assert!(Config::load(None, ["--port", "0"]).is_err());
        assert!(Config::load(None, ["--min-damage", "-0.5"]).is_err());
        assert!(Config::load(None, ["--min-damage", "NaN"]).is_err());
        assert!(Config::load(None, ["--deadlock-dir", ""]).is_err());
        assert!(Config::load(None, ["--replay", ""]).is_err());
        assert!(Config::load(None, ["--broadcast", "  "]).is_err());
        assert!(Config::load(None, ["--config", ""]).is_err());
    }

    #[test]
    fn explicit_missing_config_path_returns_error() {
        let dir = tempdir().expect("tempdir");
        let missing = dir.path().join("explicit-missing.toml");
        let missing_str = missing.to_string_lossy().into_owned();

        let err = Config::load(None, ["--config", &missing_str])
            .expect_err("explicit missing --config must error");
        assert!(matches!(err, ConfigError::Io { .. }));
    }

    #[test]
    fn help_flag_short_circuits_before_reading_broken_toml() {
        let dir = tempdir().expect("tempdir");
        let broken_toml = dir.path().join("hdi.toml");
        fs::write(&broken_toml, "[[[broken toml").expect("write broken toml");

        let short_outcome =
            Config::load(Some(&broken_toml), ["-h"]).expect("-h should ignore broken hdi.toml");
        assert!(matches!(short_outcome, CliOutcome::Help(ref text) if text.contains("hdi-helper")));

        let long_outcome = Config::load(Some(&broken_toml), ["--help"])
            .expect("--help should ignore broken hdi.toml");
        assert!(matches!(long_outcome, CliOutcome::Help(ref text) if text.contains("--port")));
    }

    #[test]
    fn equals_flag_syntax_and_unknown_flag_errors() {
        let dir = tempdir().expect("tempdir");
        let cfg_path = dir.path().join("custom.toml");
        fs::write(&cfg_path, "port = 20000\n").expect("write custom toml");
        let cfg_arg = format!("--config={}", cfg_path.display());

        let outcome = Config::load(
            None,
            [
                cfg_arg.as_str(),
                "--min-damage=4.25",
                "--hold-ms=1500",
                "--sync-offset-ms=-75",
                "--broadcast=http://127.0.0.1:9000",
            ],
        )
        .expect("= flag syntax should succeed");

        let CliOutcome::Run(cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert_eq!(cfg.port, 20000);
        assert_eq!(cfg.min_damage, 4.25);
        assert_eq!(cfg.hold_ms, 1500);
        assert_eq!(cfg.sync_offset_ms, -75);
        assert_eq!(cfg.broadcast.as_deref(), Some("http://127.0.0.1:9000"));

        assert!(Config::load(None, ["--bogus-flag"]).is_err());
        assert!(Config::load(None, ["--bogus-flag=1"]).is_err());
        assert!(Config::load(None, ["--port"]).is_err());
        assert!(Config::load(None, ["unexpected-positional"]).is_err());
    }

    #[test]
    fn positional_dem_argument_sets_replay_and_overrides_toml() {
        let dir = tempdir().expect("tempdir");
        let toml_path = dir.path().join("hdi.toml");
        fs::write(&toml_path, "replay = '/toml/older.dem'\nport = 19999\n").expect("write toml");

        // Positional .dem overrides hdi.toml and supports spaces and '=' in filenames.
        let outcome = Config::load(
            Some(&toml_path),
            ["--hold-ms", "1250", "/replays/match=135966048 final.dem"],
        )
        .expect("positional .dem must parse");
        let CliOutcome::Run(cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert_eq!(cfg.port, 19999);
        assert_eq!(cfg.hold_ms, 1250);
        assert_eq!(
            cfg.replay,
            Some(PathBuf::from("/replays/match=135966048 final.dem"))
        );

        // Case-insensitive .DEM extension works too.
        let upper = Config::load(None, [r"C:\Replays\135966048.DEM"]).expect("uppercase .DEM");
        let CliOutcome::Run(upper_cfg) = upper else {
            panic!("expected Run outcome");
        };
        assert_eq!(
            upper_cfg.replay,
            Some(PathBuf::from(r"C:\Replays\135966048.DEM"))
        );

        // Reject multiple replay paths (duplicate positional or positional + --replay).
        assert!(Config::load(None, ["a.dem", "b.dem"]).is_err());
        assert!(Config::load(None, ["--replay", "a.dem", "b.dem"]).is_err());
        assert!(Config::load(None, ["a.dem", "--replay", "b.dem"]).is_err());
        assert!(Config::load(None, ["a.dem", "--replay=b.dem"]).is_err());
        assert!(Config::load(None, ["not-a-replay.txt"]).is_err());
    }

    #[test]
    fn cli_parses_headless_and_all_supported_flags() {
        let dir = tempdir().expect("tempdir");
        let cfg_path = dir.path().join("custom.toml");
        fs::write(&cfg_path, "headless = false\nport = 18791\n").expect("write custom toml");
        let cfg_str = cfg_path.to_string_lossy().into_owned();

        let outcome = Config::load(
            None,
            [
                "--headless",
                "--config",
                &cfg_str,
                "--port",
                "19876",
                "--sync-offset-ms",
                "-120",
                "--broadcast",
                "http://127.0.0.1:8080/tv",
                "/replays/135966048.dem",
            ],
        )
        .expect("all supported flags must parse");

        let CliOutcome::Run(cfg) = outcome else {
            panic!("expected Run outcome");
        };
        assert!(cfg.headless);
        assert!(!cfg.should_use_status_window());
        assert_eq!(cfg.port, 19876);
        assert_eq!(cfg.sync_offset_ms, -120);
        assert_eq!(cfg.broadcast.as_deref(), Some("http://127.0.0.1:8080/tv"));
        assert_eq!(cfg.replay, Some(PathBuf::from("/replays/135966048.dem")));

        let toml_headless = Config::from_toml_str("headless = true\n").expect("toml headless");
        assert!(toml_headless.headless);
        assert!(Config::from_toml_str("headless = \"true\"\n").is_err());
        assert!(Config::from_toml_str("headless = maybe\n").is_err());
        assert!(Config::load(None, ["--headless=true"]).is_err());
    }
}
