use async_trait::async_trait;
use redis::aio::MultiplexedConnection;

use super::traits::CategoryRepository;
use crate::models::category::Category;

const CATEGORY_SET: &str = "category:list";

/// Redis-backed category catalog. The only place the category set is read or written.
#[derive(Clone)]
pub struct RedisCategoryRepository {
    connection: MultiplexedConnection,
}

impl RedisCategoryRepository {
    pub fn new(connection: MultiplexedConnection) -> Self {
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
        let needle = match Category::new(name) {
            Ok(category) => category.key(),
            Err(_) => return false,
        };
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
