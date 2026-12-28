use anyhow::Result;
use std::fs;
use std::path::Path;

use crate::cache::manager::CacheManager;
use crate::cache::{CacheConfig, CacheEntry, CacheType};
use crate::ui::output::Output;
use crate::ui::prompt::Prompt;

pub struct CacheCleaner {
    pub manager: CacheManager,
    pub config: CacheConfig,
    pub output: Output,
    pub prompt: Prompt,
    pub dry_run: bool,
}

impl CacheCleaner {
    pub fn new(output: Output, dry_run: bool) -> Result<Self> {
        let config = CacheConfig::load()?;
        let manager = CacheManager::new(output.clone())?;
        let prompt = output.prompt();

        Ok(Self {
            manager,
            config,
            output,
            prompt,
            dry_run,
        })
    }

    /// Clean all caches
    pub async fn clean_all(&mut self, force: bool) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.cleaner.cache.cleanup",
        ));

        let stats = self.manager.get_stats()?;

        if stats.total_entries == 0 {
            self.output.success(&crate::common::i18n::text(
                "domain.caches.cleaner.cache.is.already.empty",
            ));
            return Ok(());
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.cleaner.current.cache.size.entries",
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

        let estimated_cleanup = stats.estimated_cleanup_size();
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.cleaner.estimated.cleanup",
            &[(
                "value0",
                &self.output.format_size(estimated_cleanup).to_string(),
            )],
        ));

        if !force
            && !self.dry_run
            && !self.prompt.confirm(&crate::common::i18n::text(
                "domain.caches.cleaner.clean.all.cache.entries",
            ))?
        {
            self.output.info(&crate::common::i18n::text(
                "domain.caches.cleaner.cleanup.cancelled",
            ));
            return Ok(());
        }

        // Clean by priority
        let mut total_cleaned = 0u64;
        let mut entries_cleaned = 0usize;

        // Group entries by type
        let mut by_type: Vec<(CacheType, Vec<CacheEntry>)> = Vec::new();
        for cache_type in &[
            CacheType::Temporary,
            CacheType::BuildArtifact,
            CacheType::RepositoryIndex,
            CacheType::PackageMetadata,
            CacheType::PackageDownload,
            CacheType::BinaryDownload,
            CacheType::LanguageVersion,
            CacheType::IsoDownload,
        ] {
            let entries: Vec<CacheEntry> = self
                .manager
                .index
                .values()
                .filter(|e| e.cache_type == *cache_type)
                .cloned()
                .collect();

            if !entries.is_empty() {
                by_type.push((cache_type.clone(), entries));
            }
        }

        // Sort by cleanup priority
        by_type.sort_by_key(|(t, _)| std::cmp::Reverse(t.cleanup_priority()));

        for (cache_type, entries) in by_type {
            let (cleaned_size, cleaned_count) = self.clean_type(&cache_type, entries).await?;
            total_cleaned += cleaned_size;
            entries_cleaned += cleaned_count;
        }

        if self.dry_run {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.cleaner.dry.run.would.clean.entries",
                &[
                    (
                        "value0",
                        &self.output.format_size(total_cleaned).to_string(),
                    ),
                    (
                        "value1",
                        &self.output.format_count(entries_cleaned as u64).to_string(),
                    ),
                ],
            ));
        } else {
            self.output.success(&crate::common::i18n::text_with(
                "domain.caches.cleaner.cleaned.entries",
                &[
                    (
                        "value0",
                        &self.output.format_size(total_cleaned).to_string(),
                    ),
                    (
                        "value1",
                        &self.output.format_count(entries_cleaned as u64).to_string(),
                    ),
                ],
            ));
        }

        Ok(())
    }

    /// Clean specific cache type
    pub async fn clean_type(
        &mut self,
        cache_type: &CacheType,
        entries: Vec<CacheEntry>,
    ) -> Result<(u64, usize)> {
        if entries.is_empty() {
            return Ok((0, 0));
        }

        self.output.progress(&crate::common::i18n::text_with(
            "domain.caches.cleaner.cleaning_label",
            &[("value0", cache_type.display_name())],
        ));

        let mut total_size = 0u64;
        let mut count = 0usize;

        for entry in entries {
            if self.should_clean(&entry) {
                if self.dry_run {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.caches.cleaner.would_remove_label",
                        &[("value0", &format!("{}", entry.path.display()))],
                    ));
                } else {
                    if self.remove_entry(&entry).await? {
                        total_size += entry.size;
                        count += 1;
                    }
                }
            }
        }

        Ok((total_size, count))
    }

    /// Clean expired entries only
    pub async fn clean_expired(&mut self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.cleaner.cleaning.expired.cache.entries",
        ));

        let expired: Vec<CacheEntry> = self
            .manager
            .index
            .values()
            .filter(|e| e.is_expired())
            .cloned()
            .collect();

        if expired.is_empty() {
            self.output.success(&crate::common::i18n::text(
                "domain.caches.cleaner.no.expired.entries.found",
            ));
            return Ok(());
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.cleaner.found.expired.entries",
            &[(
                "value0",
                &self.output.format_count(expired.len() as u64).to_string(),
            )],
        ));

        let mut total_size = 0u64;
        let mut count = 0usize;

        for entry in expired {
            if self.dry_run {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.cleaner.would_remove_label",
                    &[(
                        "value0",
                        entry
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown"),
                    )],
                ));
                total_size += entry.size;
                count += 1;
            } else {
                if self.remove_entry(&entry).await? {
                    total_size += entry.size;
                    count += 1;
                }
            }
        }

        if self.dry_run {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.cleaner.dry.run.would.clean.entries",
                &[
                    ("value0", &self.output.format_size(total_size).to_string()),
                    (
                        "value1",
                        &self.output.format_count(count as u64).to_string(),
                    ),
                ],
            ));
        } else {
            self.output.success(&crate::common::i18n::text_with(
                "domain.caches.cleaner.cleaned.expired.entries",
                &[
                    ("value0", &self.output.format_size(total_size).to_string()),
                    (
                        "value1",
                        &self.output.format_count(count as u64).to_string(),
                    ),
                ],
            ));
        }

        Ok(())
    }

    /// Clean stale entries (not accessed recently)
    pub async fn clean_stale(&mut self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.cleaner.cleaning.stale.cache.entries",
        ));

        let stale: Vec<CacheEntry> = self
            .manager
            .index
            .values()
            .filter(|e| e.is_stale(self.config.stale_days))
            .cloned()
            .collect();

        if stale.is_empty() {
            let stale_threshold = if self.output.format == crate::ui::output::OutputFormat::Table {
                self.output
                    .format_quantity(self.config.stale_days as u64, "format.days_other")
            } else {
                format!(
                    "{} days",
                    self.output.format_count(self.config.stale_days as u64)
                )
            };
            self.output.success(&crate::common::i18n::text_with(
                "domain.caches.cleaner.no.stale.entries.older.than",
                &[("value0", &stale_threshold.to_string())],
            ));
            return Ok(());
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.cleaner.found.stale.entries",
            &[(
                "value0",
                &self.output.format_count(stale.len() as u64).to_string(),
            )],
        ));

        let mut total_size = 0u64;
        let mut count = 0usize;

        for entry in stale {
            if self.dry_run {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.cleaner.would_remove_label",
                    &[(
                        "value0",
                        entry
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown"),
                    )],
                ));
                total_size += entry.size;
                count += 1;
            } else {
                if self.remove_entry(&entry).await? {
                    total_size += entry.size;
                    count += 1;
                }
            }
        }

        if self.dry_run {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.cleaner.dry.run.would.clean.entries",
                &[
                    ("value0", &self.output.format_size(total_size).to_string()),
                    (
                        "value1",
                        &self.output.format_count(count as u64).to_string(),
                    ),
                ],
            ));
        } else {
            self.output.success(&crate::common::i18n::text_with(
                "domain.caches.cleaner.cleaned.stale.entries",
                &[
                    ("value0", &self.output.format_size(total_size).to_string()),
                    (
                        "value1",
                        &self.output.format_count(count as u64).to_string(),
                    ),
                ],
            ));
        }

        Ok(())
    }

    /// Smart cleanup to free specific amount of space
    pub async fn clean_to_free(&mut self, required_bytes: u64) -> Result<bool> {
        self.output.progress(&crate::common::i18n::text_with(
            "domain.caches.cleaner.freeing.up",
            &[(
                "value0",
                &self.output.format_size(required_bytes).to_string(),
            )],
        ));

        let mut freed = 0u64;
        let mut cleaned_count = 0usize;

        // First, clean expired entries
        let expired: Vec<CacheEntry> = self
            .manager
            .index
            .values()
            .filter(|e| e.is_expired())
            .cloned()
            .collect();

        for entry in expired {
            if freed >= required_bytes {
                break;
            }
            if self.remove_entry(&entry).await? {
                freed += entry.size;
                cleaned_count += 1;
            }
        }

        // If not enough, clean temporary files
        if freed < required_bytes {
            let temp: Vec<CacheEntry> = self
                .manager
                .index
                .values()
                .filter(|e| e.cache_type == CacheType::Temporary)
                .cloned()
                .collect();

            for entry in temp {
                if freed >= required_bytes {
                    break;
                }
                if self.remove_entry(&entry).await? {
                    freed += entry.size;
                    cleaned_count += 1;
                }
            }
        }

        // If still not enough, clean stale entries
        if freed < required_bytes {
            let mut stale: Vec<CacheEntry> = self
                .manager
                .index
                .values()
                .filter(|e| e.is_stale(self.config.stale_days))
                .cloned()
                .collect();

            // Sort by last accessed (oldest first)
            stale.sort_by_key(|e| e.last_accessed);

            for entry in stale {
                if freed >= required_bytes {
                    break;
                }
                if self.remove_entry(&entry).await? {
                    freed += entry.size;
                    cleaned_count += 1;
                }
            }
        }

        // If still not enough, clean by priority
        if freed < required_bytes {
            let mut all_entries: Vec<CacheEntry> = self.manager.index.values().cloned().collect();

            // Sort by cleanup priority and age
            all_entries.sort_by(|a, b| {
                let priority_cmp = b
                    .cache_type
                    .cleanup_priority()
                    .cmp(&a.cache_type.cleanup_priority());
                if priority_cmp == std::cmp::Ordering::Equal {
                    a.last_accessed.cmp(&b.last_accessed)
                } else {
                    priority_cmp
                }
            });

            for entry in all_entries {
                if freed >= required_bytes {
                    break;
                }

                // Skip ISOs and language versions unless desperate
                if entry.cache_type == CacheType::IsoDownload
                    || entry.cache_type == CacheType::LanguageVersion
                {
                    continue;
                }

                if self.remove_entry(&entry).await? {
                    freed += entry.size;
                    cleaned_count += 1;
                }
            }
        }

        if freed >= required_bytes {
            self.output.success(&crate::common::i18n::text_with(
                "domain.caches.cleaner.freed.by.cleaning.entries",
                &[
                    ("value0", &self.output.format_size(freed).to_string()),
                    (
                        "value1",
                        &self.output.format_count(cleaned_count as u64).to_string(),
                    ),
                ],
            ));
            Ok(true)
        } else {
            self.output.warn(&crate::common::i18n::text_with(
                "domain.caches.cleaner.could.only.free.of.requested",
                &[
                    ("value0", &self.output.format_size(freed).to_string()),
                    (
                        "value1",
                        &self.output.format_size(required_bytes).to_string(),
                    ),
                ],
            ));
            Ok(false)
        }
    }

    /// Determine if an entry should be cleaned
    fn should_clean(&self, entry: &CacheEntry) -> bool {
        // Always clean expired entries
        if entry.is_expired() {
            return true;
        }

        // Clean based on type priority
        match entry.cache_type {
            CacheType::Temporary => true, // Always clean temp files
            CacheType::BuildArtifact => entry.is_stale(7), // Clean if > 7 days
            CacheType::RepositoryIndex => entry.is_expired(), // Only if expired
            CacheType::PackageMetadata => entry.is_stale(30), // Clean if > 30 days
            CacheType::PackageDownload => entry.is_stale(90), // Clean if > 90 days
            CacheType::BinaryDownload => entry.is_stale(90),
            CacheType::LanguageVersion => false, // Never auto-clean
            CacheType::IsoDownload => false,     // Never auto-clean
        }
    }

    /// Remove a cache entry
    async fn remove_entry(&mut self, entry: &CacheEntry) -> Result<bool> {
        if entry.path.exists() {
            // Remove file or directory
            if entry.path.is_dir() {
                fs::remove_dir_all(&entry.path)?;
            } else {
                fs::remove_file(&entry.path)?;
            }

            // Remove from index
            self.manager.remove_entry(&entry.key)?;

            return Ok(true);
        }

        // Entry doesn't exist on disk, just remove from index
        self.manager.remove_entry(&entry.key)?;
        Ok(false)
    }

    /// Clean orphaned files (exist on disk but not in index)
    pub async fn clean_orphaned(&mut self) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.cleaner.cleaning.orphaned.files",
        ));

        let mut orphaned_size = 0u64;
        let mut orphaned_count = 0usize;

        // Scan cache directories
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
                orphaned_size += self
                    .clean_orphaned_in_dir(&cache_dir, &mut orphaned_count)
                    .await?;
            }
        }

        if orphaned_count > 0 {
            if self.dry_run {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.cleaner.dry.run.would.clean.orphaned.files",
                    &[
                        (
                            "value0",
                            &self.output.format_count(orphaned_count as u64).to_string(),
                        ),
                        (
                            "value1",
                            &self.output.format_size(orphaned_size).to_string(),
                        ),
                    ],
                ));
            } else {
                self.output.success(&crate::common::i18n::text_with(
                    "domain.caches.cleaner.cleaned.orphaned.files",
                    &[
                        (
                            "value0",
                            &self.output.format_count(orphaned_count as u64).to_string(),
                        ),
                        (
                            "value1",
                            &self.output.format_size(orphaned_size).to_string(),
                        ),
                    ],
                ));
            }
        } else {
            self.output.success(&crate::common::i18n::text(
                "domain.caches.cleaner.no.orphaned.files.found",
            ));
        }

        Ok(())
    }

    /// Clean orphaned files in a directory
    async fn clean_orphaned_in_dir(&self, dir: &Path, count: &mut usize) -> Result<u64> {
        let mut total_size = 0u64;

        for entry in walkdir::WalkDir::new(dir)
            .min_depth(1)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            let relative = path.strip_prefix(&self.config.base_dir).unwrap_or(path);
            let key = relative.to_string_lossy().to_string();

            // Check if in index
            if !self.manager.index.contains_key(&key)
                && let Ok(metadata) = entry.metadata()
            {
                let size = metadata.len();

                if self.dry_run {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.caches.cleaner.would.remove.orphaned",
                        &[("value0", &format!("{}", path.display()))],
                    ));
                } else {
                    if path.is_dir() {
                        fs::remove_dir_all(path)?;
                    } else {
                        fs::remove_file(path)?;
                    }
                }

                total_size += size;
                *count += 1;
            }
        }

        Ok(total_size)
    }
}

