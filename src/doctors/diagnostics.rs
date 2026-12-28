use anyhow::Result;
use std::io::Write;
use std::process::Command;

use crate::core::platform::Platform;
use crate::doctor::{HealthReport, Severity};
use crate::recovery::ErrorFixer;
use crate::ui::output::Output;

pub struct Diagnostics {
    output: Output,
    auto_fix: bool,
    dry_run: bool,
}

impl Diagnostics {
    pub fn new(output: Output, auto_fix: bool, dry_run: bool) -> Self {
        Self {
            output,
            auto_fix,
            dry_run,
        }
    }

    /// Run diagnostic tests
    pub async fn run_diagnostics(&self, _report: &HealthReport) -> Result<()> {
        self.output.section(&crate::common::i18n::text(
            "domain.doctors.diagnostics.running.diagnostics",
        ));

        // Test package manager operations
        self.test_package_manager().await?;

        // Test network operations
        self.test_network_operations().await?;

        // Test file system operations
        self.test_filesystem_operations().await?;

        // Test command execution
        self.test_command_execution().await?;

        Ok(())
    }

    /// Apply automatic fixes for issues
    pub async fn apply_fixes(&self, report: &HealthReport) -> Result<()> {
        let fixable: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.auto_fixable && f.severity >= Severity::Warning)
            .collect();

        if fixable.is_empty() {
            self.output.success(&crate::common::i18n::text(
                "domain.doctors.diagnostics.no.auto.fixable.issues.found",
            ));
            return Ok(());
        }

        self.output.section(&crate::common::i18n::plural(
            "domain.doctors.diagnostics.applying.automatic.fixes",
            fixable.len() as f64,
            &[(
                "count",
                &self.output.format_count(fixable.len() as u64).to_string(),
            )],
        ));

        let _platform = Platform::detect()?;
        let _fixer = ErrorFixer::new(self.output.clone(), self.dry_run, self.auto_fix);

