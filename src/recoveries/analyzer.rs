use super::{ErrorAnalysis, ErrorSeverity, RiskLevel, analyze_error};
use crate::core::platform::PlatformInfo;
use crate::ui::output::Output;

pub struct ErrorAnalyzer {
    output: Output,
    platform: PlatformInfo,
}

impl ErrorAnalyzer {
    pub fn new(output: Output, platform: PlatformInfo) -> Self {
        Self { output, platform }
    }

    /// Analyze command output for errors and suggest fixes
    pub fn analyze(&self, stdout: &str, stderr: &str, exit_code: i32) -> Vec<ErrorAnalysis> {
        if exit_code == 0 && stderr.is_empty() {
            return Vec::new();
        }

        self.output.progress("Analyzing error output...");

        let platform_str = self.get_platform_string();
        let analyses = analyze_error(stdout, stderr, exit_code, Some(&platform_str));

        if !analyses.is_empty() {
            self.output.info(&format!(
                "Found {} potential fixes",
                self.output.format_count(analyses.len() as u64)
            ));
        }

        analyses
    }

    /// Display error analysis results
    pub fn display_analysis(&self, analyses: &[ErrorAnalysis]) {
        if analyses.is_empty() {
            self.output.info("No known error patterns matched");
            return;
        }

        self.output.section("Error Analysis");

        for (i, analysis) in analyses.iter().enumerate() {
            let pattern = &analysis.matched_pattern;

            // Show error info
            self.output.info(&format!(
                "{}. {} (confidence: {:.0}%)",
                i + 1,
                pattern.name,
                analysis.confidence * 100.0
            ));

            // Show severity
            let severity_emoji = match pattern.severity {
                ErrorSeverity::Critical => "🔴",
                ErrorSeverity::High => "🟠",
                ErrorSeverity::Medium => "🟡",
                ErrorSeverity::Low => "🟢",
            };
            self.output.info(&format!(
                "   {} Severity: {:?}",
                severity_emoji, pattern.severity
            ));

            // Show description
            self.output
                .info(&format!("   Description: {}", pattern.description));

            // Show extracted data
            if !analysis.extracted_data.is_empty() {
                self.output.info("   Extracted data:");
                for (key, value) in &analysis.extracted_data {
                    self.output.info(&format!("     {}: {}", key, value));
                }
            }

            // Show suggested fixes
            if !analysis.suggested_fixes.is_empty() {
                self.output.info("   Suggested fixes:");
                for (j, fix) in analysis.suggested_fixes.iter().enumerate() {
                    let risk_emoji = match fix.risk_level {
                        RiskLevel::Safe => "✅",
                        RiskLevel::Low => "⚠️",
                        RiskLevel::Medium => "⚡",
                        RiskLevel::High => "🔥",
                    };

                    self.output.info(&format!(
                        "     {}. {} {} (success rate: {:.0}%)",
                        j + 1,
                        risk_emoji,
                        fix.description,
                        fix.estimated_success * 100.0
                    ));

                    if fix.requires_sudo {
                        self.output
                            .info("        Requires administrator privileges");
                    }
                }
            }
        }
    }

