pub mod checker;
pub mod diagnostics;
pub mod report;

use anyhow::Result;
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::process::Command;

/// Health check severity levels
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Ok,       // Everything is fine
    Info,     // Informational, no action needed
    Warning,  // Potential issue, should investigate
    Error,    // Problem that needs fixing
    Critical, // Severe problem affecting functionality
}

impl Severity {
    pub fn emoji(&self) -> &'static str {
        match self {
            Severity::Ok => "✅",
            Severity::Info => "ℹ️",
            Severity::Warning => "⚠️",
            Severity::Error => "❌",
            Severity::Critical => "🔴",
        }
    }

    pub fn color(&self) -> &'static str {
        match self {
            Severity::Ok => "green",
            Severity::Info => "blue",
            Severity::Warning => "yellow",
            Severity::Error => "red",
            Severity::Critical => "red bold",
        }
    }
}

/// Health check finding
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub category: String,
    pub name: String,
    pub severity: Severity,
    pub message: String,
    pub details: Option<String>,
    pub fix_hint: Option<String>,
    pub auto_fixable: bool,
}

impl Finding {
    pub fn new(
        category: impl Into<String>,
        name: impl Into<String>,
        severity: Severity,
        message: impl Into<String>,
    ) -> Self {
        Self {
            category: category.into(),
            name: name.into(),
            severity,
            message: message.into(),
            details: None,
            fix_hint: None,
            auto_fixable: false,
        }
    }

    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }

    pub fn with_fix(mut self, hint: impl Into<String>, auto_fixable: bool) -> Self {
        self.fix_hint = Some(hint.into());
        self.auto_fixable = auto_fixable;
        self
    }
}

/// Health check category
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CheckCategory {
    System,
    Packages,
    Languages,
    Network,
    Storage,
    Security,
    Configuration,
    Cache,
    Repository,
    USB,
    Binary,
    Shell,
}

impl CheckCategory {
    pub fn display_name(&self) -> &'static str {
        match self {
            CheckCategory::System => "System",
            CheckCategory::Packages => "Package Management",
            CheckCategory::Languages => "Language Versions",
            CheckCategory::Network => "Network",
            CheckCategory::Storage => "Storage",
            CheckCategory::Security => "Security",
            CheckCategory::Configuration => "Configuration",
            CheckCategory::Cache => "Cache",
            CheckCategory::Repository => "Repositories",
            CheckCategory::USB => "USB Devices",
            CheckCategory::Binary => "Binary Tools",
            CheckCategory::Shell => "Shell Integration",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            CheckCategory::System => "🖥️",
            CheckCategory::Packages => "📦",
            CheckCategory::Languages => "🔤",
            CheckCategory::Network => "🌐",
            CheckCategory::Storage => "💾",
            CheckCategory::Security => "🔐",
            CheckCategory::Configuration => "⚙️",
            CheckCategory::Cache => "💿",
            CheckCategory::Repository => "🗄️",
            CheckCategory::USB => "💾",
            CheckCategory::Binary => "⚙️",
            CheckCategory::Shell => "🐚",
        }
    }
}

/// Health check result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthReport {
    pub timestamp: jiff::Timestamp,
    pub system_info: SystemInfo,
    pub findings: Vec<Finding>,
    pub stats: HealthStats,
    pub recommendations: Vec<String>,
}

impl HealthReport {
    pub fn new(system_info: SystemInfo) -> Self {
        Self {
            timestamp: jiff::Timestamp::now(),
            system_info,
            findings: Vec::new(),
            stats: HealthStats::default(),
            recommendations: Vec::new(),
        }
    }

    pub fn add_finding(&mut self, finding: Finding) {
        // Update stats
        match finding.severity {
            Severity::Ok => self.stats.ok_count += 1,
            Severity::Info => self.stats.info_count += 1,
            Severity::Warning => self.stats.warning_count += 1,
            Severity::Error => self.stats.error_count += 1,
            Severity::Critical => self.stats.critical_count += 1,
        }

        if finding.auto_fixable {
            self.stats.fixable_count += 1;
        }

        self.findings.push(finding);
    }