#[cfg(test)]
mod tests {
    use super::CacheCleaner;
    use crate::cache::manager::CacheManager;
    use crate::cache::{CacheConfig, CacheEntry, CacheType};
    use crate::ui::output::Output;
    use crate::ui::prompt::Prompt;
    use jiff::{SignedDuration, Timestamp};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use tempfile::tempdir;

    fn cache_cleaner(root: &Path, dry_run: bool) -> CacheCleaner {
        std::fs::create_dir_all(root).expect("create cache root");
        let output = Output::new("never".to_string(), false);
        let config = CacheConfig {
            base_dir: root.to_path_buf(),
            ..CacheConfig::default()
        };
        let manager = CacheManager {
            config: config.clone(),
            output: output.clone(),
            index: HashMap::new(),
        };

        CacheCleaner {
            manager,
            config,
            output,
            prompt: Prompt::new(false),
            dry_run,
        }
    }

    fn cache_entry(
        key: &str,
        path: PathBuf,
        cache_type: CacheType,
        age_days: i64,
        ttl_seconds: Option<i64>,
        size: u64,
    ) -> CacheEntry {
        let timestamp = Timestamp::now() - SignedDuration::from_hours(age_days * 24);
        CacheEntry {
            key: key.to_string(),
            path,
            size,
            created: timestamp,
            last_accessed: timestamp,
            access_count: 0,
            cache_type,
            ttl_seconds,
        }
    }

