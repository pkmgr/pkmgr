use super::{ErrorCategory, ErrorSeverity, get_error_patterns};
use std::collections::HashMap;

/// Recovery strategy coordinator
pub struct RecoveryStrategies;

impl RecoveryStrategies {
    pub fn new() -> Self {
        Self
    }

    /// Get recovery statistics
    pub fn get_statistics() -> RecoveryStats {
        let patterns = get_error_patterns();
        let mut categories = HashMap::new();
        for pattern in &patterns {
            *categories
                .entry(category_name(&pattern.category))
                .or_insert(0) += 1;
        }
        let total_patterns = patterns.len();
        let success_rate = if total_patterns == 0 {
            0.0
        } else {
            patterns
                .iter()
                .map(|pattern| pattern.success_rate)
                .sum::<f32>()
                / total_patterns as f32
        };
        RecoveryStats {
            total_patterns,
            arch_patterns: patterns
                .iter()
                .filter(|pattern| pattern.platforms.iter().any(|platform| platform == "arch"))
                .count(),
            debian_patterns: patterns
                .iter()
                .filter(|pattern| {
                    pattern
                        .platforms
                        .iter()
                        .any(|platform| platform == "debian" || platform == "ubuntu")
                })
                .count(),
            fedora_patterns: patterns
                .iter()
                .filter(|pattern| {
                    pattern.platforms.iter().any(|platform| {
                        platform == "fedora" || platform == "rhel" || platform == "centos"
                    })
                })
                .count(),
            common_patterns: patterns
                .iter()
                .filter(|pattern| pattern.platforms.is_empty())
                .count(),
            success_rate,
            categories: [
                ("Dependency", ErrorCategory::Dependency),
                ("Permission", ErrorCategory::Permission),
                ("Network", ErrorCategory::Network),
                ("Disk Space", ErrorCategory::DiskSpace),
                ("Configuration", ErrorCategory::Configuration),
                ("Package", ErrorCategory::Package),
                ("Repository", ErrorCategory::Repository),
                ("Build", ErrorCategory::Build),
                ("Signature", ErrorCategory::Signature),
                ("Lock", ErrorCategory::Lock),
                ("Library", ErrorCategory::Library),
                ("Keyring", ErrorCategory::Keyring),
                ("Database", ErrorCategory::Database),
                ("Environment", ErrorCategory::Environment),
            ]
            .into_iter()
            .map(|(name, category)| {
                (
                    name,
                    *categories.get(category_name(&category)).unwrap_or(&0),
                )
            })
            .collect(),
        }
    }
}

fn category_name(category: &ErrorCategory) -> &'static str {
    match category {
        ErrorCategory::Dependency => "Dependency",
        ErrorCategory::Permission => "Permission",
        ErrorCategory::Network => "Network",
        ErrorCategory::DiskSpace => "Disk Space",
        ErrorCategory::Configuration => "Configuration",
        ErrorCategory::Package => "Package",
        ErrorCategory::Repository => "Repository",
        ErrorCategory::Build => "Build",
        ErrorCategory::Signature => "Signature",
        ErrorCategory::Lock => "Lock",
        ErrorCategory::Library => "Library",
        ErrorCategory::Keyring => "Keyring",
        ErrorCategory::Database => "Database",
        ErrorCategory::Environment => "Environment",
    }
}

