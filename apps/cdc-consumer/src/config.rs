//! Environment configuration for the CDC consumer.
//!
//! Mirrors the web app's Redis variables (`REDIS_URL` / `REDIS_DB`) and adds
//! the consumer-group settings. Every value is validated at startup so a bad
//! environment fails with a clear message before any Redis command runs.

use std::path::PathBuf;

use todo_domain::CHANGES_STREAM;

/// Fixed consumer group name on the CDC stream.
///
/// Feature 021-02 moves the sink to its own group. The 020 logging consumer
/// already ACKed historical entries under `cdc-consumer`; reusing that group
/// would silently skip that history. Starting `cdc-sqlite` at `0` replays the
/// whole stream into SQLite on first deployment. The old group is left in
/// place (deleting it is a manual Redis operation, not code).
pub const CONSUMER_GROUP: &str = "cdc-sqlite";

/// Default Redis stream key holding the change events.
pub const DEFAULT_STREAM_KEY: &str = CHANGES_STREAM;
pub const DEFAULT_START_ID: &str = "0";
pub const DEFAULT_BATCH_SIZE: usize = 100;
pub const DEFAULT_BLOCK_MS: usize = 5000;
pub const DEFAULT_CHECKPOINT_SECS: usize = 10;
pub const DEFAULT_BATCH_MAX: usize = 100;

/// Consumer runtime configuration, parsed from the environment once at
/// startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub redis_url: String,
    pub redis_db: i64,
    pub stream_key: String,
    pub consumer_name: String,
    pub start_id: String,
    pub batch_size: usize,
    pub block_ms: usize,
    pub checkpoint_secs: usize,
    pub batch_max: usize,
    pub sqlite_path: PathBuf,
}

impl Config {
    /// Reads and validates every setting from the process environment.
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Pure constructor shared by `from_env` and unit tests.
    pub fn from_lookup<F>(get: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let redis_url = get("REDIS_URL")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "redis://127.0.0.1:6379".to_string());

        let redis_db = match get("REDIS_DB") {
            None => 0,
            Some(raw) => {
                let value: i64 = raw
                    .trim()
                    .parse()
                    .map_err(|_| format!("REDIS_DB must be a non-negative integer, got {raw:?}"))?;
                if value < 0 {
                    return Err(format!(
                        "REDIS_DB must be a non-negative integer, got {raw:?}"
                    ));
                }
                value
            }
        };

        let stream_key = match get("CDC_STREAM_KEY") {
            None => DEFAULT_STREAM_KEY.to_string(),
            Some(raw) if raw.trim().is_empty() => {
                return Err("CDC_STREAM_KEY must not be empty".to_string());
            }
            Some(raw) => raw.trim().to_string(),
        };

        let consumer_name = match get("CDC_CONSUMER_NAME") {
            None => default_consumer_name(),
            Some(raw) if raw.trim().is_empty() => {
                return Err("CDC_CONSUMER_NAME must not be empty".to_string());
            }
            Some(raw) => raw.trim().to_string(),
        };

        let start_id = match get("CDC_START_ID") {
            None => DEFAULT_START_ID.to_string(),
            Some(raw) => {
                let value = raw.trim().to_string();
                if !valid_start_id(&value) {
                    return Err(format!(
                        "CDC_START_ID must be '$' or a stream id like '0' or '0-0', got {raw:?}"
                    ));
                }
                value
            }
        };

        let batch_size =
            parse_positive("CDC_BATCH_SIZE", get("CDC_BATCH_SIZE"), DEFAULT_BATCH_SIZE)?;
        let block_ms = parse_positive("CDC_BLOCK_MS", get("CDC_BLOCK_MS"), DEFAULT_BLOCK_MS)?;
        let checkpoint_secs = parse_positive(
            "CDC_CHECKPOINT_SECS",
            get("CDC_CHECKPOINT_SECS"),
            DEFAULT_CHECKPOINT_SECS,
        )?;
        let batch_max = parse_positive("CDC_BATCH_MAX", get("CDC_BATCH_MAX"), DEFAULT_BATCH_MAX)?;

        let home = get("HOME")
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            });
        let sqlite_path = match get("CDC_SQLITE_PATH") {
            None => home
                .map(|home| PathBuf::from(home).join("todos_log.db"))
                .ok_or_else(|| {
                    "CDC_SQLITE_PATH is not set and HOME is unavailable to resolve ~/todos_log.db"
                        .to_string()
                })?,
            Some(raw) => {
                let raw = raw.trim();
                if raw.is_empty() {
                    return Err("CDC_SQLITE_PATH must not be empty".to_string());
                }
                expand_home(raw, home.as_deref())?
            }
        };

        Ok(Self {
            redis_url,
            redis_db,
            stream_key,
            consumer_name,
            start_id,
            batch_size,
            block_ms,
            checkpoint_secs,
            batch_max,
            sqlite_path,
        })
    }
}

fn expand_home(raw: &str, home: Option<&str>) -> Result<PathBuf, String> {
    if raw == "~" || raw.starts_with("~/") {
        let home = home.ok_or_else(|| {
            format!("CDC_SQLITE_PATH uses ~ but HOME is unavailable to resolve {raw:?}")
        })?;
        let rest = raw.strip_prefix("~/").unwrap_or("");
        if rest.is_empty() {
            return Ok(PathBuf::from(home));
        }
        return Ok(PathBuf::from(home).join(rest));
    }
    Ok(PathBuf::from(raw))
}

fn parse_positive(name: &str, raw: Option<String>, default: usize) -> Result<usize, String> {
    match raw {
        None => Ok(default),
        Some(raw) => {
            let value: usize = raw
                .trim()
                .parse()
                .map_err(|_| format!("{name} must be a positive integer, got {raw:?}"))?;
            if value == 0 {
                return Err(format!("{name} must be a positive integer, got {raw:?}"));
            }
            Ok(value)
        }
    }
}

