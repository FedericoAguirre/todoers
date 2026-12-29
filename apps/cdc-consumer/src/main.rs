use std::time::Duration;

use cdc_consumer::{Config, Consumer, SqliteHandler, SqliteStore, SystemClock};
use tokio::sync::watch;

/// SIGINT/SIGTERM trigger; the spawned task flips the watch channel so a
/// blocking read is cancelled and the current batch always finishes.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            eprintln!("failed to listen for SIGINT: {error}");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                eprintln!("failed to listen for SIGTERM: {error}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[tokio::main]
async fn main() {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("cdc-consumer configuration error: {error}");
            std::process::exit(2);
        }
    };

    let store = match SqliteStore::open(&config.sqlite_path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("cdc-consumer failed to open SQLite store: {error}");
            std::process::exit(1);
        }
    };

    let mut consumer = match Consumer::connect(config).await {
        Ok(consumer) => consumer,
        Err(error) => {
            eprintln!("cdc-consumer failed to start: {error}");
            std::process::exit(1);
        }
    };

    let config = consumer.config().clone();
    println!(
        "cdc-consumer starting stream={} group={} consumer={} start_id={} batch_size={} block_ms={} redis_db={} sqlite_path={} checkpoint_secs={} batch_max={}",
        config.stream_key,
        cdc_consumer::config::CONSUMER_GROUP,
        config.consumer_name,
        config.start_id,
        config.batch_size,
        config.block_ms,
        config.redis_db,
        config.sqlite_path.display(),
        config.checkpoint_secs,
        config.batch_max,
    );

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = shutdown_tx.send(true);
    });

    let mut handler = SqliteHandler::new(
        store,
        Duration::from_secs(config.checkpoint_secs as u64),
        config.batch_max,
        SystemClock,
    );
    match consumer.run(&mut handler, shutdown_rx).await {
        Ok(counters) => {
            println!(
                "cdc-consumer stopped processed={} malformed={} failed={}",
                counters.processed, counters.malformed, counters.failed
            );
        }
        Err(error) => {
            eprintln!("cdc-consumer fatal: {error}");
            std::process::exit(1);
        }
    }
}