    #[test]
    fn should_clean_respects_expiration_and_per_type_age_rules() {
        let temp = tempdir().expect("temporary directory");
        let cleaner = cache_cleaner(temp.path(), true);
        let fresh_path = temp.path().join("fresh");
        let stale_path = temp.path().join("stale");

        for cache_type in [
            CacheType::PackageMetadata,
            CacheType::PackageDownload,
            CacheType::RepositoryIndex,
            CacheType::BinaryDownload,
            CacheType::BuildArtifact,
            CacheType::LanguageVersion,
            CacheType::IsoDownload,
        ] {
            let entry = cache_entry("fresh", fresh_path.clone(), cache_type.clone(), 0, None, 1);
            assert!(!cleaner.should_clean(&entry), "fresh {cache_type:?}");
        }

        let temporary = cache_entry(
            "temporary",
            fresh_path.clone(),
            CacheType::Temporary,
            0,
            None,
            1,
        );
        assert!(cleaner.should_clean(&temporary));

        for (cache_type, age_days, expected) in [
            (CacheType::BuildArtifact, 8, true),
            (CacheType::PackageMetadata, 31, true),
            (CacheType::PackageDownload, 91, true),
            (CacheType::BinaryDownload, 91, true),
            (CacheType::IsoDownload, 91, false),
            (CacheType::LanguageVersion, 91, false),
        ] {
            let entry = cache_entry(
                "stale",
                stale_path.clone(),
                cache_type.clone(),
                age_days,
                None,
                1,
            );
            assert_eq!(
                cleaner.should_clean(&entry),
                expected,
                "stale {cache_type:?}"
            );
        }

        let expired = cache_entry("expired", fresh_path, CacheType::IsoDownload, 1, Some(1), 1);
        assert!(
            cleaner.should_clean(&expired),
            "expiration takes precedence"
        );
    }

