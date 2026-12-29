use async_trait::async_trait;
use redis::aio::ConnectionManager;

use super::traits::CategoryRepository;
use crate::models::category::Category;

const CATEGORY_SET: &str = "category:list";

/// Redis-backed category catalog. The only place the category set is read or written.
#[derive(Clone)]
pub struct RedisCategoryRepository {
    connection: ConnectionManager,
}

impl RedisCategoryRepository {
    pub fn new(connection: ConnectionManager) -> Self {
        Self { connection }
    }

    /// Seed the four default categories on first initialization.
    pub async fn seed_defaults(&self) -> Result<(), String> {
        for name in Category::DEFAULTS {
            match self.add(name).await {
                Ok(()) => {}
                Err(error) if error == "duplicate category" => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

#[async_trait]
impl CategoryRepository for RedisCategoryRepository {
    async fn list(&self) -> Vec<String> {
        let mut connection = self.connection.clone();
        let mut names: Vec<String> = redis::cmd("SMEMBERS")
            .arg(CATEGORY_SET)
            .query_async(&mut connection)
            .await
            .unwrap_or_default();
        names.sort();
        names
    }

    async fn contains(&self, name: &str) -> bool {
        let category = match Category::new(name) {
            Ok(category) => category,
            Err(_) => return false,
        };
        // O(1) exact check first (015-08): dropdown values and most queries
        // use the stored spelling, so one SISMEMBER answers them directly.
        let mut connection = self.connection.clone();
        let exact: bool = redis::cmd("SISMEMBER")
            .arg(CATEGORY_SET)
            .arg(category.as_str())
            .query_async(&mut connection)
            .await
            .unwrap_or(false);
        if exact {
            return true;
        }
        // The catalog is case-insensitive and members keep their original
        // spelling, so a miss falls back to the case-insensitive scan to
        // keep exactly the same answers as before.
        let needle = category.key();
        self.list()
            .await
            .iter()
            .any(|existing| Category::new(existing).map(|item| item.key()) == Ok(needle.clone()))
    }

    async fn add(&self, name: &str) -> Result<(), String> {
        let category = Category::new(name)?;
        if self.contains(&category.0).await {
            return Err("duplicate category".to_string());
        }
        let mut connection = self.connection.clone();
        redis::cmd("SADD")
            .arg(CATEGORY_SET)
            .arg(category.as_str())
            .query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to add category: {error}"))
    }

    async fn remove(&self, name: &str) -> Result<(), String> {
        let needle = match Category::new(name) {
            Ok(category) => category.key(),
            Err(_) => return Err("category not found".to_string()),
        };
        // The catalog is case-insensitive, so remove the canonical stored spelling.
        let stored = self
            .list()
            .await
            .into_iter()
            .find(|existing| Category::new(existing).map(|item| item.key()) == Ok(needle.clone()))
            .ok_or_else(|| "category not found".to_string())?;
        let mut connection = self.connection.clone();
        redis::cmd("SREM")
            .arg(CATEGORY_SET)
            .arg(stored)
            .query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to remove category: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses `REDIS_TEST_URL` (default `redis://127.0.0.1:6379`) on Database 15
    /// so the development data in Database 1 is never touched. Holds the
    /// process-wide live-Redis lock until the returned guard is dropped.
    async fn live_repository() -> (
        tokio::sync::MutexGuard<'static, ()>,
        RedisCategoryRepository,
    ) {
        let guard = crate::data::live_test_support::lock_live_redis().await;
        let config = crate::config::Config {
            redis_url: std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            redis_db: 15,
        };
        let connection = crate::data::redis_client::connect(&config)
            .await
            .expect("ignored live test requires a reachable Redis");
        (guard, RedisCategoryRepository::new(connection))
    }

    /// 015-08: SISMEMBER answers the exact spelling; the case-insensitive
    /// fallback keeps variant spellings true; absent and invalid names false.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_contains_matches_stored_absent_and_invalid_names() {
        let (_guard, repository) = live_repository().await;
        let _ = repository.remove("Sismember Probe").await;
        repository.add("Sismember Probe").await.unwrap();

        assert!(repository.contains("Sismember Probe").await);
        assert!(repository.contains("sismember probe").await);
        assert!(repository.contains("  Sismember Probe  ").await);
        assert!(!repository.contains("Absent Category").await);
        assert!(!repository.contains("   ").await);

        repository.remove("Sismember Probe").await.unwrap();
        assert!(!repository.contains("Sismember Probe").await);
    }
}
