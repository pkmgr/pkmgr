use anyhow::Result;
use jiff::Timestamp;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::cache::{CacheConfig, CacheEntry, CacheStats, CacheType};
use crate::ui::output::Output;

pub struct CacheManager {
    pub config: CacheConfig,
    pub output: Output,
    pub index: HashMap<String, CacheEntry>,
}

impl CacheManager {
    pub fn new(output: Output) -> Result<Self> {
        let config = CacheConfig::load()?;
        let mut manager = Self {
            config,
            output,
            index: HashMap::new(),
        };
        manager.load_index()?;
        Ok(manager)
    }

    /// Load cache index from disk
    fn load_index(&mut self) -> Result<()> {
        let index_path = self.config.base_dir.join("cache_index.json");

        if index_path.exists() {
            let content = fs::read_to_string(&index_path)?;
            self.index = serde_json::from_str(&content).unwrap_or_else(|_| HashMap::new());
        }

        // Scan cache directories to update index
        self.scan_cache_directories()?;

        Ok(())
    }

    /// Save cache index to disk
    fn save_index(&self) -> Result<()> {
        let index_path = self.config.base_dir.join("cache_index.json");
        let content = serde_json::to_string_pretty(&self.index)?;
        fs::write(index_path, content)?;
        Ok(())
    }

    /// Scan cache directories and update index
    fn scan_cache_directories(&mut self) -> Result<()> {
        for cache_type in &[
            CacheType::PackageMetadata,
            CacheType::PackageDownload,
            CacheType::RepositoryIndex,
            CacheType::BinaryDownload,
            CacheType::IsoDownload,
            CacheType::LanguageVersion,
            CacheType::BuildArtifact,
            CacheType::Temporary,
        ] {
            let cache_dir = self.config.get_cache_dir(cache_type);
            if cache_dir.exists() {
                self.scan_directory(&cache_dir, cache_type.clone())?;
            }
        }
        Ok(())
    }