    #[tokio::test]
    async fn clean_type_dry_run_preserves_cache_file_and_index() {
        let temp = tempdir().expect("temporary directory");
        let mut cleaner = cache_cleaner(temp.path(), true);
        let path = temp.path().join("temporary.bin");
        std::fs::write(&path, b"cached").expect("create cache file");
        let entry = cache_entry("temporary", path.clone(), CacheType::Temporary, 0, None, 6);
        cleaner
            .manager
            .index
            .insert(entry.key.clone(), entry.clone());

        let result = cleaner.clean_type(&CacheType::Temporary, vec![entry]).await;

        assert_eq!(result.expect("dry run cleanup"), (0, 0));
        assert!(path.exists(), "dry run must preserve the file");
        assert!(cleaner.manager.index.contains_key("temporary"));
    }

    #[tokio::test]
    async fn clean_expired_removes_only_expired_files_and_index_entries() {
        let temp = tempdir().expect("temporary directory");
        let mut cleaner = cache_cleaner(temp.path(), false);
        let expired_path = temp.path().join("expired.bin");
        let live_path = temp.path().join("live.bin");
        std::fs::write(&expired_path, b"expired").expect("create expired file");
        std::fs::write(&live_path, b"live").expect("create live file");

        for entry in [
            cache_entry(
                "expired",
                expired_path.clone(),
                CacheType::PackageMetadata,
                1,
                Some(1),
                7,
            ),
            cache_entry(
                "live",
                live_path.clone(),
                CacheType::PackageMetadata,
                0,
                None,
                4,
            ),
        ] {
            cleaner.manager.index.insert(entry.key.clone(), entry);
        }

        cleaner
            .clean_expired()
            .await
            .expect("clean expired entries");

        assert!(!expired_path.exists());
        assert!(live_path.exists());
        assert!(!cleaner.manager.index.contains_key("expired"));
        assert!(cleaner.manager.index.contains_key("live"));
    }

