/// A reusable category name in the shared catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category(pub String);

impl Category {
    pub const DEFAULTS: [&'static str; 4] = ["Shopping", "Home", "Personal", "Work"];

    /// Names must be non-empty after trimming whitespace.
    pub fn new(name: &str) -> Result<Self, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("category name must not be blank".to_string());
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Case-insensitive comparison key for duplicate detection.
    pub fn key(&self) -> String {
        self.0.to_lowercase()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_names_are_rejected() {
        assert!(Category::new("   ").is_err());
    }

    #[test]
    fn case_variants_share_a_key() {
        assert_eq!(
            Category::new("Shopping").unwrap().key(),
            Category::new("shopping").unwrap().key()
        );
    }
}
