use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::core::config::{Config, set_private_dir, set_private_file};

/// Repository configuration stored by pkmgr
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RepositoryConfig {
    pub repositories: HashMap<String, RepositoryEntry>,
    pub preferences: RepositoryPreferences,
    pub mirrors: HashMap<String, MirrorConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepositoryEntry {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub priority: u32,
    pub added_date: jiff::Timestamp,
    pub last_updated: Option<jiff::Timestamp>,
    pub auto_added: bool,
    pub package_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepositoryPreferences {
    pub auto_add_repos: bool,
    pub auto_update_keys: bool,
    pub verify_signatures: bool,
    pub prefer_mirrors: bool,
    pub keyserver_timeout: u64,
    pub cache_timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorConfig {
    pub original_url: String,
    pub mirror_url: String,
    pub location: String,
    pub priority: u32,
    pub enabled: bool,
}

impl Default for RepositoryPreferences {
    fn default() -> Self {
        Self {
            auto_add_repos: true,
            auto_update_keys: true,
            verify_signatures: true,
            prefer_mirrors: false,
            keyserver_timeout: 30,
            cache_timeout: 3600,
        }
    }
}

impl RepositoryConfig {
    /// Load configuration from file
    pub fn load() -> Result<Self> {
        let config_path = Self::config_path()?;

        Self::load_from_path(&config_path)
    }

    fn load_from_path(config_path: &std::path::Path) -> Result<Self> {
        if config_path.exists() {
            let content = fs::read_to_string(config_path).context(crate::common::i18n::text(
                "domain.repos.config.failed.to.read.repository.config",
            ))?;
            toml::from_str(&content).context(crate::common::i18n::text(
                "domain.repos.config.failed.to.parse.repository.config",
            ))
        } else {
            Ok(Self::default())
        }
    }

    /// Save configuration to file
    pub fn save(&self) -> Result<()> {
        Self::save_to_path(self, &Self::config_path()?)
    }

    fn save_to_path(&self, config_path: &std::path::Path) -> Result<()> {
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
            set_private_dir(parent)?;
        }

        let content = toml::to_string_pretty(self).context(crate::common::i18n::text(
            "domain.repos.config.failed.to.serialize.repository.config",
        ))?;
        fs::write(config_path, content).context(crate::common::i18n::text(
            "domain.repos.config.failed.to.write.repository.config",
        ))?;
        set_private_file(config_path)?;
        Ok(())
    }

    /// Get configuration file path
    fn config_path() -> Result<PathBuf> {
        Ok(Config::get_config_dir()?.join("repos.toml"))
    }

    /// Add a repository entry
    pub fn add_repository(&mut self, name: String, url: String, auto_added: bool) {
        let entry = RepositoryEntry {
            name: name.clone(),
            url,
            enabled: true,
            priority: 100,
            added_date: jiff::Timestamp::now(),
            last_updated: None,
            auto_added,
            package_count: None,
        };

        self.repositories.insert(name, entry);
    }

    /// Remove a repository entry
    pub fn remove_repository(&mut self, name: &str) -> bool {
        self.repositories.remove(name).is_some()
    }

    /// Get a repository entry
    pub fn get_repository(&self, name: &str) -> Option<&RepositoryEntry> {
        self.repositories.get(name)
    }

    /// Update repository metadata
    pub fn update_repository(&mut self, name: &str, package_count: usize) {
        if let Some(entry) = self.repositories.get_mut(name) {
            entry.package_count = Some(package_count);
            entry.last_updated = Some(jiff::Timestamp::now());
        }
    }

    /// Add a mirror configuration
    pub fn add_mirror(&mut self, name: String, original: String, mirror: String, location: String) {
        let config = MirrorConfig {
            original_url: original,
            mirror_url: mirror,
            location,
            priority: 100,
            enabled: true,
        };

        self.mirrors.insert(name, config);
    }

    /// Get the best mirror for a URL
    pub fn get_best_mirror(&self, url: &str) -> Option<&str> {
        if !self.preferences.prefer_mirrors {
            return None;
        }

        // Find matching mirror
        for mirror in self.mirrors.values() {
            if mirror.enabled && url.contains(&mirror.original_url) {
                return Some(&mirror.mirror_url);
            }
        }

        None
    }

    /// Check if a repository was auto-added
    pub fn is_auto_added(&self, name: &str) -> bool {
        self.repositories
            .get(name)
            .map(|e| e.auto_added)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_config_uses_the_stable_application_config_directory() {
        let expected = crate::core::config::Config::get_config_dir()
            .expect("stable config directory")
            .join("repos.toml");

        assert_eq!(
            RepositoryConfig::config_path().expect("repository config path"),
            expected
        );
    }

    #[test]
    fn repository_config_round_trips_and_defaults_for_missing_path() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("nested/repos.toml");
        assert!(
            RepositoryConfig::load_from_path(&path)
                .expect("missing config uses defaults")
                .repositories
                .is_empty()
        );

        let mut config = RepositoryConfig::default();
        config.add_repository(
            "example".to_string(),
            "https://repo.example/".to_string(),
            true,
        );
        config.update_repository("example", 12);
        config.add_mirror(
            "nearby".to_string(),
            "https://repo.example".to_string(),
            "https://mirror.example".to_string(),
            "local".to_string(),
        );
        config.preferences.prefer_mirrors = true;
        config.save_to_path(&path).expect("save config");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(path.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        let loaded = RepositoryConfig::load_from_path(&path).expect("load config");
        let entry = loaded.get_repository("example").expect("repository entry");
        assert!(entry.auto_added);
        assert_eq!(entry.package_count, Some(12));
        assert!(entry.last_updated.is_some());
        assert_eq!(
            loaded.get_best_mirror("https://repo.example/packages"),
            Some("https://mirror.example")
        );
        assert!(loaded.is_auto_added("example"));
        assert!(!loaded.is_auto_added("missing"));
    }

    #[test]
    fn repository_preferences_gate_mirrors_and_remove_is_reported() {
        let mut config = RepositoryConfig::default();
        config.add_repository(
            "manual".to_string(),
            "https://repo.example".to_string(),
            false,
        );
        config.add_mirror(
            "nearby".to_string(),
            "https://repo.example".to_string(),
            "https://mirror.example".to_string(),
            "local".to_string(),
        );
        assert_eq!(config.get_best_mirror("https://repo.example"), None);
        assert!(!config.is_auto_added("manual"));
        assert!(config.remove_repository("manual"));
        assert!(!config.remove_repository("manual"));
        assert!(config.get_repository("manual").is_none());
    }

    #[test]
    fn repository_config_reports_corrupt_files() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("repos.toml");
        fs::write(&path, "not = [valid").expect("write malformed TOML");
        assert!(RepositoryConfig::load_from_path(&path).is_err());
    }
}