    pub fn overall_status(&self) -> Severity {
        if self.stats.critical_count > 0 {
            Severity::Critical
        } else if self.stats.error_count > 0 {
            Severity::Error
        } else if self.stats.warning_count > 0 {
            Severity::Warning
        } else if self.stats.info_count > 0 {
            Severity::Info
        } else {
            Severity::Ok
        }
    }

    pub fn generate_recommendations(&mut self) {
        let mut recommendations = Vec::new();

        // Check for critical issues
        if self.stats.critical_count > 0 {
            recommendations.push(format!(
                "🔴 {} critical issues found - immediate attention required",
                self.stats.critical_count
            ));
        }

        // Check for errors
        if self.stats.error_count > 0 {
            recommendations.push(format!(
                "❌ {} errors found - should be fixed soon",
                self.stats.error_count
            ));
        }

        // Check for fixable issues
        if self.stats.fixable_count > 0 {
            recommendations.push(format!(
                "🔧 {} issues can be auto-fixed with 'pkmgr doctor --fix'",
                self.stats.fixable_count
            ));
        }

        // Storage recommendations
        let storage_issues: Vec<_> = self
            .findings
            .iter()
            .filter(|f| f.category == "Storage" && f.severity >= Severity::Warning)
            .collect();

        if !storage_issues.is_empty() {
            recommendations.push("💾 Consider cleaning cache with 'pkmgr cache clean'".to_string());
        }

        // Security recommendations
        let security_issues: Vec<_> = self
            .findings
            .iter()
            .filter(|f| f.category == "Security" && f.severity >= Severity::Warning)
            .collect();

        if !security_issues.is_empty() {
            recommendations.push(
                "🔐 Security issues detected - review and update keys/certificates".to_string(),
            );
        }

        // Update recommendations
        let package_updates: Vec<_> = self
            .findings
            .iter()
            .filter(|f| f.name.contains("updates available"))
            .collect();

        if !package_updates.is_empty() {
            recommendations
                .push("📦 Package updates available - run 'pkmgr update all'".to_string());
        }

        self.recommendations = recommendations;
    }
}

/// System information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os: String,
    pub distribution: String,
    pub version: String,
    pub kernel: String,
    pub architecture: String,
    pub hostname: String,
    pub uptime: String,
    pub cpu_count: usize,
    pub memory_total: u64,
    pub memory_available: u64,
    pub disk_total: u64,
    pub disk_available: u64,
    pub pkmgr_version: String,
}

impl SystemInfo {
    pub fn gather() -> Result<Self> {
        let platform = crate::core::platform::Platform::detect()?;

        // Get system info
        let hostname = hostname::get()?.to_string_lossy().to_string();

        // Get uptime
        #[cfg(unix)]
        let uptime = {
            let _info = sys_info::loadavg()?;
            format_uptime(sys_info::boottime()?.tv_sec as u64)
        };
        #[cfg(not(unix))]
        let uptime = "unknown".to_string();

        // Get CPU count
        let cpu_count = num_cpus::get();

        // Get memory info
        let (memory_total, memory_available) = get_memory_info()?;

        // Get disk info
        let (disk_total, disk_available) = get_disk_info("/")?;

        Ok(Self {
            os: platform.platform.to_string(),
            distribution: platform
                .distribution
                .unwrap_or_else(|| "Unknown".to_string()),
            version: platform.version.unwrap_or_else(|| "Unknown".to_string()),
            kernel: detect_kernel_release(),
            architecture: platform.architecture.to_string(),
            hostname,
            uptime,
            cpu_count,
            memory_total,
            memory_available,
            disk_total,
            disk_available,
            pkmgr_version: env!("CARGO_PKG_VERSION").to_string(),
        })
    }
}

fn detect_kernel_release() -> String {
    #[cfg(unix)]
    {
        Command::new("uname")
            .arg("-r")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .and_then(|output| parse_kernel_release(&output))
            .unwrap_or_else(|| "Unknown".to_string())
    }
    #[cfg(not(unix))]
    {
        "Unknown".to_string()
    }
}