impl Default for RecoveryStrategies {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub struct RecoveryStats {
    pub total_patterns: usize,
    pub arch_patterns: usize,
    pub debian_patterns: usize,
    pub fedora_patterns: usize,
    pub common_patterns: usize,
    pub success_rate: f32,
    pub categories: Vec<(&'static str, usize)>,
}

/// Strategy recommendations based on error category
pub fn recommend_strategy(category: &ErrorCategory, severity: &ErrorSeverity) -> Vec<String> {
    let mut recommendations = Vec::new();

    match category {
        ErrorCategory::Dependency => {
            recommendations.push("Update all packages to resolve version conflicts".to_string());
            recommendations
                .push("Check for held packages that may be blocking updates".to_string());
            recommendations.push("Consider using --allowerasing flag if safe".to_string());
        }

        ErrorCategory::Permission => {
            recommendations.push("Retry with administrator privileges".to_string());
            recommendations.push("Check file ownership and permissions".to_string());
            recommendations.push("Ensure user is in required groups (wheel, sudo)".to_string());
        }

        ErrorCategory::Network => {
            recommendations.push("Check internet connectivity".to_string());
            recommendations.push("Try different mirror or repository".to_string());
            recommendations.push("Check proxy settings if behind firewall".to_string());
            recommendations.push("Verify DNS resolution is working".to_string());
        }

        ErrorCategory::DiskSpace => {
            recommendations.push("Clean package cache to free space".to_string());
            recommendations.push("Remove unused packages and dependencies".to_string());
            recommendations.push("Check /tmp and /var for large files".to_string());
            recommendations
                .push("Consider expanding disk or moving to larger partition".to_string());
        }

        ErrorCategory::Package => match severity {
            ErrorSeverity::Critical => {
                recommendations.push("DO NOT force operation - may break system".to_string());
                recommendations.push("Backup system before proceeding".to_string());
            }
            _ => {
                recommendations.push("Try rebuilding the package from source".to_string());
                recommendations.push("Check for file conflicts with other packages".to_string());
            }
        },

        ErrorCategory::Repository => {
            recommendations.push("Update repository metadata".to_string());
            recommendations.push("Check if repository URL has changed".to_string());
            recommendations.push("Verify GPG keys are up to date".to_string());
            recommendations.push("Consider switching to a different mirror".to_string());
        }

        ErrorCategory::Build => {
            recommendations.push("Install required build dependencies".to_string());
            recommendations.push("Check compiler and toolchain versions".to_string());
            recommendations.push("Clean build cache and retry".to_string());
            recommendations.push("Review build logs for specific errors".to_string());
        }

        ErrorCategory::Keyring => {
            recommendations.push("Update system keyring package".to_string());
            recommendations.push("Refresh GPG keys from keyserver".to_string());
            recommendations.push("Import missing keys manually if needed".to_string());
        }

        ErrorCategory::Lock => {
            recommendations.push("Check for running package managers".to_string());
            recommendations.push("Safe to remove lock files if no operations running".to_string());
            recommendations.push("Reboot if lock persists after process termination".to_string());
        }

        ErrorCategory::Library => {
            recommendations.push("Search for package providing the library".to_string());
            recommendations.push("Update library cache with ldconfig".to_string());
            recommendations.push("Check library path configuration".to_string());
            recommendations.push("Consider installing development packages".to_string());
        }

        _ => {
            recommendations.push("Review error details for specific solution".to_string());
            recommendations.push("Check system logs for additional information".to_string());
        }
    }

    recommendations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_statistics_are_derived_from_the_pattern_database() {
        let stats = RecoveryStrategies::get_statistics();
        let patterns = get_error_patterns();
        assert_eq!(stats.total_patterns, patterns.len());
        assert!(stats.total_patterns > 0);
        assert!((0.0..=1.0).contains(&stats.success_rate));
        assert_eq!(
            stats.arch_patterns,
            patterns
                .iter()
                .filter(|pattern| pattern.platforms.iter().any(|platform| platform == "arch"))
                .count()
        );
        assert_eq!(
            stats.debian_patterns,
            patterns
                .iter()
                .filter(|pattern| pattern
                    .platforms
                    .iter()
                    .any(|platform| platform == "debian" || platform == "ubuntu"))
                .count()
        );
        assert_eq!(
            stats.fedora_patterns,
            patterns
                .iter()
                .filter(
                    |pattern| pattern.platforms.iter().any(|platform| platform == "fedora"
                        || platform == "rhel"
                        || platform == "centos")
                )
                .count()
        );
        assert_eq!(
            stats.common_patterns,
            patterns
                .iter()
                .filter(|pattern| pattern.platforms.is_empty())
                .count()
        );
        assert_eq!(
            stats
                .categories
                .iter()
                .map(|(_, count)| count)
                .sum::<usize>(),
            stats.total_patterns
        );
        assert_eq!(
            RecoveryStrategies::get_statistics().total_patterns,
            stats.total_patterns
        );
    }

    #[test]
    fn recommendations_cover_each_recovery_category_and_critical_packages() {
        for category in [
            ErrorCategory::Dependency,
            ErrorCategory::Permission,
            ErrorCategory::Network,
            ErrorCategory::DiskSpace,
            ErrorCategory::Configuration,
            ErrorCategory::Package,
            ErrorCategory::Repository,
            ErrorCategory::Build,
            ErrorCategory::Signature,
            ErrorCategory::Lock,
            ErrorCategory::Library,
            ErrorCategory::Keyring,
            ErrorCategory::Database,
            ErrorCategory::Environment,
        ] {
            assert!(
                !recommend_strategy(&category, &ErrorSeverity::High).is_empty(),
                "{category:?}"
            );
        }
        let critical = recommend_strategy(&ErrorCategory::Package, &ErrorSeverity::Critical);
        assert!(critical.iter().any(|item| item.contains("DO NOT force")));
        assert!(critical.iter().any(|item| item.contains("Backup")));
        assert!(
            recommend_strategy(&ErrorCategory::Package, &ErrorSeverity::Low)
                .iter()
                .any(|item| item.contains("rebuilding"))
        );
    }
}
