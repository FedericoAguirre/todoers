/// Runtime configuration. Development and deployment differ only by environment.
#[derive(Clone, Debug)]
pub struct Config {
    pub redis_url: String,
    pub redis_db: i64,
}

impl Config {
    pub fn from_env() -> Self {
        let redis_url =
            std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());
        let redis_db = std::env::var("REDIS_DB")
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0);
        Self {
            redis_url,
            redis_db,
        }
    }
}
