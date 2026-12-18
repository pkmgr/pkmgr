use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub mod analyzer;
pub mod fixer;
pub mod patterns;
pub mod strategies;

// Re-export main types for easier access
pub use analyzer::ErrorAnalyzer;
pub use fixer::ErrorFixer;
pub use strategies::RecoveryStrategies;

/// Error pattern that can be matched and fixed
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorPattern {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: ErrorCategory,
    pub severity: ErrorSeverity,
    pub patterns: Vec<PatternMatcher>,
    pub fix_strategy: FixStrategy,
    pub success_rate: f32,
    pub platforms: Vec<String>,
    pub package_managers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ErrorCategory {
    Dependency,
    Permission,
    Network,
    DiskSpace,
    Configuration,
    Package,
    Repository,
    Build,
    Signature,
    Lock,
    Library,
    Keyring,
    Database,
    Environment,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ErrorSeverity {
    Critical, // System breaking
    High,     // Operation failure
    Medium,   // Degraded functionality
    Low,      // Minor issue
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternMatcher {
    pub regex: String,
    pub location: MatchLocation,
    pub capture_groups: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MatchLocation {
    Stdout,
    Stderr,
    ExitCode(i32),
    Combined,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FixStrategy {
    /// Simple command to run
    Command(Vec<String>),

    /// Multiple commands in sequence
    CommandSequence(Vec<Vec<String>>),

    /// Built-in fix function
    BuiltIn(String),

    /// Rebuild package
    Rebuild { package: String },

    /// Force overwrite files
    ForceOverwrite { patterns: Vec<String> },

    /// Clean and retry
    CleanRetry {
        clean_commands: Vec<Vec<String>>,
        retry_original: bool,
    },

    /// Update system component
    UpdateComponent { component: String },

    /// Reconfigure service
    Reconfigure { service: String },

    /// Environment fix
    EnvironmentFix {
        variables: HashMap<String, String>,
        permanent: bool,
    },

    /// Custom Rust function
    Custom(String),
}

/// Result of analyzing an error
#[derive(Debug, Clone)]
pub struct ErrorAnalysis {
    pub matched_pattern: ErrorPattern,
    pub confidence: f32,
    pub extracted_data: HashMap<String, String>,
    pub suggested_fixes: Vec<FixSuggestion>,
}

/// A suggested fix for an error
#[derive(Debug, Clone)]
pub struct FixSuggestion {
    pub description: String,
    pub strategy: FixStrategy,
    pub estimated_success: f32,
    pub requires_sudo: bool,
    pub risk_level: RiskLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum RiskLevel {
    Safe,   // No risk
    Low,    // Minimal risk
    Medium, // Some risk, reversible
    High,   // Significant risk
}

impl ErrorPattern {
    /// Check if this pattern matches the given error
    pub fn matches(
        &self,
        stdout: &str,
        stderr: &str,
        exit_code: i32,
    ) -> Option<HashMap<String, String>> {
        for matcher in &self.patterns {
            let combined;
            let text = match matcher.location {
                MatchLocation::Stdout => stdout,
                MatchLocation::Stderr => stderr,
                MatchLocation::Combined => {
                    combined = format!("{stdout}\n{stderr}");
                    &combined
                }
                MatchLocation::ExitCode(code) => {
                    if code == exit_code {
                        return Some(HashMap::new());
                    }
                    continue;
                }
            };

            let Ok(regex) = Regex::new(&matcher.regex) else {
                continue;
            };
            let Some(captures) = regex.captures(text) else {
                continue;
            };
            let mut captured_data = HashMap::new();
            for (index, name) in matcher.capture_groups.iter().enumerate() {
                if let Some(matched) = captures.get(index + 1) {
                    captured_data.insert(name.clone(), matched.as_str().to_string());
                }
            }
            return Some(captured_data);
        }
        None
    }

    /// Generate fix suggestions for this error
    pub fn generate_suggestions(&self, _data: &HashMap<String, String>) -> Vec<FixSuggestion> {
        let mut suggestions = Vec::new();

        // Primary fix strategy
        suggestions.push(FixSuggestion {
            description: self.description.clone(),
            strategy: self.fix_strategy.clone(),
            estimated_success: self.success_rate,
            requires_sudo: self.requires_sudo(),
            risk_level: self.risk_level(),
        });

        // Add alternative strategies based on category
        match self.category {
            ErrorCategory::Dependency => {
                suggestions.push(FixSuggestion {
                    description: "Update all packages and retry".to_string(),
                    strategy: FixStrategy::CommandSequence(vec![
                        vec!["pkmgr".to_string(), "update".to_string(), "all".to_string()],
                        vec!["pkmgr".to_string(), "fix".to_string()],
                    ]),
                    estimated_success: 0.7,
                    requires_sudo: true,
                    risk_level: RiskLevel::Low,
                });
            }
            ErrorCategory::Permission => {
                suggestions.push(FixSuggestion {
                    description: "Retry with elevated privileges".to_string(),
                    strategy: FixStrategy::BuiltIn("retry_with_sudo".to_string()),
                    estimated_success: 0.9,
                    requires_sudo: true,
                    risk_level: RiskLevel::Safe,
                });
            }
            ErrorCategory::Lock => {
                suggestions.push(FixSuggestion {
                    description: "Force remove lock files and retry".to_string(),
                    strategy: FixStrategy::BuiltIn("clear_locks".to_string()),
                    estimated_success: 0.8,
                    requires_sudo: true,
                    risk_level: RiskLevel::Medium,
                });
            }
            _ => {}
        }

        suggestions
    }

    fn requires_sudo(&self) -> bool {
        matches!(
            self.category,
            ErrorCategory::Permission
                | ErrorCategory::Package
                | ErrorCategory::Repository
                | ErrorCategory::Lock
        )
    }

    fn risk_level(&self) -> RiskLevel {
        match &self.fix_strategy {
            FixStrategy::ForceOverwrite { .. } => RiskLevel::High,
            FixStrategy::CleanRetry { .. } => RiskLevel::Medium,
            FixStrategy::UpdateComponent { .. } => RiskLevel::Medium,
            FixStrategy::Rebuild { .. } => RiskLevel::Low,
            FixStrategy::Command(_) => RiskLevel::Low,
            FixStrategy::BuiltIn(name)
                if matches!(
                    name.as_str(),
                    "install_build_tools" | "find_and_install_library" | "cleanup_disk_space"
                ) =>
            {
                RiskLevel::Medium
            }
            _ => RiskLevel::Safe,
        }
    }
}

/// Common error patterns database
pub fn get_error_patterns() -> Vec<ErrorPattern> {
    let mut patterns = Vec::new();

    // Arch Linux patterns
    patterns.extend(patterns::arch::get_patterns());

    // Debian/Ubuntu patterns
    patterns.extend(patterns::debian::get_patterns());

    // Fedora/RHEL patterns
    patterns.extend(patterns::fedora::get_patterns());

    // Cross-platform patterns
    patterns.extend(patterns::common::get_patterns());

    patterns
}

/// Find matching error patterns
pub fn analyze_error(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    platform: Option<&str>,
) -> Vec<ErrorAnalysis> {
    let patterns = get_error_patterns();
    let mut analyses = Vec::new();

    for pattern in patterns {
        // Filter by platform if specified
        if let Some(platform) = platform
            && !pattern.platforms.is_empty()
            && !pattern.platforms.contains(&platform.to_string())
        {
            continue;
        }

        if let Some(captured_data) = pattern.matches(stdout, stderr, exit_code) {
            let suggestions = pattern.generate_suggestions(&captured_data);

            analyses.push(ErrorAnalysis {
                matched_pattern: pattern.clone(),
                confidence: calculate_confidence(&pattern, &captured_data),
                extracted_data: captured_data,
                suggested_fixes: suggestions,
            });
        }
    }

    // Sort by confidence
    analyses.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap());

    analyses
}

fn calculate_confidence(pattern: &ErrorPattern, _data: &HashMap<String, String>) -> f32 {
    // Base confidence on pattern success rate
    let mut confidence = pattern.success_rate;

    // Adjust based on severity (more severe = more likely to be correct)
    confidence *= match pattern.severity {
        ErrorSeverity::Critical => 1.0,
        ErrorSeverity::High => 0.95,
        ErrorSeverity::Medium => 0.9,
        ErrorSeverity::Low => 0.85,
    };

    confidence.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(category: ErrorCategory, strategy: FixStrategy) -> ErrorPattern {
        ErrorPattern {
            id: "test".to_string(),
            name: "Test pattern".to_string(),
            description: "Test repair".to_string(),
            category,
            severity: ErrorSeverity::High,
            patterns: Vec::new(),
            fix_strategy: strategy,
            success_rate: 0.8,
            platforms: Vec::new(),
            package_managers: Vec::new(),
        }
    }

    #[test]
    fn error_pattern_matchers_are_alternatives_and_capture_named_data() {
        let mut item = pattern(
            ErrorCategory::Network,
            FixStrategy::BuiltIn("retry".to_string()),
        );
        item.patterns = vec![
            PatternMatcher {
                regex: "timeout summary".to_string(),
                location: MatchLocation::Stderr,
                capture_groups: Vec::new(),
            },
            PatternMatcher {
                regex: "Could not resolve host: (.+)".to_string(),
                location: MatchLocation::Stderr,
                capture_groups: vec!["host".to_string()],
            },
        ];
        let captured = item
            .matches("", "Could not resolve host: packages.example", 1)
            .expect("alternate matcher should match");
        assert_eq!(
            captured.get("host").map(String::as_str),
            Some("packages.example")
        );
        assert!(item.matches("", "unrelated", 1).is_none());

        item.patterns = vec![PatternMatcher {
            regex: "operation\\nfailed".to_string(),
            location: MatchLocation::Combined,
            capture_groups: Vec::new(),
        }];
        assert!(item.matches("operation", "failed", 1).is_some());
        item.patterns = vec![PatternMatcher {
            regex: "[".to_string(),
            location: MatchLocation::Stdout,
            capture_groups: Vec::new(),
        }];
        assert!(item.matches("anything", "", 1).is_none());
    }

    #[test]
    fn error_pattern_suggestions_reflect_category_and_strategy_risk() {
        for (category, expected_count, requires_sudo) in [
            (ErrorCategory::Dependency, 2, false),
            (ErrorCategory::Permission, 2, true),
            (ErrorCategory::Lock, 2, true),
            (ErrorCategory::Network, 1, false),
        ] {
            let item = pattern(category, FixStrategy::Command(vec!["tool".to_string()]));
            let suggestions = item.generate_suggestions(&HashMap::new());
            assert_eq!(suggestions.len(), expected_count);
            assert_eq!(suggestions[0].requires_sudo, requires_sudo);
            assert_eq!(suggestions[0].risk_level, RiskLevel::Low);
        }
        for (strategy, risk) in [
            (
                FixStrategy::ForceOverwrite { patterns: vec![] },
                RiskLevel::High,
            ),
            (
                FixStrategy::CleanRetry {
                    clean_commands: vec![],
                    retry_original: false,
                },
                RiskLevel::Medium,
            ),
            (
                FixStrategy::UpdateComponent {
                    component: "archlinux-keyring".to_string(),
                },
                RiskLevel::Medium,
            ),
            (
                FixStrategy::Rebuild {
                    package: "demo".to_string(),
                },
                RiskLevel::Low,
            ),
            (FixStrategy::BuiltIn("repair".to_string()), RiskLevel::Safe),
            (
                FixStrategy::BuiltIn("install_build_tools".to_string()),
                RiskLevel::Medium,
            ),
            (
                FixStrategy::BuiltIn("find_and_install_library".to_string()),
                RiskLevel::Medium,
            ),
            (
                FixStrategy::BuiltIn("cleanup_disk_space".to_string()),
                RiskLevel::Medium,
            ),
        ] {
            assert_eq!(
                pattern(ErrorCategory::Package, strategy).generate_suggestions(&HashMap::new())[0]
                    .risk_level,
                risk
            );
        }
    }

    #[test]
    fn system_package_recovery_actions_require_confirmation() {
        for name in [
            "install_build_tools",
            "find_and_install_library",
            "cleanup_disk_space",
        ] {
            let item = pattern(
                ErrorCategory::Package,
                FixStrategy::BuiltIn(name.to_string()),
            );
            assert_eq!(
                item.generate_suggestions(&HashMap::new())[0].risk_level,
                RiskLevel::Medium,
                "{name} must require confirmation and stay out of automatic recovery"
            );
        }
    }

    #[test]
    fn bundled_recovery_patterns_are_unique_valid_and_match_alternative_errors() {
        let patterns = get_error_patterns();
        assert!(!patterns.is_empty());
        let mut ids = std::collections::HashSet::new();
        for item in &patterns {
            assert!(ids.insert(&item.id), "duplicate pattern id: {}", item.id);
            assert!(
                !item.patterns.is_empty(),
                "pattern has no matchers: {}",
                item.id
            );
            for matcher in &item.patterns {
                assert!(
                    Regex::new(&matcher.regex).is_ok(),
                    "invalid regex in {}",
                    item.id
                );
            }
        }
        let analyses = analyze_error("", "Could not resolve host: packages.example", 1, None);
        assert!(analyses.iter().any(|analysis| {
            analysis.matched_pattern.id == "common_dns_failure"
                && analysis.extracted_data.get("host").map(String::as_str)
                    == Some("packages.example")
        }));
        assert!(
            analyses
                .windows(2)
                .all(|pair| pair[0].confidence >= pair[1].confidence)
        );
    }
}