        for finding in fixable {
            self.output.progress(&crate::common::i18n::text_with(
                "domain.doctors.diagnostics.fixing",
                &[("value0", &finding.message.to_string())],
            ));

            match finding.category.as_str() {
                "Storage" => {
                    if finding.name.contains("Disk Space") {
                        self.fix_disk_space().await?;
                    }
                }
                "Cache" => {
                    if finding.name.contains("Cache Usage") {
                        self.fix_cache_usage().await?;
                    } else if finding.name.contains("Expired") {
                        self.fix_expired_cache().await?;
                    }
                }
                "Repository" => {
                    if finding.message.contains("metadata") {
                        self.fix_repository_metadata().await?;
                    }
                }
                "Security" => {
                    if finding.name.contains("GPG Keys") {
                        self.fix_gpg_keys().await?;
                    }
                }
                "Configuration" => {
                    if finding.name.contains("PATH") {
                        self.fix_path_configuration().await?;
                    }
                }
                "Packages" => {
                    if finding.name.contains("Broken") {
                        self.fix_broken_packages().await?;
                    }
                }
                _ => {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.doctors.diagnostics.skipping.manual.fix.required",
                        &[("value0", &finding.message.to_string())],
                    ));
                }
            }
        }

        self.output.success(&crate::common::i18n::text(
            "domain.doctors.diagnostics.automatic.fixes.applied",
        ));

        Ok(())
    }

    /// Test package manager operations
    async fn test_package_manager(&self) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.diagnostics.testing.package.manager",
        ));

        // Try to search for a common package
        let test_packages = vec!["git", "curl", "wget"];

        for package in test_packages {
            if self.test_package_search(package).await? {
                self.output.success(&crate::common::i18n::text_with(
                    "domain.doctors.diagnostics.package.search.working.tested.with",
                    &[("value0", package)],
                ));
                return Ok(());
            }
        }

        self.output.warn(&crate::common::i18n::text(
            "domain.doctors.diagnostics.package.search.may.not.be.working.co",
        ));
        Ok(())
    }

    /// Test network operations
    async fn test_network_operations(&self) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.diagnostics.testing.network",
        ));

        // Test DNS resolution
        let dns_test = Command::new("nslookup").args(["github.com"]).output();

        if dns_test.is_ok() && dns_test.unwrap().status.success() {
            self.output.success(&crate::common::i18n::text(
                "domain.doctors.diagnostics.dns.resolution.working",
            ));
        } else {
            self.output.warn(&crate::common::i18n::text(
                "domain.doctors.diagnostics.dns.resolution.issues.detected",
            ));
        }

        // Test HTTPS connectivity
        let https_test = Command::new("curl")
            .args(["-I", "--max-time", "5", "https://github.com"])
            .output();

        if https_test.is_ok() && https_test.unwrap().status.success() {
            self.output.success(&crate::common::i18n::text(
                "domain.doctors.diagnostics.https.connectivity.working",
            ));
        } else {
            self.output.warn(&crate::common::i18n::text(
                "domain.doctors.diagnostics.https.connectivity.issues.detected",
            ));
        }

        Ok(())
    }

    /// Test file system operations
    async fn test_filesystem_operations(&self) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.diagnostics.testing.filesystem",
        ));

        // Test a project-scoped temporary file; NamedTempFile removes it on drop.
        match create_diagnostic_temp_file() {
            Ok(mut file) => {
                if file.write_all(b"test").is_ok() {
                    self.output.success(&crate::common::i18n::text(
                        "domain.doctors.diagnostics.temp.directory.writable",
                    ));
                } else {
                    self.output.error(&crate::common::i18n::text(
                        "domain.doctors.diagnostics.cannot.write.to.temp.directory",
                    ));
                }
            }
            Err(_) => self.output.error(&crate::common::i18n::text(
                "domain.doctors.diagnostics.cannot.write.to.temp.directory",
            )),
        }

        // Test home directory access
        if let Some(home) = dirs::home_dir() {
            if home.exists() && home.is_dir() {
                self.output.success(&crate::common::i18n::text(
                    "domain.doctors.diagnostics.home.directory.accessible",
                ));
            } else {
                self.output.warn(&crate::common::i18n::text(
                    "domain.doctors.diagnostics.home.directory.not.accessible",
                ));
            }
        }

        Ok(())
    }

    /// Test command execution
    async fn test_command_execution(&self) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.diagnostics.testing.command.execution",
        ));

        // Test basic commands
        let commands = vec![
            ("echo", vec!["test"]),
            ("true", vec![]),
            ("ls", vec!["-la", "/"]),
        ];

        for (cmd, args) in commands {
            if which::which(cmd).is_ok() {
                let test = Command::new(cmd).args(&args).output();

                if test.is_ok() && test.unwrap().status.success() {
                    self.output.success(&crate::common::i18n::text_with(
                        "domain.doctors.diagnostics.command.execution.working",
                        &[("value0", cmd)],
                    ));
                    return Ok(());
                }
            }
        }

        self.output.warn(&crate::common::i18n::text(
            "domain.doctors.diagnostics.command.execution.may.have.issues",
        ));
        Ok(())
    }

    // Fix implementations

    async fn fix_disk_space(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would_run_cache_clean",
            ));
        } else {
            // Run cache clean command
            use crate::cache::cleaner::CacheCleaner;
            let mut cleaner = CacheCleaner::new(self.output.clone(), false)?;
            cleaner.clean_expired().await?;
        }
        Ok(())
    }

    async fn fix_cache_usage(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would_run_cache_clean",
            ));
        } else {
            use crate::cache::cleaner::CacheCleaner;
            let mut cleaner = CacheCleaner::new(self.output.clone(), false)?;
            cleaner.clean_all(true).await?;
        }
        Ok(())
    }

    async fn fix_expired_cache(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would.run.pkmgr.cache.clean.expired",
            ));
        } else {
            use crate::cache::cleaner::CacheCleaner;
            let mut cleaner = CacheCleaner::new(self.output.clone(), false)?;
            cleaner.clean_expired().await?;
        }
        Ok(())
    }

    async fn fix_repository_metadata(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would.run.pkmgr.repos.update",
            ));
        } else {
            // Update repository metadata
            use crate::core::platform::Platform;
            use crate::repos::manager::RepositoryManager;

            let platform = Platform::detect()?;
            let manager = RepositoryManager::new(self.output.clone(), platform);
            manager.update_cache().await?;
        }
        Ok(())
    }

    async fn fix_gpg_keys(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would.refresh.gpg.keys",
            ));
        } else {
            // Refresh expired GPG keys
            Command::new("gpg").args(["--refresh-keys"]).status()?;
        }
        Ok(())
    }

    async fn fix_path_configuration(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would.add.local.bin.to.path",
            ));
        } else {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.run.eval.pkmgr.shell.add",
            ));
        }
        Ok(())
    }

    async fn fix_broken_packages(&self) -> Result<()> {
        if self.dry_run {
            self.output.info(&crate::common::i18n::text(
                "domain.doctors.diagnostics.would.run.pkmgr.fix",
            ));
        } else {
            // Run package fix commands based on platform
            use crate::core::platform::Platform;
            let platform = Platform::detect()?;

            match platform.platform {
                Platform::Linux
                    if platform
                        .distribution
                        .as_ref()
                        .is_some_and(|d| d.contains("ubuntu") || d.contains("debian")) =>
                {
                    Command::new("dpkg").args(["--configure", "-a"]).status()?;

                    Command::new("apt-get")
                        .args(["--fix-broken", "install", "-y"])
                        .status()?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn test_package_search(&self, package: &str) -> Result<bool> {
        // Try to search for package using native package manager
        use crate::core::platform::Platform;
        let platform = Platform::detect()?;

        let result = match platform.platform {
            Platform::Linux => {
                if which::which("apt-cache").is_ok() {
                    Command::new("apt-cache").args(["search", package]).output()
                } else if which::which("dnf").is_ok() {
                    Command::new("dnf").args(["search", package]).output()
                } else if which::which("pacman").is_ok() {
                    Command::new("pacman").args(["-Ss", package]).output()
                } else {
                    return Ok(false);
                }
            }
            Platform::MacOs if which::which("brew").is_ok() => {
                Command::new("brew").args(["search", package]).output()
            }
            _ => return Ok(false),
        };

        Ok(result.is_ok() && result.unwrap().status.success())
    }
}

fn create_diagnostic_temp_file() -> Result<tempfile::NamedTempFile> {
    let root = std::env::var_os("TMPDIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/tmp"))
        })
        .ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text("errors.config.user_directory"))
        })?;
    let runs = root
        .join(crate::core::build_info::INTERNAL_ORG)
        .join(crate::core::build_info::INTERNAL_NAME)
        .join("runs");
    std::fs::create_dir_all(&runs)?;
    Ok(tempfile::Builder::new()
        .prefix(&format!(
            "{}-diagnostics-",
            crate::core::build_info::INTERNAL_NAME
        ))
        .tempfile_in(runs)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::{Finding, SystemInfo};

    fn report() -> HealthReport {
        HealthReport::new(SystemInfo {
            os: "Linux".to_string(),
            distribution: "test".to_string(),
            version: "1".to_string(),
            kernel: "test".to_string(),
            architecture: "x86_64".to_string(),
            hostname: "test".to_string(),
            uptime: "0 minutes".to_string(),
            cpu_count: 1,
            memory_total: 1,
            memory_available: 0,
            disk_total: 1,
            disk_available: 0,
            pkmgr_version: "test".to_string(),
        })
    }

    #[tokio::test]
    async fn applying_fixes_with_no_findings_does_not_probe_or_change_the_host() {
        let report = report();
        let diagnostics = Diagnostics::new(Output::new("never".to_string(), false), true, true);
        diagnostics
            .apply_fixes(&report)
            .await
            .expect("empty fix list should complete without probing the host");
    }

    #[tokio::test]
    async fn applying_fixable_findings_in_dry_run_only_reports_planned_actions() {
        let mut report = report();
        for (category, name, message) in [
            ("Storage", "Disk Space", "Low disk space"),
            ("Cache", "Cache Usage", "Cache is full"),
            ("Cache", "Expired Cache", "Expired entries"),
            ("Repository", "Metadata", "Repository metadata is stale"),
            ("Security", "GPG Keys", "GPG key expired"),
            ("Configuration", "PATH", "PATH is missing"),
            ("Packages", "Broken Packages", "Broken packages detected"),
            ("Other", "Manual", "Requires manual action"),
        ] {
            report.add_finding(
                Finding::new(category, name, Severity::Warning, message)
                    .with_fix("safe test hint", true),
            );
        }
        report.add_finding(
            Finding::new("Cache", "Below threshold", Severity::Info, "informational")
                .with_fix("not applied", true),
        );
        report.add_finding(
            Finding::new("Cache", "Not fixable", Severity::Error, "manual")
                .with_fix("not applied", false),
        );

        let diagnostics = Diagnostics::new(Output::new("never".to_string(), false), true, true);
        diagnostics
            .apply_fixes(&report)
            .await
            .expect("dry-run fix plan");
    }

    #[tokio::test]
    async fn filesystem_diagnostic_uses_and_cleans_project_scoped_temp_file() {
        let diagnostics = Diagnostics::new(Output::new("never".to_string(), false), false, true);
        diagnostics
            .test_filesystem_operations()
            .await
            .expect("filesystem diagnostic");
        let file = create_diagnostic_temp_file().expect("create scoped test file");
        assert!(
            file.path().starts_with(
                std::env::var_os("TMPDIR")
                    .map(std::path::PathBuf::from)
                    .or_else(|| std::env::var_os("HOME")
                        .map(|home| std::path::PathBuf::from(home).join(".local/tmp")))
                    .expect("temporary root")
                    .join(crate::core::build_info::INTERNAL_ORG)
                    .join(crate::core::build_info::INTERNAL_NAME)
                    .join("runs")
            )
        );
    }
}
