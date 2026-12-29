use std::time::Duration;

use redis::aio::{ConnectionManager, ConnectionManagerConfig};

use crate::config::Config;

/// Longest a single connection attempt may take before it is reported as a
/// failure. The OS TCP timeout is minutes long, which would turn an unreachable
/// Redis into a hanging request; two seconds is plenty for a local Redis.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);

/// The single place where a Redis client is constructed.
///
/// The configured database is encoded in the client itself
/// (`ConnectionInfo::redis.db`) instead of being sent as a one-off `SELECT`,
/// so every reconnection performed by `ConnectionManager` re-selects it too.
pub async fn connect(config: &Config) -> Result<ConnectionManager, String> {
    let client = client_for(config)?;
    let mut connection = ConnectionManager::new_with_config(client, manager_config())
        .await
        .map_err(|error| format!("cannot connect to Redis: {error}"))?;
    // `ConnectionManager` can reconnect lazily in the background, so an
    // unreachable Redis must be caught here to keep startup fail-fast.
    let _: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("cannot connect to Redis: {error}"))?;
    Ok(connection)
}

/// Builds the Redis client with the configured database already applied.
///
/// `REDIS_DB` wins over a database embedded in `REDIS_URL`, matching the
/// previous explicit `SELECT` behavior. Because the database lives in the
/// client, it is applied on the initial connection and on every reconnect.
fn client_for(config: &Config) -> Result<redis::Client, String> {
    let client = redis::Client::open(config.redis_url.clone())
        .map_err(|error| format!("invalid Redis URL: {error}"))?;
    let mut connection_info = client.get_connection_info().clone();
    connection_info.redis.db = config.redis_db;
    redis::Client::open(connection_info)
        .map_err(|error| format!("invalid Redis configuration: {error}"))
}

/// Bounds how long a request can wait for a reconnect.
///
/// `ConnectionManager`'s defaults retry six times with a 100x factor: while
/// Redis is down a request would block on the backoff for minutes. One short
/// retry keeps calls failing within seconds, and the next command simply tries
/// to reconnect again, so the app still recovers on its own when Redis returns.
fn manager_config() -> ConnectionManagerConfig {
    ConnectionManagerConfig::new()
        .set_number_of_retries(1)
        .set_connection_timeout(CONNECTION_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(redis_url: &str, redis_db: i64) -> Config {
        Config {
            redis_url: redis_url.to_string(),
            redis_db,
        }
    }

    /// Uses `REDIS_TEST_URL` (default `redis://127.0.0.1:6379`) on Database 15
    /// so the development data in Database 1 is never touched.
    fn live_config() -> Config {
        config(
            &std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            15,
        )
    }

    #[test]
    fn client_applies_the_configured_database() {
        let client = client_for(&config("redis://127.0.0.1:6379", 1)).unwrap();
        assert_eq!(client.get_connection_info().redis.db, 1);
    }

    #[test]
    fn configured_database_overrides_the_url_database() {
        let client = client_for(&config("redis://127.0.0.1:6379/0", 1)).unwrap();
        assert_eq!(client.get_connection_info().redis.db, 1);
    }

    #[test]
    fn invalid_url_is_reported() {
        let error = client_for(&config("not-a-redis-url", 0)).unwrap_err();
        assert!(error.starts_with("invalid Redis URL:"), "{error}");
    }

    #[tokio::test]
    async fn unreachable_redis_fails_fast_instead_of_hanging() {
        let started = tokio::time::Instant::now();
        let error = match connect(&config("redis://127.0.0.1:1", 0)).await {
            Ok(_) => panic!("nothing listens on port 1"),
            Err(error) => error,
        };
        assert!(error.starts_with("cannot connect to Redis:"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "startup took {:?}; reconnect policy must not hang",
            started.elapsed()
        );
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_manager_reconnects_and_keeps_serving_the_configured_database() {
        use redis::aio::ConnectionLike;

        // This test kills every normal Redis client connection, so it must
        // not run beside any other live Redis test.
        let _guard = crate::data::live_test_support::lock_live_redis().await;

        let config = live_config();
        let manager = connect(&config)
            .await
            .expect("live Redis must be reachable");
        assert_eq!(manager.get_db(), 15);

        let key = format!("todoers:reconnect:{}", std::process::id());
        let after_key = format!("{key}:after");

        let mut connection = manager.clone();
        let _: () = redis::cmd("SET")
            .arg(&key)
            .arg("before")
            .query_async(&mut connection)
            .await
            .expect("initial write");

        // Drop every normal server connection, including the manager's, from an
        // independent admin connection. `SKIPME yes` keeps the killer alive.
        let client = redis::Client::open(config.redis_url.clone()).expect("valid Redis URL");
        let mut admin = client
            .get_multiplexed_async_connection()
            .await
            .expect("admin connection");
        let killed: i64 = redis::cmd("CLIENT")
            .arg("KILL")
            .arg("TYPE")
            .arg("normal")
            .arg("SKIPME")
            .arg("yes")
            .query_async(&mut admin)
            .await
            .expect("client kill");
        assert!(
            killed >= 1,
            "at least the manager connection must be killed"
        );

        // The first command after the kill may observe the dead socket; the
        // manager reconnects in the background and later commands must succeed
        // without rebuilding it.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
        let value = loop {
            let mut connection = manager.clone();
            match redis::cmd("GET")
                .arg(&key)
                .query_async::<Option<String>>(&mut connection)
                .await
            {
                Ok(value) => break value,
                Err(error) => {
                    assert!(
                        tokio::time::Instant::now() < deadline,
                        "manager did not reconnect: {error}"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        };
        // A reconnected manager that fell back to Database 0 would read nothing.
        assert_eq!(
            value.as_deref(),
            Some("before"),
            "reconnected manager must stay on database 15"
        );

        let mut connection = manager.clone();
        let _: () = redis::cmd("SET")
            .arg(&after_key)
            .arg("after")
            .query_async(&mut connection)
            .await
            .expect("write after reconnect");
        let mut connection = manager.clone();
        let after: Option<String> = redis::cmd("GET")
            .arg(&after_key)
            .query_async(&mut connection)
            .await
            .expect("read after reconnect");
        assert_eq!(after.as_deref(), Some("after"));

        let mut connection = manager.clone();
        let _: () = redis::cmd("DEL")
            .arg(&key)
            .arg(&after_key)
            .query_async(&mut connection)
            .await
            .expect("cleanup");
    }
}