    #[tokio::test]
    async fn clean_stale_removes_entries_older_than_configured_limit() {
        let temp = tempdir().expect("temporary directory");
        let mut cleaner = cache_cleaner(temp.path(), false);
        cleaner.config.stale_days = 30;
        let stale_path = temp.path().join("stale.bin");
        let recent_path = temp.path().join("recent.bin");
        std::fs::write(&stale_path, b"stale").expect("create stale file");
        std::fs::write(&recent_path, b"recent").expect("create recent file");

        for entry in [
            cache_entry(
                "stale",
                stale_path.clone(),
                CacheType::PackageMetadata,
                31,
                None,
                5,
            ),
            cache_entry(
                "recent",
                recent_path.clone(),
                CacheType::PackageMetadata,
                1,
                None,
                6,
            ),
        ] {
            cleaner.manager.index.insert(entry.key.clone(), entry);
        }

        cleaner.clean_stale().await.expect("clean stale entries");

        assert!(!stale_path.exists());
        assert!(recent_path.exists());
        assert!(!cleaner.manager.index.contains_key("stale"));
        assert!(cleaner.manager.index.contains_key("recent"));
    }

    #[tokio::test]
    async fn clean_to_free_does_not_remove_iso_when_other_cache_is_insufficient() {
        let temp = tempdir().expect("temporary directory");
        let mut cleaner = cache_cleaner(temp.path(), false);
        let path = temp.path().join("image.iso");
        std::fs::write(&path, b"iso").expect("create ISO cache file");
        let entry = cache_entry("iso", path.clone(), CacheType::IsoDownload, 0, None, 3);
        cleaner.manager.index.insert(entry.key.clone(), entry);

        let freed = cleaner
            .clean_to_free(4)
            .await
            .expect("attempt cache cleanup");

        assert!(!freed);
        assert!(
            path.exists(),
            "ISO downloads are protected from auto-cleanup"
        );
        assert!(cleaner.manager.index.contains_key("iso"));
    }

    #[tokio::test]
    async fn clean_orphaned_removes_only_unindexed_files_under_cache_root() {
        let temp = tempdir().expect("temporary directory");
        let mut cleaner = cache_cleaner(temp.path(), false);
        let cache_dir = cleaner.config.get_cache_dir(&CacheType::PackageMetadata);
        std::fs::create_dir_all(&cache_dir).expect("create metadata cache directory");
        let orphan = cache_dir.join("orphan.bin");
        let indexed = cache_dir.join("kept.bin");
        std::fs::write(&orphan, b"orphan").expect("create orphan");
        std::fs::write(&indexed, b"kept").expect("create indexed file");
        cleaner.manager.index.insert(
            "metadata/kept.bin".to_string(),
            cache_entry(
                "metadata/kept.bin",
                indexed.clone(),
                CacheType::PackageMetadata,
                0,
                None,
                4,
            ),
        );

        cleaner
            .clean_orphaned()
            .await
            .expect("clean orphaned files");

        assert!(!orphan.exists());
        assert!(indexed.exists());
        assert!(cleaner.manager.index.contains_key("metadata/kept.bin"));
    }
}
