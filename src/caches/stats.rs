use jiff::{SignedDuration, Timestamp};
use std::collections::HashMap;

use crate::cache::{CacheEntry, CacheStats, CacheType};
use crate::ui::output::Output;

pub struct CacheStatistics {
    output: Output,
}

impl CacheStatistics {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Display detailed cache statistics
    pub fn display_stats(&self, stats: &CacheStats, entries: &HashMap<String, CacheEntry>) {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.stats.cache.statistics",
        ));

        // Overall stats
        self.display_overall_stats(stats);

        // Type breakdown
        self.display_type_breakdown(stats);

        // Age distribution
        self.display_age_distribution(entries);

        // Access patterns
        self.display_access_patterns(entries);

        // Recommendations
        self.display_recommendations(stats);
    }

    /// Display overall statistics
    fn display_overall_stats(&self, stats: &CacheStats) {
        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.stats.total.cache.size",
            &[(
                "value0",
                &self.output.format_size(stats.total_size).to_string(),
            )],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.stats.total.entries",
            &[(
                "value0",
                &self
                    .output
                    .format_count(stats.total_entries as u64)
                    .to_string(),
            )],
        ));

        if stats.expired_entries > 0 {
            self.output.warn(&crate::common::i18n::text_with(
                "domain.caches.stats.expired.entries.1",
                &[
                    (
                        "value0",
                        &self
                            .output
                            .format_count(stats.expired_entries as u64)
                            .to_string(),
                    ),
                    (
                        "value1",
                        &format!(
                            "{:.1}",
                            (stats.expired_entries as f32 / stats.total_entries as f32) * 100.0
                        ),
                    ),
                ],
            ));
        }

        if stats.stale_entries > 0 {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.stats.stale.entries.1",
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
                        &format!(
                            "{:.1}",
                            (stats.stale_entries as f32 / stats.total_entries as f32) * 100.0
                        ),
                    ),
                ],
            ));
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.caches.stats.cache.usage.1",
            &[("value0", &format!("{:.1}", stats.cache_usage_percent))],
        ));

        if stats.disk_free > 0 {
            let disk_emoji = if stats.disk_free < 5_000_000_000 {
                "⚠️"
            } else {
                "✅"
            };
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.stats.disk.free",
                &[
                    ("value0", disk_emoji),
                    (
                        "value1",
                        &self.output.format_size(stats.disk_free).to_string(),
                    ),
                ],
            ));
        }
    }

    /// Display breakdown by cache type
    fn display_type_breakdown(&self, stats: &CacheStats) {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.stats.cache.by.type",
        ));

        // Create a bar chart
        let max_size = stats
            .by_type
            .iter()
            .map(|(_, size, _)| *size)
            .max()
            .unwrap_or(0);

        for (cache_type, size, count) in &stats.by_type {
            if *count > 0 {
                let bar_width = 30;
                let filled = size
                    .checked_mul(bar_width as u64)
                    .and_then(|scaled| scaled.checked_div(max_size))
                    .unwrap_or(0) as usize;

                let bar = format!("{}{}", "█".repeat(filled), "░".repeat(bar_width - filled));

                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.stats.items",
                    &[
                        ("value0", self.get_type_emoji(cache_type)),
                        ("value1", &bar.to_string()),
                        ("value2", &self.output.format_size(*size).to_string()),
                        (
                            "value3",
                            &self.output.format_count(*count as u64).to_string(),
                        ),
                    ],
                ));
            }
        }
    }

    /// Display age distribution
    fn display_age_distribution(&self, entries: &HashMap<String, CacheEntry>) {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.stats.age.distribution",
        ));

        let now = Timestamp::now();
        let mut age_buckets = [(0usize, 0u64); 6];

        for entry in entries.values() {
            let age = now - entry.last_accessed;
            let bucket_idx = if age < SignedDuration::from_hours(1) {
                0
            } else if age < SignedDuration::from_hours(24) {
                1
            } else if age < SignedDuration::from_hours(24 * 7) {
                2
            } else if age < SignedDuration::from_hours(24 * 7 * 4) {
                3
            } else if age < SignedDuration::from_hours(24 * 90) {
                4
            } else {
                5
            };

            age_buckets[bucket_idx].0 += 1;
            age_buckets[bucket_idx].1 += entry.size;
        }

        for (index, (count, size)) in age_buckets.into_iter().enumerate() {
            if count > 0 {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.caches.stats.entries",
                    &[
                        ("value0", &age_bucket_label(index, &self.output).to_string()),
                        (
                            "value1",
                            &self.output.format_count(count as u64).to_string(),
                        ),
                        ("value2", &self.output.format_size(size).to_string()),
                    ],
                ));
            }
        }
    }

    /// Display access patterns
    fn display_access_patterns(&self, entries: &HashMap<String, CacheEntry>) {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.stats.access.patterns",
        ));

        // Find most and least accessed
        let most_accessed = entries.values().max_by_key(|e| e.access_count);

        let least_accessed = entries
            .values()
            .filter(|e| e.access_count > 0)
            .min_by_key(|e| e.access_count);

        if let Some(entry) = most_accessed {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.stats.most.accessed.times",
                &[
                    (
                        "value0",
                        entry
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown"),
                    ),
                    (
                        "value1",
                        &self
                            .output
                            .format_count(entry.access_count as u64)
                            .to_string(),
                    ),
                ],
            ));
        }

        if let Some(entry) = least_accessed {
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.stats.least.accessed.times",
                &[
                    (
                        "value0",
                        entry
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown"),
                    ),
                    (
                        "value1",
                        &self
                            .output
                            .format_count(entry.access_count as u64)
                            .to_string(),
                    ),
                ],
            ));
        }

        // Average access count
        let total_accesses: u32 = entries.values().map(|e| e.access_count).sum();

        if !entries.is_empty() {
            let avg_accesses = total_accesses as f32 / entries.len() as f32;
            self.output.info(&crate::common::i18n::text_with(
                "domain.caches.stats.average.accesses.1",
                &[("value0", &format!("{:.1}", avg_accesses))],
            ));
        }
    }

    /// Display recommendations
    fn display_recommendations(&self, stats: &CacheStats) {
        self.output.section(&crate::common::i18n::text(
            "domain.caches.stats.recommendations",
        ));

        let mut recommendations = Vec::new();

        // Check if cleanup needed
        if stats.cache_usage_percent > 80.0 {
            recommendations.push("⚠️  Cache usage is high. Consider running 'pkmgr cache clean'");
        }

        if stats.expired_entries > 10 {
            recommendations.push("⏰ Many expired entries. Run 'pkmgr cache clean --expired'");
        }

        if stats.stale_entries > stats.total_entries / 2 {
            recommendations.push("📅 Many stale entries. Run 'pkmgr cache clean --stale'");
        }

        if stats.disk_free < 5_000_000_000 {
            recommendations.push("💾 Low disk space. Clean cache to free space");
        }

        // Check for inefficient cache usage
        for (cache_type, size, count) in &stats.by_type {
            if *count > 0 {
                let avg_size = size / *count as u64;
                if avg_size < 1024 && cache_type != &CacheType::PackageMetadata {
                    recommendations.push("🔍 Many small files in cache. Consider consolidation");
                    break;
                }
            }
        }

        if recommendations.is_empty() {
            self.output.success(&crate::common::i18n::text(
                "domain.caches.stats.cache.is.healthy.and.well.maintained",
            ));
        } else {
            for recommendation in recommendations {
                self.output.info(recommendation);
            }
        }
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

    /// Generate cache report
    pub fn generate_report(
        &self,
        stats: &CacheStats,
        entries: &HashMap<String, CacheEntry>,
    ) -> String {
        let mut report = String::new();

        report.push_str("# pkmgr Cache Report\n\n");
        report.push_str(&format!(
            "Generated: {}\n\n",
            crate::format::datetime(&Timestamp::now())
        ));

        report.push_str("## Summary\n\n");
        report.push_str(&format!(
            "- Total Size: {}\n",
            crate::format::size(stats.total_size)
        ));
        report.push_str(&format!(
            "- Total Entries: {}\n",
            crate::format::count(stats.total_entries as u64)
        ));
        report.push_str(&format!(
            "- Cache Usage: {:.1}%\n",
            stats.cache_usage_percent
        ));
        report.push_str(&format!(
            "- Disk Free: {}\n",
            crate::format::size(stats.disk_free)
        ));

        report.push_str("\n## Cache by Type\n\n");
        report.push_str("| Type | Size | Count | Avg Size |\n");
        report.push_str("|------|------|-------|----------|\n");

        for (cache_type, size, count) in &stats.by_type {
            if *count > 0 {
                let avg_size = size / *count as u64;
                report.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    cache_type.display_name(),
                    crate::format::size(*size),
                    crate::format::count(*count as u64),
                    crate::format::size(avg_size)
                ));
            }
        }

        report.push_str("\n## Largest Files\n\n");
        let mut entries_vec: Vec<_> = entries.values().collect();
        entries_vec.sort_by_key(|entry| std::cmp::Reverse(entry.size));

        for (i, entry) in entries_vec.iter().take(20).enumerate() {
            report.push_str(&format!(
                "{}. {} - {}\n",
                i + 1,
                crate::format::size(entry.size),
                entry.path.display()
            ));
        }

        report
    }
}

