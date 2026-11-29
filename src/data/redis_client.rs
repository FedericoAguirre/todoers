use redis::aio::MultiplexedConnection;

use crate::config::Config;

/// The single place where a Redis client is constructed.
pub async fn connect(config: &Config) -> Result<MultiplexedConnection, String> {
    let client = redis::Client::open(config.redis_url.clone())
        .map_err(|error| format!("invalid Redis URL: {error}"))?;
    let mut connection = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|error| format!("cannot connect to Redis: {error}"))?;
    let _: () = redis::cmd("SELECT")
        .arg(config.redis_db)
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("cannot select Redis database: {error}"))?;
    Ok(connection)
}