fn parse_kernel_release(output: &str) -> Option<String> {
    let release = output.lines().next()?.trim();
    if release.is_empty() || release.chars().any(char::is_control) {
        None
    } else {
        Some(release.to_string())
    }
}

/// Health check statistics
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HealthStats {
    pub ok_count: usize,
    pub info_count: usize,
    pub warning_count: usize,
    pub error_count: usize,
    pub critical_count: usize,
    pub fixable_count: usize,
}

impl HealthStats {
    pub fn total(&self) -> usize {
        self.ok_count
            + self.info_count
            + self.warning_count
            + self.error_count
            + self.critical_count
    }

    pub fn has_issues(&self) -> bool {
        self.warning_count > 0 || self.error_count > 0 || self.critical_count > 0
    }
}

/// Format uptime from seconds
fn format_uptime(seconds: u64) -> String {
    crate::format::duration(std::time::Duration::from_secs(seconds))
}

/// Get memory information
fn get_memory_info() -> Result<(u64, u64)> {
    #[cfg(unix)]
    {
        let mem_info = sys_info::mem_info()?;
        Ok((mem_info.total * 1024, mem_info.avail * 1024))
    }
    #[cfg(not(unix))]
    {
        Ok((0, 0))
    }
}

/// Get disk information
fn get_disk_info(path: &str) -> Result<(u64, u64)> {
    #[cfg(unix)]
    {
        let stat = fs2::statvfs(path)?;
        Ok((stat.total_space(), stat.available_space()))
    }
    #[cfg(not(unix))]
    {
        Ok((0, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_system_info() -> SystemInfo {
        SystemInfo {
            os: "Linux".to_string(),
            distribution: "Example Linux".to_string(),
            version: "1".to_string(),
            kernel: "6.1".to_string(),
            architecture: "x86_64".to_string(),
            hostname: "host".to_string(),
            uptime: "1 hour".to_string(),
            cpu_count: 4,
            memory_total: 1024,
            memory_available: 512,
            disk_total: 2048,
            disk_available: 1024,
            pkmgr_version: "1.0.0".to_string(),
        }
    }

    #[test]
    fn severity_and_category_metadata_are_stable() {
        let severities = [
            (Severity::Ok, "✅", "green"),
            (Severity::Info, "ℹ️", "blue"),
            (Severity::Warning, "⚠️", "yellow"),
            (Severity::Error, "❌", "red"),
            (Severity::Critical, "🔴", "red bold"),
        ];
        for (severity, emoji, color) in severities {
            assert_eq!(severity.emoji(), emoji);
            assert_eq!(severity.color(), color);
        }

        let categories = [
            (CheckCategory::System, "System"),
            (CheckCategory::Packages, "Package Management"),
            (CheckCategory::Languages, "Language Versions"),
            (CheckCategory::Network, "Network"),
            (CheckCategory::Storage, "Storage"),
            (CheckCategory::Security, "Security"),
            (CheckCategory::Configuration, "Configuration"),
            (CheckCategory::Cache, "Cache"),
            (CheckCategory::Repository, "Repositories"),
            (CheckCategory::USB, "USB Devices"),
            (CheckCategory::Binary, "Binary Tools"),
            (CheckCategory::Shell, "Shell Integration"),
        ];
        for (category, display_name) in categories {
            assert_eq!(category.display_name(), display_name);
            assert!(!category.emoji().is_empty());
        }
    }

    #[test]
    fn findings_preserve_optional_details_and_fixability() {
        let finding = Finding::new("Storage", "Disk Space", Severity::Warning, "Low space")
            .with_details("Only 10% remains")
            .with_fix("Remove unused files", true);

        assert_eq!(finding.category, "Storage");
        assert_eq!(finding.name, "Disk Space");
        assert_eq!(finding.message, "Low space");
        assert_eq!(finding.details.as_deref(), Some("Only 10% remains"));
        assert_eq!(finding.fix_hint.as_deref(), Some("Remove unused files"));
        assert!(finding.auto_fixable);
    }

    #[test]
    fn health_report_counts_findings_and_chooses_highest_status() {
        let mut report = HealthReport::new(sample_system_info());
        assert_eq!(report.overall_status(), Severity::Ok);
        report.add_finding(Finding::new("System", "CPU", Severity::Ok, "Ready"));
        report.add_finding(Finding::new("Network", "DNS", Severity::Info, "Available"));
        report.add_finding(
            Finding::new("Storage", "Disk Space", Severity::Warning, "Low")
                .with_fix("Clean cache", true),
        );
        report.add_finding(Finding::new(
            "Packages",
            "Database",
            Severity::Error,
            "Broken",
        ));

        assert_eq!(report.overall_status(), Severity::Error);
        assert_eq!(report.stats.total(), 4);
        assert_eq!(report.stats.ok_count, 1);
        assert_eq!(report.stats.info_count, 1);
        assert_eq!(report.stats.warning_count, 1);
        assert_eq!(report.stats.error_count, 1);
        assert_eq!(report.stats.fixable_count, 1);
        assert!(report.stats.has_issues());

        report.add_finding(Finding::new(
            "Security",
            "Boot",
            Severity::Critical,
            "Unsafe",
        ));
        assert_eq!(report.overall_status(), Severity::Critical);
    }

    #[test]
    fn recommendations_cover_critical_fixable_storage_security_and_updates() {
        let mut report = HealthReport::new(sample_system_info());
        report.add_finding(
            Finding::new("Storage", "Disk", Severity::Warning, "Low").with_fix("Clean cache", true),
        );
        report.add_finding(Finding::new(
            "Security",
            "Certificates",
            Severity::Error,
            "Expired",
        ));
        report.add_finding(Finding::new(
            "Packages",
            "updates available",
            Severity::Info,
            "Updates exist",
        ));
        report.add_finding(Finding::new(
            "System",
            "Kernel",
            Severity::Critical,
            "Unsupported",
        ));
        report.generate_recommendations();

        assert_eq!(report.recommendations.len(), 6);
        assert!(
            report
                .recommendations
                .iter()
                .any(|item| item.contains("critical"))
        );
        assert!(
            report
                .recommendations
                .iter()
                .any(|item| item.contains("auto-fixed"))
        );
        assert!(
            report
                .recommendations
                .iter()
                .any(|item| item.contains("cache clean"))
        );
        assert!(
            report
                .recommendations
                .iter()
                .any(|item| item.contains("Security issues"))
        );
        assert!(
            report
                .recommendations
                .iter()
                .any(|item| item.contains("updates available"))
        );

        report.findings.clear();
        report.stats = HealthStats::default();
        report.generate_recommendations();
        assert!(report.recommendations.is_empty());
    }

    #[test]
    fn health_stats_treat_info_as_non_issue() {
        let stats = HealthStats {
            info_count: 2,
            ..HealthStats::default()
        };
        assert_eq!(stats.total(), 2);
        assert!(!stats.has_issues());
        assert!(
            HealthStats {
                warning_count: 1,
                ..HealthStats::default()
            }
            .has_issues()
        );
    }

    #[test]
    fn uptime_format_uses_the_largest_nonzero_unit() {
        assert_eq!(format_uptime(0), "0 seconds");
        assert_eq!(format_uptime(3599), "59 minutes 59 seconds");
        assert_eq!(format_uptime(3600 + 120), "1 hour 2 minutes");
        assert_eq!(format_uptime(86400 + 7200), "1 day 2 hours");
    }

    #[test]
    fn kernel_release_parser_trims_output_and_rejects_empty_or_control_data() {
        assert_eq!(
            parse_kernel_release("6.8.0-test\n"),
            Some("6.8.0-test".to_string())
        );
        assert_eq!(
            parse_kernel_release("  6.8.0-test  \nother"),
            Some("6.8.0-test".to_string())
        );
        assert_eq!(parse_kernel_release("\n"), None);
        assert_eq!(parse_kernel_release("6.8\u{7f}"), None);
    }
}