fn age_bucket_label(index: usize, output: &Output) -> String {
    use std::time::Duration;

    match index {
        0 => format!("< {}", output.format_duration(Duration::from_secs(3_600))),
        1 => output.format_duration_range(Duration::from_secs(3_600), Duration::from_secs(86_400)),
        2 => {
            output.format_duration_range(Duration::from_secs(86_400), Duration::from_secs(604_800))
        }
        3 => output
            .format_duration_range(Duration::from_secs(604_800), Duration::from_secs(2_419_200)),
        4 => output.format_duration_range(
            Duration::from_secs(2_419_200),
            Duration::from_secs(7_776_000),
        ),
        _ => format!(
            "> {}",
            output.format_duration(Duration::from_secs(7_776_000))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::CacheStatistics;
    use crate::cache::{CacheEntry, CacheStats, CacheType};
    use crate::ui::output::Output;
    use jiff::{SignedDuration, Timestamp};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn entry(key: &str, size: u64, age_hours: i64, access_count: u32) -> CacheEntry {
        let accessed = Timestamp::now() - SignedDuration::from_hours(age_hours);
        CacheEntry {
            key: key.to_string(),
            path: PathBuf::from(key),
            size,
            created: accessed,
            last_accessed: accessed,
            access_count,
            cache_type: CacheType::PackageDownload,
            ttl_seconds: None,
        }
    }

    fn statistics() -> CacheStatistics {
        CacheStatistics::new(Output::new("never".to_string(), false))
    }

    #[test]
    fn display_stats_handles_all_cache_types_age_buckets_and_recommendations() {
        let stats = CacheStats {
            total_size: 4096,
            total_entries: 6,
            expired_entries: 11,
            stale_entries: 4,
            by_type: vec![
                (CacheType::PackageMetadata, 4096, 1),
                (CacheType::PackageDownload, 2048, 2),
                (CacheType::RepositoryIndex, 1024, 1),
                (CacheType::BinaryDownload, 512, 1),
                (CacheType::IsoDownload, 256, 1),
                (CacheType::LanguageVersion, 128, 1),
                (CacheType::BuildArtifact, 64, 1),
                (CacheType::Temporary, 0, 1),
                (CacheType::Temporary, 0, 0),
            ],
            disk_free: 1,
            cache_usage_percent: 99.0,
        };
        let mut entries = HashMap::new();
        for (key, age_hours, accesses) in [
            ("recent", 0, 10),
            ("hours", 2, 1),
            ("days", 30, 0),
            ("weeks", 200, 0),
            ("months", 24 * 45, 0),
            ("old", 24 * 120, 0),
        ] {
            entries.insert(key.to_string(), entry(key, 512, age_hours, accesses));
        }

        statistics().display_stats(&stats, &entries);
    }

    #[test]
    fn type_breakdown_handles_zero_sized_entries_without_division_by_zero() {
        let stats = CacheStats {
            by_type: vec![
                (CacheType::Temporary, 0, 1),
                (CacheType::PackageMetadata, 0, 0),
            ],
            ..CacheStats::default()
        };

        statistics().display_type_breakdown(&stats);
    }

    #[test]
    fn access_patterns_handles_empty_and_zero_access_entries() {
        let display = statistics();
        display.display_access_patterns(&HashMap::new());

        let mut entries = HashMap::new();
        entries.insert("zero".to_string(), entry("zero", 1, 0, 0));
        entries.insert("used".to_string(), entry("used", 1, 0, 3));
        display.display_access_patterns(&entries);
    }

    #[test]
    fn recommendations_cover_healthy_and_each_warning_condition() {
        let display = statistics();
        display.display_recommendations(&CacheStats::default());

        let stats = CacheStats {
            total_entries: 20,
            expired_entries: 11,
            stale_entries: 11,
            disk_free: 1,
            cache_usage_percent: 81.0,
            by_type: vec![(CacheType::BinaryDownload, 100, 1)],
            ..CacheStats::default()
        };
        display.display_recommendations(&stats);
    }

    #[test]
    fn report_sorts_largest_files_and_limits_the_list_to_twenty() {
        let display = statistics();
        let stats = CacheStats {
            total_size: 1000,
            total_entries: 21,
            disk_free: 4096,
            cache_usage_percent: 25.0,
            by_type: vec![(CacheType::PackageDownload, 1000, 21)],
            ..CacheStats::default()
        };
        let mut entries = HashMap::new();
        for size in 1..=21 {
            let key = format!("file-{size}");
            entries.insert(key.clone(), entry(&key, size, 0, 0));
        }

        let report = display.generate_report(&stats, &entries);

        assert!(report.contains("# pkmgr Cache Report"));
        assert!(report.contains("| Package Downloads |"));
        assert!(report.contains("1. 21 bytes - file-21"));
        assert!(!report.contains("file-1\n"));
        assert!(report.contains("20. 2 bytes - file-2"));
    }
}
