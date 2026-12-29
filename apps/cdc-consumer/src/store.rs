//! SQLite persistence layer for the CDC sink (feature 021-01).
//!
//! Owns one `rusqlite` connection opened against the configured database path.
//! At open it enables WAL + `synchronous=NORMAL` + a 5 s busy timeout and
//! creates the idempotent schema (`todos_log`, `todos_log_dead_letter`,
//! `schema_version = 1`). Only SQLite 3.34.1-compatible features are used so
//! the Pi's system `libsqlite3` can link the binary without `bundled`.
//!
//! The API is synchronous (rusqlite is blocking); callers in 021-02 decide
//! where to run it off the tokio worker threads.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, params};
use todo_domain::ChangeEvent;

/// Error opening or writing the SQLite store. Every message names the issue
/// clearly; opening never panics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError {
    message: String,
}

impl StoreError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

/// Result of an idempotent batch insert: how many rows were written vs how
/// many `stream_id`s already existed and were ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InsertStats {
    pub inserted: usize,
    pub ignored: usize,
}

/// Result of a checkpoint transaction: stats for the valid events and for
/// the dead-letter entries written (or ignored) together in one commit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckpointStats {
    pub events: InsertStats,
    pub dead_letters: InsertStats,
}

/// One synchronous SQLite store for `todos_log`.
pub struct SqliteStore {
    conn: Connection,
    path: PathBuf,
}

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS todos_log (
    stream_id      TEXT PRIMARY KEY NOT NULL,
    v              INTEGER NOT NULL,
    ts_ms          INTEGER NOT NULL,
    op             TEXT NOT NULL,
    todo_id        INTEGER NOT NULL,
    date           TEXT NOT NULL,
    priority       INTEGER NOT NULL,
    todo           TEXT NOT NULL,
    category       TEXT NOT NULL,
    is_done        INTEGER NOT NULL,
    time_minutes   INTEGER NOT NULL,
    cloned_from    INTEGER NULL,
    source         TEXT NOT NULL,
    ingested_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_todos_log_todo_id_ts
    ON todos_log (todo_id, ts_ms);

CREATE INDEX IF NOT EXISTS idx_todos_log_op_ts
    ON todos_log (op, ts_ms);

CREATE TABLE IF NOT EXISTS todos_log_dead_letter (
    stream_id      TEXT PRIMARY KEY NOT NULL,
    raw_fields     TEXT NOT NULL,
    reason         TEXT NOT NULL,
    ingested_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY NOT NULL
);

INSERT OR IGNORE INTO schema_version (version) VALUES (1);
"#;

impl SqliteStore {
    /// Open (or create) the database at `path`, configure SQLite, and apply
    /// the idempotent v1 schema. Fails with an error naming `path` when the
    /// parent directory is missing or SQLite cannot open the file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err(StoreError::new(
                "cannot open SQLite database: path is empty",
            ));
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.is_dir()
        {
            return Err(StoreError::new(format!(
                "cannot open SQLite database at {}: parent directory {} does not exist or is not a directory",
                path.display(),
                parent.display()
            )));
        }
        if path.is_dir() {
            return Err(StoreError::new(format!(
                "cannot open SQLite database at {}: path is a directory",
                path.display()
            )));
        }

        let conn = Connection::open(path).map_err(|error| {
            StoreError::new(format!(
                "cannot open SQLite database at {}: {error}",
                path.display()
            ))
        })?;
        conn.busy_timeout(Duration::from_millis(5000))
            .map_err(|error| {
                StoreError::new(format!(
                    "cannot set SQLite busy_timeout on {}: {error}",
                    path.display()
                ))
            })?;
        let _: String = conn
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(|error| {
                StoreError::new(format!(
                    "cannot enable SQLite WAL mode on {}: {error}",
                    path.display()
                ))
            })?;
        conn.execute_batch("PRAGMA synchronous = NORMAL;")
            .map_err(|error| {
                StoreError::new(format!(
                    "cannot set SQLite synchronous=NORMAL on {}: {error}",
                    path.display()
                ))
            })?;
        conn.execute_batch(SCHEMA_V1).map_err(|error| {
            StoreError::new(format!(
                "cannot create SQLite schema on {}: {error}",
                path.display()
            ))
        })?;

        Ok(Self {
            conn,
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Insert a batch of CDC events in one SQLite transaction using
    /// `INSERT OR IGNORE` on the `stream_id` primary key. Any failure rolls
    /// the whole transaction back, leaving no partial batch. `ingested_at_ms`
    /// is injected so tests are deterministic.
    pub fn insert_events(
        &mut self,
        batch: &[(String, ChangeEvent)],
        ingested_at_ms: i64,
    ) -> Result<InsertStats, StoreError> {
        if batch.is_empty() {
            return Ok(InsertStats::default());
        }
        self.insert_checkpoint(batch, &[], ingested_at_ms)
            .map(|stats| stats.events)
    }

    /// Insert malformed stream entries into `todos_log_dead_letter`, one
    /// transaction with `INSERT OR IGNORE` on `stream_id`. Entries are
    /// `(stream_id, raw_fields, reason)`.
    pub fn insert_dead_letters(
        &mut self,
        entries: &[(String, String, String)],
        ingested_at_ms: i64,
    ) -> Result<InsertStats, StoreError> {
        if entries.is_empty() {
            return Ok(InsertStats::default());
        }
        self.insert_checkpoint(&[], entries, ingested_at_ms)
            .map(|stats| stats.dead_letters)
    }

    /// Commit one checkpoint batch: valid events and malformed dead letters
    /// are written in the **same SQLite transaction** with `INSERT OR IGNORE`
    /// on `stream_id`, so either both tables advance or neither does. This is
    /// the API the batch handler must use before ACKing a batch.
    pub fn insert_checkpoint(
        &mut self,
        events: &[(String, ChangeEvent)],
        dead_letters: &[(String, String, String)],
        ingested_at_ms: i64,
    ) -> Result<CheckpointStats, StoreError> {
        if events.is_empty() && dead_letters.is_empty() {
            return Ok(CheckpointStats::default());
        }

        let path = self.path.clone();
        let tx = self.conn.transaction().map_err(|error| {
            StoreError::new(format!(
                "cannot start SQLite transaction on {}: {error}",
                path.display()
            ))
        })?;
        let events_stats = insert_events_tx(&tx, &path, events, ingested_at_ms)?;
        let dead_letters_stats = insert_dead_letters_tx(&tx, &path, dead_letters, ingested_at_ms)?;
        tx.commit().map_err(|error| {
            StoreError::new(format!(
                "cannot commit SQLite transaction on {}: {error}",
                path.display()
            ))
        })?;
        Ok(CheckpointStats {
            events: events_stats,
            dead_letters: dead_letters_stats,
        })
    }
}

fn insert_events_tx(
    tx: &rusqlite::Transaction<'_>,
    path: &Path,
    batch: &[(String, ChangeEvent)],
    ingested_at_ms: i64,
) -> Result<InsertStats, StoreError> {
    if batch.is_empty() {
        return Ok(InsertStats::default());
    }
    let mut stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO todos_log (
                stream_id, v, ts_ms, op, todo_id, date, priority, todo,
                category, is_done, time_minutes, cloned_from, source,
                ingested_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        )
        .map_err(|error| write_error(path, "prepare todo insert", error))?;

    let mut inserted = 0usize;
    for (stream_id, event) in batch {
        let todo_id = u64_to_i64("todo_id", event.todo_id)?;
        let cloned_from = event
            .cloned_from
            .map(|id| u64_to_i64("cloned_from", id))
            .transpose()?;
        let changed = stmt
            .execute(params![
                stream_id,
                1i64,
                event.ts_ms,
                event.op.as_str(),
                todo_id,
                event.date,
                i64::from(event.priority),
                event.todo,
                event.category,
                i64::from(event.is_done),
                i64::from(event.time_minutes),
                cloned_from,
                event.source.as_str(),
                ingested_at_ms,
            ])
            .map_err(|error| write_error(path, "insert todo event", error))?;
        inserted += changed;
    }
    Ok(InsertStats {
        inserted,
        ignored: batch.len() - inserted,
    })
}

fn insert_dead_letters_tx(
    tx: &rusqlite::Transaction<'_>,
    path: &Path,
    entries: &[(String, String, String)],
    ingested_at_ms: i64,
) -> Result<InsertStats, StoreError> {
    if entries.is_empty() {
        return Ok(InsertStats::default());
    }
    let mut stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO todos_log_dead_letter
                (stream_id, raw_fields, reason, ingested_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .map_err(|error| write_error(path, "prepare dead-letter insert", error))?;

    let mut inserted = 0usize;
    for (stream_id, raw_fields, reason) in entries {
        let changed = stmt
            .execute(params![stream_id, raw_fields, reason, ingested_at_ms])
            .map_err(|error| write_error(path, "insert dead-letter event", error))?;
        inserted += changed;
    }
    Ok(InsertStats {
        inserted,
        ignored: entries.len() - inserted,
    })
}

fn write_error(path: &Path, context: &str, error: rusqlite::Error) -> StoreError {
    StoreError::new(format!(
        "SQLite {context} failed on {}: {error}",
        path.display()
    ))
}

fn u64_to_i64(name: &str, value: u64) -> Result<i64, StoreError> {
    i64::try_from(value)
        .map_err(|_| StoreError::new(format!("{name} {value} exceeds SQLite INTEGER range")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use todo_domain::{ChangeOp, ChangeSource};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDb {
        dir: PathBuf,
        path: PathBuf,
    }

    impl TempDb {
        fn new(label: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "todoers-cdc-store-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("todos_log.db");
            Self { dir, path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn event(todo_id: u64, minutes: u32, done: bool) -> ChangeEvent {
        ChangeEvent {
            ts_ms: 1_766_000_000_123 + todo_id as i64,
            op: ChangeOp::Updated,
            todo_id,
            date: "2026-12-29".to_string(),
            priority: 2,
            todo: format!("Revisar café — 日本語 #{todo_id}"),
            category: "Work".to_string(),
            is_done: done,
            time_minutes: minutes,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    fn batch() -> Vec<(String, ChangeEvent)> {
        vec![
            ("100-0".to_string(), event(1, 0, false)),
            ("101-0".to_string(), event(2, 45, true)),
        ]
    }

    fn query_count(store: &SqliteStore, table: &str) -> i64 {
        store
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    fn column_names(store: &SqliteStore, table: &str) -> Vec<String> {
        let mut stmt = store
            .conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        stmt.query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn index_names(store: &SqliteStore, table: &str) -> Vec<String> {
        let mut stmt = store
            .conn
            .prepare(&format!("PRAGMA index_list({table})"))
            .unwrap();
        let mut names: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn fresh_open_creates_schema_indexes_version_and_wal() {
        let temp = TempDb::new("create");
        let store = SqliteStore::open(&temp.path).unwrap();

        assert_eq!(
            column_names(&store, "todos_log"),
            vec![
                "stream_id",
                "v",
                "ts_ms",
                "op",
                "todo_id",
                "date",
                "priority",
                "todo",
                "category",
                "is_done",
                "time_minutes",
                "cloned_from",
                "source",
                "ingested_at_ms",
            ]
        );
        assert_eq!(
            column_names(&store, "todos_log_dead_letter"),
            vec!["stream_id", "raw_fields", "reason", "ingested_at_ms"]
        );
        assert_eq!(column_names(&store, "schema_version"), vec!["version"]);
        assert_eq!(
            index_names(&store, "todos_log")
                .into_iter()
                .filter(|name| !name.starts_with("sqlite_autoindex"))
                .collect::<Vec<_>>(),
            vec!["idx_todos_log_op_ts", "idx_todos_log_todo_id_ts"]
        );
        for (index, columns) in [
            ("idx_todos_log_todo_id_ts", vec!["todo_id", "ts_ms"]),
            ("idx_todos_log_op_ts", vec!["op", "ts_ms"]),
        ] {
            let mut stmt = store
                .conn
                .prepare(&format!("PRAGMA index_info({index})"))
                .unwrap();
            let actual: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(2))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert_eq!(actual, columns, "{index}");
        }

        let journal_mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        let synchronous: i64 = store
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1); // NORMAL
        let version: i64 = store
            .conn
            .query_row("SELECT version FROM schema_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
    }

    #[test]
    fn reopening_is_a_noop_that_preserves_rows() {
        let temp = TempDb::new("reopen");
        {
            let mut store = SqliteStore::open(&temp.path).unwrap();
            let stats = store.insert_events(&batch(), 7_000).unwrap();
            assert_eq!(
                stats,
                InsertStats {
                    inserted: 2,
                    ignored: 0
                }
            );
        }
        let store = SqliteStore::open(&temp.path).unwrap();
        assert_eq!(query_count(&store, "todos_log"), 2);
        let versions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(versions, 1);
    }

    #[test]
    fn batch_insert_writes_field_for_field_values() {
        let temp = TempDb::new("fields");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        let mut second = event(2, 45, true);
        second.cloned_from = Some(77);
        second.source = ChangeSource::Clone;
        let entries = vec![
            ("100-0".to_string(), event(1, 0, false)),
            ("101-0".to_string(), second),
        ];
        store.insert_events(&entries, 1_234_567).unwrap();

        let row = store
            .conn
            .query_row(
                "SELECT stream_id, v, ts_ms, op, todo_id, date, priority, todo, category, is_done, time_minutes, cloned_from, source, ingested_at_ms FROM todos_log WHERE stream_id = '100-0'",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, i64>(9)?,
                        row.get::<_, i64>(10)?,
                        row.get::<_, Option<i64>>(11)?,
                        row.get::<_, String>(12)?,
                        row.get::<_, i64>(13)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row.0, "100-0");
        assert_eq!(row.1, 1);
        assert_eq!(row.2, 1_766_000_000_124);
        assert_eq!(row.3, "updated");
        assert_eq!(row.4, 1);
        assert_eq!(row.5, "2026-12-29");
        assert_eq!(row.6, 2);
        assert_eq!(row.7, "Revisar café — 日本語 #1");
        assert_eq!(row.8, "Work");
        assert_eq!(row.9, 0);
        assert_eq!(row.10, 0);
        assert_eq!(row.11, None);
        assert_eq!(row.12, "app");
        assert_eq!(row.13, 1_234_567);

        let done_row = store
            .conn
            .query_row(
                "SELECT is_done, time_minutes, cloned_from, source FROM todos_log WHERE stream_id = '101-0'",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(done_row, (1, 45, Some(77), "clone".to_string()));
    }

    #[test]
    fn duplicate_stream_ids_are_ignored_and_mixed_batches_insert_only_new() {
        let temp = TempDb::new("duplicates");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        let first = store.insert_events(&batch(), 10).unwrap();
        assert_eq!(
            first,
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );

        let again = store.insert_events(&batch(), 20).unwrap();
        assert_eq!(
            again,
            InsertStats {
                inserted: 0,
                ignored: 2
            }
        );
        assert_eq!(query_count(&store, "todos_log"), 2);

        let mut mixed = batch();
        mixed.push(("102-0".to_string(), event(3, 5, false)));
        let stats = store.insert_events(&mixed, 30).unwrap();
        assert_eq!(
            stats,
            InsertStats {
                inserted: 1,
                ignored: 2
            }
        );
        assert_eq!(query_count(&store, "todos_log"), 3);
    }

    #[test]
    fn failure_mid_batch_rolls_back_the_whole_transaction() {
        let temp = TempDb::new("rollback");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER fail_second BEFORE INSERT ON todos_log
                 WHEN NEW.stream_id = '101-0'
                 BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
            )
            .unwrap();

        let error = store.insert_events(&batch(), 10).unwrap_err();
        assert!(error.to_string().contains("simulated failure"), "{error}");
        assert_eq!(query_count(&store, "todos_log"), 0);
    }

    #[test]
    fn dead_letter_insert_round_trips_and_ignores_duplicates() {
        let temp = TempDb::new("deadletter");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        let entries = vec![
            (
                "200-0".to_string(),
                "op=created\n".to_string(),
                "missing field: time_minutes".to_string(),
            ),
            (
                "201-0".to_string(),
                "op=postponed\n".to_string(),
                "unknown change op: postponed".to_string(),
            ),
        ];
        assert_eq!(
            store.insert_dead_letters(&entries, 999).unwrap(),
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );
        assert_eq!(
            store.insert_dead_letters(&entries, 1000).unwrap(),
            InsertStats {
                inserted: 0,
                ignored: 2
            }
        );
        assert_eq!(query_count(&store, "todos_log_dead_letter"), 2);

        let row = store
            .conn
            .query_row(
                "SELECT raw_fields, reason, ingested_at_ms FROM todos_log_dead_letter WHERE stream_id = '200-0'",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "op=created\n".to_string(),
                "missing field: time_minutes".to_string(),
                999
            )
        );
    }

    #[test]
    fn checkpoint_commits_events_and_dead_letters_in_one_transaction() {
        let temp = TempDb::new("checkpoint");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        let dead_letters = vec![(
            "200-0".to_string(),
            "op=postponed\n".to_string(),
            "unknown change op: postponed".to_string(),
        )];
        let stats = store
            .insert_checkpoint(&batch(), &dead_letters, 4_242)
            .unwrap();
        assert_eq!(
            stats,
            CheckpointStats {
                events: InsertStats {
                    inserted: 2,
                    ignored: 0
                },
                dead_letters: InsertStats {
                    inserted: 1,
                    ignored: 0
                },
            }
        );
        assert_eq!(query_count(&store, "todos_log"), 2);
        assert_eq!(query_count(&store, "todos_log_dead_letter"), 1);

        let again = store
            .insert_checkpoint(&batch(), &dead_letters, 5_000)
            .unwrap();
        assert_eq!(
            again,
            CheckpointStats {
                events: InsertStats {
                    inserted: 0,
                    ignored: 2
                },
                dead_letters: InsertStats {
                    inserted: 0,
                    ignored: 1
                },
            }
        );
        assert_eq!(query_count(&store, "todos_log"), 2);
        assert_eq!(query_count(&store, "todos_log_dead_letter"), 1);
    }

    #[test]
    fn checkpoint_rolls_back_events_when_dead_letter_insert_fails() {
        let temp = TempDb::new("checkpoint_rollback");
        let mut store = SqliteStore::open(&temp.path).unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER fail_dead_letter BEFORE INSERT ON todos_log_dead_letter
                 WHEN NEW.stream_id = '200-0'
                 BEGIN SELECT RAISE(ABORT, 'simulated dead-letter failure'); END;",
            )
            .unwrap();
        let dead_letters = vec![(
            "200-0".to_string(),
            "op=postponed\n".to_string(),
            "unknown change op: postponed".to_string(),
        )];

        let error = store
            .insert_checkpoint(&batch(), &dead_letters, 10)
            .unwrap_err();
        assert!(
            error.to_string().contains("simulated dead-letter failure"),
            "{error}"
        );
        assert_eq!(query_count(&store, "todos_log"), 0);
        assert_eq!(query_count(&store, "todos_log_dead_letter"), 0);
    }

    #[test]
    fn bad_paths_fail_at_open_with_error_naming_path_without_panicking() {
        let temp = TempDb::new("badpath");
        let missing = temp.dir.join("does-not-exist").join("todos_log.db");
        let error = SqliteStore::open(&missing).err().unwrap();
        let text = error.to_string();
        assert!(text.contains(&missing.display().to_string()), "{text}");
        assert!(text.contains("does not exist"), "{text}");

        let dir_as_db = TempDb::new("is_dir");
        let error = SqliteStore::open(&dir_as_db.dir).err().unwrap();
        let text = error.to_string();
        assert!(
            text.contains(&dir_as_db.dir.display().to_string()),
            "{text}"
        );
        assert!(text.contains("directory"), "{text}");
    }
}