    /// Scan a specific directory
    fn scan_directory(&mut self, dir: &Path, cache_type: CacheType) -> Result<()> {
        for entry in WalkDir::new(dir)
            .min_depth(1)
            .max_depth(3)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() {
                let path = entry.path();
                let key = path
                    .strip_prefix(&self.config.base_dir)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string();

                if let std::collections::hash_map::Entry::Vacant(index_entry) =
                    self.index.entry(key)
                {
                    let key = index_entry.key().clone();
                    let metadata = entry.metadata()?;
                    let size = metadata.len();

                    let created = metadata
                        .created()
                        .map(|t| Timestamp::try_from(t).unwrap_or_else(|_| Timestamp::now()))
                        .unwrap_or_else(|_| Timestamp::now());

                    let cache_entry = CacheEntry {
                        key: key.clone(),
                        path: path.to_path_buf(),
                        size,
                        created,
                        last_accessed: created,
                        access_count: 0,
                        cache_type: cache_type.clone(),
                        ttl_seconds: cache_type.default_ttl(),
                    };

                    index_entry.insert(cache_entry);
                }
            }
        }
        Ok(())
    }

    /// Get cache statistics
    pub fn get_stats(&self) -> Result<CacheStats> {
        let mut stats = CacheStats::default();
        let mut type_stats: HashMap<CacheType, (u64, usize)> = HashMap::new();

        for entry in self.index.values() {
            stats.total_size += entry.size;
            stats.total_entries += 1;

            if entry.is_expired() {
                stats.expired_entries += 1;
            }

            if entry.is_stale(self.config.stale_days) {
                stats.stale_entries += 1;
            }

            let type_stat = type_stats.entry(entry.cache_type.clone()).or_default();
            type_stat.0 += entry.size;
            type_stat.1 += 1;
        }

        // Convert type stats to vector
        stats.by_type = type_stats
            .into_iter()
            .map(|(k, (size, count))| (k, size, count))
            .collect();

        // Sort by size descending
        stats
            .by_type
            .sort_by_key(|entry| std::cmp::Reverse(entry.1));

        // Get disk free space
        #[cfg(unix)]
        {
            if let Ok(stat) = fs2::statvfs(&self.config.base_dir) {
                stats.disk_free = stat.available_space();
            }
        }

        // Calculate cache usage percentage
        if self.config.max_size > 0 {
            stats.cache_usage_percent =
                (stats.total_size as f32 / self.config.max_size as f32) * 100.0;
        }

        Ok(stats)
    }

    /// List cache contents
    pub fn list(&self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.cache.contents",
        ));

        let stats = self.get_stats()?;

        // Show summary
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.total.size.entries",
            &[
                (
                    "value0",
                    &self.output.format_size(stats.total_size).to_string(),
                ),
                (
                    "value1",
                    &self
                        .output
                        .format_count(stats.total_entries as u64)
                        .to_string(),
                ),
            ],
        ));

        if stats.expired_entries > 0 {
            self.output.warn(&crate::common::i18n::text_with(
                "domain.caches.manager.expired.entries.can.be.cleaned",
                &[(
                    "value0",
                    &self
                        .output
                        .format_count(stats.expired_entries as u64)
                        .to_string(),
                )],
            ));
        }

        if stats.stale_entries > 0 {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.manager.stale.entries.not.accessed.in",
                &[
                    (
                        "value0",
                        &self
                            .output
                            .format_count(stats.stale_entries as u64)
                            .to_string(),
                    ),
                    (
                        "value1",
                        &self
                            .output
                            .format_quantity(self.config.stale_days as u64, "format.days_other")
                            .to_string(),
                    ),
                ],
            ));
        }

        // Show by type
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.cache.by.type",
        ));
        for (cache_type, size, count) in &stats.by_type {
            if *count > 0 {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.manager.items_label",
                    &[
                        ("value0", self.get_type_emoji(cache_type)),
                        ("value1", cache_type.display_name()),
                        ("value2", &self.output.format_size(*size).to_string()),
                        (
                            "value3",
                            &self.output.format_count(*count as u64).to_string(),
                        ),
                    ],
                ));
            }
        }

        // Show disk usage
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.disk.usage",
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.cache.limit",
            &[(
                "value0",
                &self.output.format_size(self.config.max_size).to_string(),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.cache.usage.1",
            &[("value0", &format!("{:.1}", stats.cache_usage_percent))],
        ));

        if stats.disk_free > 0 {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.manager.disk.free",
                &[(
                    "value0",
                    &self.output.format_size(stats.disk_free).to_string(),
                )],
            ));
        }

        // Show largest files
        self.show_largest_files(10)?;

        Ok(())
    }

    /// Show information about cache
    pub fn info(&self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.cache.information",
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.cache.directory",
            &[("value0", &format!("{}", self.config.base_dir.display()))],
        ));

        self.output.info(&crate::common::i18n::text(
            "domain.caches.manager.configuration",
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.max.size",
            &[(
                "value0",
                &self.output.format_size(self.config.max_size).to_string(),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.cleanup.threshold.0",
            &[(
                "value0",
                &format!("{:.0}", self.config.cleanup_threshold * 100.0),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.min.free.space",
            &[(
                "value0",
                &self
                    .output
                    .format_size(self.config.min_free_space)
                    .to_string(),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.auto.cleanup",
            &[(
                "value0",
                if self.config.auto_cleanup {
                    "enabled"
                } else {
                    "disabled"
                },
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.manager.stale.after",
            &[(
                "value0",
                &self
                    .output
                    .format_quantity(self.config.stale_days as u64, "format.days_other")
                    .to_string(),
            )],
        ));

        // Show TTL settings
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.cache.ttl.settings",
        ));
        for cache_type in &[
            CacheType::PackageMetadata,
            CacheType::RepositoryIndex,
            CacheType::PackageDownload,
            CacheType::BinaryDownload,
            CacheType::IsoDownload,
            CacheType::LanguageVersion,
            CacheType::BuildArtifact,
            CacheType::Temporary,
        ] {
            let ttl = cache_type
                .default_ttl()
                .map(|seconds| {
                    self.output
                        .format_duration(std::time::Duration::from_secs(seconds.max(0) as u64))
                })
                .unwrap_or_else(|| "Never expires".to_string());

            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.manager.ttl_item",
                &[("cache_type", cache_type.display_name()), ("ttl", &ttl)],
            ));
        }

        // Show cleanup priority
        self.output.section(&crate::common::i18n::text(
            "domain.caches.manager.cleanup.priority",
        ));
        self.output.info(&crate::common::i18n::text(
            "domain.caches.manager.items.are.cleaned.in.this.order.when",
        ));

        let mut types: Vec<_> = vec![
            CacheType::Temporary,
            CacheType::BuildArtifact,
            CacheType::RepositoryIndex,
            CacheType::PackageMetadata,
            CacheType::PackageDownload,
            CacheType::BinaryDownload,
            CacheType::LanguageVersion,
            CacheType::IsoDownload,
        ];
        types.sort_by_key(|t| std::cmp::Reverse(t.cleanup_priority()));

        for (i, cache_type) in types.iter().enumerate() {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.manager.cleanup_priority_item",
                &[
                    ("priority", &(i + 1).to_string()),
                    ("cache_type", cache_type.display_name()),
                ],
            ));
        }

        Ok(())
    }

    /// Refresh cache metadata
    pub fn refresh(&mut self) -> Result<()> {
        let output = self.output.clone();
        let stats = output.with_spinner_sync(
            &crate::common::i18n::text("domain.caches.manager.refreshing.cache.metadata"),
            || {
                self.index.clear();
                self.scan_cache_directories()?;
                self.save_index()?;
                self.get_stats()
            },
        )?;
        self.output.success(&crate::common::i18n::text_with(
            "domain.caches.manager.cache.refreshed.entries",
            &[
                (
                    "value0",
                    &self
                        .output
                        .format_count(stats.total_entries as u64)
                        .to_string(),
                ),
                (
                    "value1",
                    &self.output.format_size(stats.total_size).to_string(),
                ),
            ],
        ));

        Ok(())
    }

    /// Add entry to cache
    pub async fn add_entry(
        &mut self,
        key: String,
        path: PathBuf,
        cache_type: CacheType,
    ) -> Result<()> {
        let metadata = fs::metadata(&path)?;
        let size = metadata.len();

        let entry = CacheEntry {
            key: key.clone(),
            path,
            size,
            created: Timestamp::now(),
            last_accessed: Timestamp::now(),
            access_count: 1,
            cache_type: cache_type.clone(),
            ttl_seconds: cache_type.default_ttl(),
        };

        self.index.insert(key, entry);
        self.save_index()?;

        // Check if auto-cleanup needed
        if self.config.auto_cleanup {
            let stats = self.get_stats()?;
            if stats.needs_cleanup(&self.config) {
                let required_bytes = stats.total_size.saturating_sub(self.config.max_size);
                let mut cleaner = super::cleaner::CacheCleaner::new(self.output.clone(), false)?;
                if !cleaner.clean_to_free(required_bytes).await? {
                    self.output.warn(&crate::common::i18n::text(
                        "domain.caches.manager.automatic.cache.cleanup.could.not.fr",
                    ));
                }
            }
        }

        Ok(())
    }

    /// Get entry from cache
    pub fn get_entry(&mut self, key: &str) -> Option<&mut CacheEntry> {
        if let Some(entry) = self.index.get_mut(key) {
            entry.touch();
            let _ = self.save_index();
            self.index.get_mut(key)
        } else {
            None
        }
    }

    /// Remove entry from cache
    pub fn remove_entry(&mut self, key: &str) -> Result<bool> {
        if let Some(entry) = self.index.remove(key) {
            if entry.path.exists() {
                fs::remove_file(&entry.path)?;
            }
            self.save_index()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Show largest files in cache
    fn show_largest_files(&self, limit: usize) -> Result<()> {
        let mut entries: Vec<_> = self.index.values().collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.size));

        if !entries.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.caches.manager.largest.cache.files",
            ));
            for (i, entry) in entries.iter().take(limit).enumerate() {
                let age = Timestamp::now() - entry.last_accessed;
                let age_seconds = age.as_secs().max(0) as u64;
                let age_str = if age_seconds >= 60 {
                    format!(
                        "{} ago",
                        self.output
                            .format_duration(std::time::Duration::from_secs(age_seconds))
                    )
                } else {
                    "recently".to_string()
                };

                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.manager.accessed",
                    &[
                        ("value0", &format!("{}", i + 1)),
                        ("value1", &self.output.format_size(entry.size).to_string()),
                        (
                            "value2",
                            entry
                                .path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("unknown"),
                        ),
                        ("value3", &age_str.to_string()),
                    ],
                ));
            }
        }

        Ok(())
    }

    /// Get emoji for cache type
    fn get_type_emoji(&self, cache_type: &CacheType) -> &'static str {
        match cache_type {
            CacheType::PackageMetadata => "📋",
            CacheType::PackageDownload => "📦",
            CacheType::RepositoryIndex => "📚",
            CacheType::BinaryDownload => "⚙️",
            CacheType::IsoDownload => "💿",
            CacheType::LanguageVersion => "🔤",
            CacheType::BuildArtifact => "🏗️",
            CacheType::Temporary => "⏱️",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CacheManager;
    use crate::cache::{CacheConfig, CacheEntry, CacheType};
    use crate::ui::output::Output;
    use jiff::Timestamp;
    use std::fs;
    use std::path::PathBuf;

    fn new_manager(base_dir: PathBuf) -> CacheManager {
        CacheManager {
            config: CacheConfig {
                base_dir,
                max_size: 1024,
                cleanup_threshold: 0.8,
                min_free_space: 0,
                auto_cleanup: false,
                stale_days: 30,
            },
            output: Output::new("never".to_string(), false),
            index: Default::default(),
        }
    }

    fn entry(path: PathBuf, cache_type: CacheType, size: u64) -> CacheEntry {
        let now = Timestamp::now();
        CacheEntry {
            key: path.to_string_lossy().into_owned(),
            path,
            size,
            created: now,
            last_accessed: now,
            access_count: 0,
            ttl_seconds: cache_type.default_ttl(),
            cache_type,
        }
    }

    #[test]
    fn scan_adds_nested_files_and_preserves_existing_entries() {
        let temp = crate::test_support::tempdir();
        let mut manager = new_manager(temp.path().to_path_buf());
        let cache_dir = manager.config.get_cache_dir(&CacheType::PackageDownload);
        fs::create_dir_all(cache_dir.join("nested")).expect("create cache directories");
        fs::write(cache_dir.join("nested/package.pkg"), b"package").expect("write cache file");
        manager.index.insert(
            "custom-key".to_string(),
            entry(PathBuf::from("custom"), CacheType::IsoDownload, 9),
        );

        manager.scan_cache_directories().expect("scan cache");

        assert_eq!(manager.index.len(), 2);
        assert_eq!(manager.index["custom-key"].size, 9);
        let scanned = manager
            .index
            .values()
            .find(|entry| entry.path.ends_with("package.pkg"))
            .expect("scanned file entry");
        assert_eq!(scanned.size, 7);
        assert_eq!(scanned.cache_type, CacheType::PackageDownload);
    }

    #[test]
    fn stats_aggregate_sizes_types_expiration_staleness_and_usage() {
        let temp = crate::test_support::tempdir();
        let mut manager = new_manager(temp.path().to_path_buf());
        let mut expired = entry(PathBuf::from("expired"), CacheType::Temporary, 400);
        expired.ttl_seconds = Some(-1);
        let mut stale = entry(PathBuf::from("stale"), CacheType::IsoDownload, 200);
        stale.last_accessed = Timestamp::now() - jiff::SignedDuration::from_hours(24 * 31);
        manager.index.insert(expired.key.clone(), expired);
        manager.index.insert(stale.key.clone(), stale);

        let stats = manager.get_stats().expect("cache stats");

        assert_eq!(stats.total_entries, 2);
        assert_eq!(stats.total_size, 600);
        assert_eq!(stats.expired_entries, 1);
        assert_eq!(stats.stale_entries, 1);
        assert_eq!(stats.cache_usage_percent, 600.0 / 1024.0 * 100.0);
        assert_eq!(stats.by_type[0].1, 400);
    }

    #[tokio::test]
    async fn add_get_remove_and_reload_persist_cache_entries() {
        let temp = crate::test_support::tempdir();
        let mut manager = new_manager(temp.path().to_path_buf());
        let file = temp.path().join("payload");
        fs::write(&file, b"data").expect("write payload");

        manager
            .add_entry(
                "payload-key".to_string(),
                file.clone(),
                CacheType::BinaryDownload,
            )
            .await
            .expect("add entry");
        assert_eq!(manager.index["payload-key"].size, 4);
        let accessed = manager.get_entry("payload-key").expect("get entry");
        assert_eq!(accessed.access_count, 2);

        let mut reloaded = new_manager(temp.path().to_path_buf());
        reloaded.load_index().expect("reload index");
        assert_eq!(reloaded.index["payload-key"].access_count, 2);
        assert!(reloaded.remove_entry("payload-key").expect("remove entry"));
        assert!(!file.exists());
        assert!(
            !reloaded
                .remove_entry("payload-key")
                .expect("remove missing entry")
        );
    }

    #[test]
    fn load_index_recovers_from_invalid_json_and_refresh_rebuilds_index() {
        let temp = crate::test_support::tempdir();
        let mut manager = new_manager(temp.path().to_path_buf());
        fs::create_dir_all(&manager.config.base_dir).expect("create cache directory");
        fs::write(
            manager.config.base_dir.join("cache_index.json"),
            "invalid json",
        )
        .expect("write invalid index");
        let cache_file = manager
            .config
            .get_cache_dir(&CacheType::RepositoryIndex)
            .join("index");
        fs::create_dir_all(cache_file.parent().expect("parent directory"))
            .expect("create repository cache");
        fs::write(&cache_file, b"index").expect("write repository index");

        manager
            .load_index()
            .expect("load invalid index with scan recovery");
        assert_eq!(manager.index.len(), 1);
        manager.index.clear();
        manager.refresh().expect("refresh cache");
        assert_eq!(manager.index.len(), 1);
        let saved = fs::read_to_string(manager.config.base_dir.join("cache_index.json"))
            .expect("read refreshed index");
        assert!(saved.contains("index"));
    }

    #[test]
    fn removal_saves_index_when_file_is_already_absent() {
        let temp = crate::test_support::tempdir();
        let mut manager = new_manager(temp.path().to_path_buf());
        manager.index.insert(
            "missing".to_string(),
            entry(temp.path().join("missing"), CacheType::Temporary, 12),
        );

        assert!(
            manager
                .remove_entry("missing")
                .expect("remove missing file entry")
        );
        assert!(!manager.index.contains_key("missing"));
        assert!(manager.config.base_dir.join("cache_index.json").exists());
    }
}