    /// Get the best fix suggestion
    pub fn get_best_fix<'a>(
        &self,
        analyses: &'a [ErrorAnalysis],
    ) -> Option<&'a super::FixSuggestion> {
        analyses
            .first()
            .and_then(|analysis| analysis.suggested_fixes.first())
    }

    /// Check if automatic fix should be attempted
    pub fn should_auto_fix(&self, analysis: &ErrorAnalysis) -> bool {
        // Auto-fix if confidence is high and risk is low
        if analysis.confidence >= 0.9
            && let Some(fix) = analysis.suggested_fixes.first()
        {
            return fix.risk_level <= RiskLevel::Low && fix.estimated_success >= 0.8;
        }
        false
    }

    fn get_platform_string(&self) -> String {
        let dist = self
            .platform
            .distribution
            .as_ref()
            .map(|s| s.to_lowercase())
            .unwrap_or_default();

        if dist.contains("ubuntu") {
            "ubuntu".to_string()
        } else if dist.contains("debian") {
            "debian".to_string()
        } else if dist.contains("fedora") {
            "fedora".to_string()
        } else if dist.contains("arch") {
            "arch".to_string()
        } else if dist.contains("centos") {
            "centos".to_string()
        } else if dist.contains("rhel") {
            "rhel".to_string()
        } else {
            "linux".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::{Architecture, PackageManager, Platform};
    use crate::recovery::{
        ErrorCategory, ErrorPattern, FixStrategy, FixSuggestion, MatchLocation, PatternMatcher,
    };

    fn analyzer(distribution: Option<&str>) -> ErrorAnalyzer {
        ErrorAnalyzer::new(
            Output::new("never".to_string(), false),
            PlatformInfo {
                platform: Platform::Linux,
                architecture: Architecture::X86_64,
                package_managers: vec![PackageManager::Apt],
                distribution: distribution.map(str::to_string),
                version: None,
            },
        )
    }

    fn analysis(
        severity: ErrorSeverity,
        confidence: f32,
        fixes: Vec<FixSuggestion>,
    ) -> ErrorAnalysis {
        ErrorAnalysis {
            matched_pattern: ErrorPattern {
                id: "test".to_string(),
                name: "Test issue".to_string(),
                description: "Test description".to_string(),
                category: ErrorCategory::Network,
                severity,
                patterns: vec![PatternMatcher {
                    regex: "failure".to_string(),
                    location: MatchLocation::Stderr,
                    capture_groups: Vec::new(),
                }],
                fix_strategy: FixStrategy::BuiltIn("retry".to_string()),
                success_rate: 0.9,
                platforms: Vec::new(),
                package_managers: Vec::new(),
            },
            confidence,
            extracted_data: [("host".to_string(), "mirror.example".to_string())].into(),
            suggested_fixes: fixes,
        }
    }

    fn fix(risk_level: RiskLevel, estimated_success: f32, requires_sudo: bool) -> FixSuggestion {
        FixSuggestion {
            description: "Retry operation".to_string(),
            strategy: FixStrategy::BuiltIn("retry".to_string()),
            estimated_success,
            requires_sudo,
            risk_level,
        }
    }

    #[test]
    fn analysis_skips_clean_success_and_finds_known_errors_for_supported_platforms() {
        for distribution in [
            Some("Ubuntu 24.04"),
            Some("Debian"),
            Some("Fedora"),
            Some("Arch Linux"),
            Some("CentOS"),
            Some("RHEL"),
            Some("unknown"),
            None,
        ] {
            let analyzer = analyzer(distribution);
            assert!(analyzer.analyze("", "", 0).is_empty());
            let analyses = analyzer.analyze("", "Could not resolve host: mirror.example", 1);
            assert!(!analyses.is_empty(), "{distribution:?}");
            assert!(analyzer.get_best_fix(&analyses).is_some());
            analyzer.display_analysis(&analyses);
            assert!(analyzer.analyze("", "unrecognized failure", 1).is_empty());
        }
        analyzer(None).display_analysis(&[]);
    }

    #[test]
    fn automatic_repair_requires_high_confidence_success_and_low_risk() {
        let analyzer = analyzer(Some("Ubuntu"));
        assert!(analyzer.should_auto_fix(&analysis(
            ErrorSeverity::High,
            0.95,
            vec![fix(RiskLevel::Low, 0.8, false)],
        )));
        for item in [
            analysis(
                ErrorSeverity::High,
                0.89,
                vec![fix(RiskLevel::Low, 0.9, false)],
            ),
            analysis(
                ErrorSeverity::High,
                0.95,
                vec![fix(RiskLevel::Medium, 0.9, false)],
            ),
            analysis(
                ErrorSeverity::High,
                0.95,
                vec![fix(RiskLevel::Low, 0.79, false)],
            ),
            analysis(ErrorSeverity::High, 0.95, Vec::new()),
        ] {
            assert!(!analyzer.should_auto_fix(&item));
        }
    }

    #[test]
    fn analysis_display_handles_all_severity_and_risk_labels() {
        let analyzer = analyzer(None);
        for severity in [
            ErrorSeverity::Critical,
            ErrorSeverity::High,
            ErrorSeverity::Medium,
            ErrorSeverity::Low,
        ] {
            analyzer.display_analysis(&[analysis(
                severity,
                0.91,
                vec![
                    fix(RiskLevel::Safe, 0.95, false),
                    fix(RiskLevel::Low, 0.85, true),
                    fix(RiskLevel::Medium, 0.70, false),
                    fix(RiskLevel::High, 0.50, false),
                ],
            )]);
        }
    }
}