fn valid_start_id(value: &str) -> bool {
    if value == "$" {
        return true;
    }
    let mut parts = value.split('-');
    let first = parts.next().unwrap_or_default();
    let second = parts.next();
    if parts.next().is_some() {
        return false;
    }
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(first) && second.is_none_or(digits)
}

/// Consumer name defaults to the machine hostname so every Pi/container has a
/// sensible identity without configuration; `CDC_CONSUMER_NAME` overrides it.
fn default_consumer_name() -> String {
    if let Ok(hostname) = std::env::var("HOSTNAME") {
        let hostname = hostname.trim();
        if !hostname.is_empty() {
            return hostname.to_string();
        }
    }
    if let Ok(hostname) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let hostname = hostname.trim();
        if !hostname.is_empty() {
            return hostname.to_string();
        }
    }
    if let Ok(output) = std::process::Command::new("hostname").output()
        && output.status.success()
    {
        let hostname = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !hostname.is_empty() {
            return hostname;
        }
    }
    "cdc-consumer".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn parse(overrides: &[(&str, &str)]) -> Result<Config, String> {
        let map: HashMap<String, String> = overrides
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        Config::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn defaults_match_the_documented_contract() {
        let config = parse(&[]).unwrap();
        assert_eq!(config.redis_url, "redis://127.0.0.1:6379");
        assert_eq!(config.redis_db, 0);
        assert_eq!(config.stream_key, "todo:changes");
        assert_eq!(config.start_id, "0");
        assert_eq!(config.batch_size, 100);
        assert_eq!(config.block_ms, 5000);
        assert_eq!(config.checkpoint_secs, 10);
        assert_eq!(config.batch_max, 100);
        assert!(!config.consumer_name.is_empty());
        assert!(config.sqlite_path.ends_with("todos_log.db"));
    }

    #[test]
    fn every_value_can_be_overridden() {
        let config = parse(&[
            ("REDIS_URL", "redis://10.0.0.2:6380"),
            ("REDIS_DB", "15"),
            ("CDC_STREAM_KEY", "test:changes"),
            ("CDC_CONSUMER_NAME", "worker-1"),
            ("CDC_START_ID", "$"),
            ("CDC_BATCH_SIZE", "25"),
            ("CDC_BLOCK_MS", "250"),
            ("CDC_CHECKPOINT_SECS", "3"),
            ("CDC_BATCH_MAX", "25"),
            ("CDC_SQLITE_PATH", "/tmp/todos_test.db"),
        ])
        .unwrap();
        assert_eq!(config.redis_url, "redis://10.0.0.2:6380");
        assert_eq!(config.redis_db, 15);
        assert_eq!(config.stream_key, "test:changes");
        assert_eq!(config.consumer_name, "worker-1");
        assert_eq!(config.start_id, "$");
        assert_eq!(config.batch_size, 25);
        assert_eq!(config.block_ms, 250);
        assert_eq!(config.checkpoint_secs, 3);
        assert_eq!(config.batch_max, 25);
        assert_eq!(config.sqlite_path, PathBuf::from("/tmp/todos_test.db"));
    }

    #[test]
    fn sqlite_path_defaults_to_home_and_expands_tilde() {
        let config = parse(&[
            ("HOME", "/home/todoers"),
            ("CDC_SQLITE_PATH", "~/data/log.db"),
        ])
        .unwrap();
        assert_eq!(
            config.sqlite_path,
            PathBuf::from("/home/todoers/data/log.db")
        );

        let config = parse(&[("HOME", "/home/todoers")]).unwrap();
        assert_eq!(
            config.sqlite_path,
            PathBuf::from("/home/todoers/todos_log.db")
        );

        let error = parse(&[("CDC_SQLITE_PATH", "   ")]).unwrap_err();
        assert!(error.contains("CDC_SQLITE_PATH"), "{error}");
    }

    #[test]
    fn start_id_accepts_zero_dollar_and_full_stream_ids() {
        for id in ["0", "0-0", "1700000000000-3", "$"] {
            assert!(parse(&[("CDC_START_ID", id)]).is_ok(), "{id}");
        }
    }

    #[test]
    fn invalid_values_are_rejected_with_clear_errors() {
        for (name, value, expected) in [
            ("REDIS_DB", "abc", "REDIS_DB"),
            ("REDIS_DB", "-1", "REDIS_DB"),
            ("CDC_BATCH_SIZE", "0", "CDC_BATCH_SIZE"),
            ("CDC_BATCH_SIZE", "nope", "CDC_BATCH_SIZE"),
            ("CDC_BLOCK_MS", "0", "CDC_BLOCK_MS"),
            ("CDC_BLOCK_MS", "1.5", "CDC_BLOCK_MS"),
            ("CDC_CHECKPOINT_SECS", "0", "CDC_CHECKPOINT_SECS"),
            ("CDC_CHECKPOINT_SECS", "nope", "CDC_CHECKPOINT_SECS"),
            ("CDC_BATCH_MAX", "0", "CDC_BATCH_MAX"),
            ("CDC_BATCH_MAX", "-5", "CDC_BATCH_MAX"),
            ("CDC_STREAM_KEY", "   ", "CDC_STREAM_KEY"),
            ("CDC_CONSUMER_NAME", "", "CDC_CONSUMER_NAME"),
            ("CDC_START_ID", "latest", "CDC_START_ID"),
            ("CDC_START_ID", "", "CDC_START_ID"),
        ] {
            let error = parse(&[(name, value)]).unwrap_err();
            assert!(
                error.contains(expected),
                "{name}={value:?} produced {error:?}"
            );
        }
    }
}
