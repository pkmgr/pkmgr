use anyhow::Result;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::cache::manager::CacheManager;
use crate::core::platform::{Architecture, Platform, PlatformInfo};
use crate::doctor::{Finding, HealthReport, Severity, SystemInfo};
use crate::repos::manager::RepositoryManager;
use crate::ui::output::Output;

pub struct HealthChecker {
    platform: PlatformInfo,
    output: Output,
    auto_fix: bool,
}

impl HealthChecker {
    pub fn new(output: Output, auto_fix: bool) -> Result<Self> {
        let platform = Platform::detect()?;
        Ok(Self {
            platform,
            output,
            auto_fix,
        })
    }

    /// Run all health checks
    pub async fn check_all(&self) -> Result<HealthReport> {
        if self.auto_fix {
            anyhow::bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.doctors.checker.automated.repairs.are.not.supported.by.the.health.check"
                )
            )
        }
        self.output.section(&crate::common::i18n::text(
            "domain.doctors.checker.running.system.health.checks",
        ));

        let system_info = SystemInfo::gather()?;
        let mut report = HealthReport::new(system_info);

        // Run checks in order of importance
        self.check_system(&mut report).await?;
        self.check_packages(&mut report).await?;
        self.check_storage(&mut report).await?;
        self.check_network(&mut report).await?;
        self.check_security(&mut report).await?;
        self.check_repositories(&mut report).await?;
        self.check_languages(&mut report).await?;
        self.check_cache(&mut report).await?;
        self.check_configuration(&mut report).await?;
        self.check_shell(&mut report).await?;

        // Generate recommendations
        report.generate_recommendations();

        Ok(report)
    }

    /// Run package-specific health checks
    pub async fn check_packages_only(&self) -> Result<HealthReport> {
        let system_info = SystemInfo::gather()?;
        let mut report = HealthReport::new(system_info);

        self.check_packages(&mut report).await?;
        self.check_repositories(&mut report).await?;

        report.generate_recommendations();
        Ok(report)
    }

    /// Run USB-specific health checks
    pub async fn check_usb_only(&self) -> Result<HealthReport> {
        let system_info = SystemInfo::gather()?;
        let mut report = HealthReport::new(system_info);

        self.check_usb_devices(&mut report).await?;

        report.generate_recommendations();
        Ok(report)
    }

    /// Run security-specific health checks
    pub async fn check_security_only(&self) -> Result<HealthReport> {
        let system_info = SystemInfo::gather()?;
        let mut report = HealthReport::new(system_info);

        self.check_security(&mut report).await?;

        report.generate_recommendations();
        Ok(report)
    }

    /// Check system basics
    async fn check_system(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.system",
        ));

        // Check OS support
        let supported_os = matches!(
            self.platform.platform,
            Platform::Linux | Platform::MacOs | Platform::Windows
        );
        if supported_os {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.system"),
                crate::common::i18n::text("domain.doctors.checker.name.os.support"),
                Severity::Ok,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.operating.system.is.supported",
                    &[("value0", &format!("{:?}", self.platform.platform))],
                ),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.system"),
                    crate::common::i18n::text("domain.doctors.checker.name.os.support"),
                    Severity::Warning,
                    crate::common::i18n::text_with(
                        "domain.doctors.checker.message.operating.system.has.limited.support",
                        &[("value0", &format!("{:?}", self.platform.platform))],
                    ),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.some.features.may.not.work.correctly",
                )),
            );
        }

        // Check architecture
        let supported_arch = matches!(
            self.platform.architecture,
            Architecture::X86_64 | Architecture::Aarch64
        );
        if supported_arch {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.system"),
                crate::common::i18n::text("domain.doctors.checker.name.architecture"),
                Severity::Ok,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.architecture.is.supported",
                    &[("value0", &format!("{:?}", self.platform.architecture))],
                ),
            ));
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.system"),
                crate::common::i18n::text("domain.doctors.checker.name.architecture"),
                Severity::Warning,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.architecture.has.limited.support",
                    &[("value0", &format!("{:?}", self.platform.architecture))],
                ),
            ));
        }

        // Check uptime (warn if just rebooted)
        if report.system_info.uptime.contains("minutes")
            && !report.system_info.uptime.contains("hours")
        {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.system"),
                    crate::common::i18n::text("domain.doctors.checker.name.recent.reboot"),
                    Severity::Info,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.system.was.recently.rebooted",
                    ),
                )
                .with_details(crate::common::i18n::text_with(
                    "domain.doctors.checker.details.uptime",
                    &[("value0", &report.system_info.uptime.to_string())],
                )),
            );
        }

        // Check CPU
        if report.system_info.cpu_count < 2 {
            report.add_finding(
                Finding::new(crate::common::i18n::text("domain.doctors.checker.category.system"), crate::common::i18n::text("domain.doctors.checker.name.cpu.cores"), Severity::Warning, crate::common::i18n::text("domain.doctors.checker.message.system.has.limited.cpu.cores"), )
                .with_details(crate::common::i18n::text("domain.doctors.checker.details.performance.may.be.impacted.for.parallel.operation")),
            );
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.system"),
                crate::common::i18n::text("domain.doctors.checker.name.cpu.cores"),
                Severity::Ok,
                crate::common::i18n::plural(
                    "domain.doctors.checker.message.cpu.cores.available",
                    report.system_info.cpu_count as f64,
                    &[(
                        "count",
                        &self
                            .output
                            .format_count(report.system_info.cpu_count as u64)
                            .to_string(),
                    )],
                ),
            ));
        }

        // Check memory
        let memory_available_gb = report.system_info.memory_available / (1024 * 1024 * 1024);

        if memory_available_gb < 1 {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.system"),
                    crate::common::i18n::text("domain.doctors.checker.name.memory"),
                    Severity::Warning,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.low.available.memory",
                    ),
                )
                .with_details(crate::common::i18n::text_with(
                    "domain.doctors.checker.details.available.of.total",
                    &[
                        (
                            "value0",
                            &self
                                .output
                                .format_size(report.system_info.memory_available)
                                .to_string(),
                        ),
                        (
                            "value1",
                            &self
                                .output
                                .format_size(report.system_info.memory_total)
                                .to_string(),
                        ),
                    ],
                ))
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.close.unnecessary.applications.to.free.memory",
                    ),
                    false,
                ),
            );
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.system"),
                crate::common::i18n::text("domain.doctors.checker.name.memory"),
                Severity::Ok,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.memory.available",
                    &[(
                        "value0",
                        &self
                            .output
                            .format_size(report.system_info.memory_available)
                            .to_string(),
                    )],
                ),
            ));
        }

        Ok(())
    }

    /// Check package managers
    async fn check_packages(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.package.management",
        ));

        // Check for package manager
        let pm_check = match self.platform.platform {
            Platform::Linux => self.check_linux_package_manager(),
            Platform::MacOs => self.check_macos_package_manager(),
            Platform::Windows => self.check_windows_package_manager(),
            _ => Ok(None),
        };

        if let Ok(Some(pm_name)) = pm_check {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.packages"),
                crate::common::i18n::text("domain.doctors.checker.name.package.manager"),
                Severity::Ok,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.is.available",
                    &[("value0", &pm_name.to_string())],
                ),
            ));

            // Check for updates
            self.check_package_updates(report, &pm_name).await?;

            // Check for broken packages
            self.check_broken_packages(report, &pm_name).await?;

            // Check for held packages
            self.check_held_packages(report, &pm_name).await?;
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.packages"),
                    crate::common::i18n::text("domain.doctors.checker.name.package.manager"),
                    Severity::Critical,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.no.package.manager.detected",
                    ),
                )
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.install.a.supported.package.manager",
                    ),
                    false,
                ),
            );
        }

        Ok(())
    }

    /// Check storage
    async fn check_storage(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.storage",
        ));

        // Check disk space
        let disk_available = report.system_info.disk_available;
        let disk_total = report.system_info.disk_total;
        let disk_usage_percent = if disk_total > 0 {
            ((disk_total.saturating_sub(disk_available) as f64 / disk_total as f64) * 100.0).round()
                as u8
        } else {
            0
        };

        let severity = if disk_available < 1024_u64.pow(3) {
            Severity::Critical
        } else if disk_available < 5 * 1024_u64.pow(3) {
            Severity::Error
        } else if disk_available < 10 * 1024_u64.pow(3) {
            Severity::Warning
        } else {
            Severity::Ok
        };

        let message = if severity == Severity::Ok {
            crate::common::i18n::text_with(
                "domain.doctors.checker.message.disk_space_available",
                &[(
                    "available",
                    &self.output.format_size(report.system_info.disk_available),
                )],
            )
        } else {
            crate::common::i18n::text_with(
                "domain.doctors.checker.message.low_disk_space",
                &[
                    (
                        "available",
                        &self.output.format_size(report.system_info.disk_available),
                    ),
                    ("used_percent", &disk_usage_percent.to_string()),
                ],
            )
        };

        let mut finding = Finding::new(
            crate::common::i18n::text("domain.doctors.checker.category.storage"),
            crate::common::i18n::text("domain.doctors.checker.name.disk.space"),
            severity.clone(),
            message,
        );

        if severity != Severity::Ok {
            finding = finding
                .with_details(crate::common::i18n::text_with(
                    "domain.doctors.checker.details.of.total",
                    &[
                        (
                            "value0",
                            &self.output.format_size(disk_available).to_string(),
                        ),
                        ("value1", &self.output.format_size(disk_total).to_string()),
                    ],
                ))
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.run.pkmgr.cache.clean.to.free.space",
                    ),
                    true,
                );
        }

        report.add_finding(finding);

        // Check temp directory
        self.check_temp_directory(report).await?;

        Ok(())
    }

    /// Check network connectivity
    async fn check_network(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.network",
        ));

        // Check DNS resolution
        let dns_check = Command::new("nslookup").args(["github.com"]).output();

        if dns_check.is_ok() && dns_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.network"),
                crate::common::i18n::text("domain.doctors.checker.name.dns.resolution"),
                Severity::Ok,
                crate::common::i18n::text("domain.doctors.checker.message.dns.resolution.working"),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.network"),
                    crate::common::i18n::text("domain.doctors.checker.name.dns.resolution"),
                    Severity::Error,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.dns.resolution.failing",
                    ),
                )
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.check.network.settings.and.dns.configuration",
                    ),
                    false,
                ),
            );
        }

        // Check internet connectivity
        let ping_check = Command::new("ping")
            .args(["-c", "1", "-W", "2", "8.8.8.8"])
            .output();

        if ping_check.is_ok() && ping_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.network"),
                crate::common::i18n::text("domain.doctors.checker.name.internet.connectivity"),
                Severity::Ok,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.internet.connection.available",
                ),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.network"),
                    crate::common::i18n::text("domain.doctors.checker.name.internet.connectivity"),
                    Severity::Warning,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.internet.connection.issues.detected",
                    ),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.package.downloads.may.fail",
                )),
            );
        }

        // Check proxy settings
        if std::env::var("HTTP_PROXY").is_ok() || std::env::var("HTTPS_PROXY").is_ok() {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.network"),
                    crate::common::i18n::text("domain.doctors.checker.name.proxy.configuration"),
                    Severity::Info,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.proxy.settings.detected",
                    ),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.using.configured.proxy.for.network.requests",
                )),
            );
        }

        Ok(())
    }

    /// Check security settings
    async fn check_security(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.security",
        ));

        // Check GPG
        let gpg_check = Command::new("gpg").arg("--version").output();

        if gpg_check.is_ok() && gpg_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.security"),
                crate::common::i18n::text("domain.doctors.checker.name.gpg_tool"),
                Severity::Ok,
                crate::common::i18n::text("domain.doctors.checker.message.gpg.is.installed"),
            ));

            // Check for expired keys
            self.check_gpg_keys(report).await?;
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.security"),
                    crate::common::i18n::text("domain.doctors.checker.name.gpg_tool"),
                    Severity::Warning,
                    crate::common::i18n::text("domain.doctors.checker.message.gpg.not.installed"),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.package.signature.verification.will.be.limited",
                ))
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.install.gpg.for.package.verification",
                    ),
                    false,
                ),
            );
        }

        // Check sudo/admin access
        self.check_privileges(report).await?;

        // Check for SSL certificates
        self.check_ssl_certs(report).await?;

        Ok(())
    }

    /// Check repositories
    async fn check_repositories(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.repositories",
        ));

        let repo_manager = RepositoryManager::new(self.output.clone(), self.platform.clone());
        let repos = match repo_manager.list() {
            Ok(repos) => repos,
            Err(error)
                if error
                    .to_string()
                    .contains("is not supported for package manager") =>
            {
                report.add_finding(
                    Finding::new(crate::common::i18n::text("domain.doctors.checker.category.repository"), crate::common::i18n::text("domain.doctors.checker.name.repository.list"), Severity::Info, crate::common::i18n::text("domain.doctors.checker.message.repository.listing.is.not.supported.on.this.platfo"), )
                    .with_details(error.to_string()),
                );
                return Ok(());
            }
            Err(error) => return Err(error),
        };

        if repos.is_empty() {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.repository"),
                    crate::common::i18n::text("domain.doctors.checker.name.repository.list"),
                    Severity::Warning,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.no.repositories.configured",
                    ),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.limited.packages.available",
                )),
            );
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.repository"),
                crate::common::i18n::text("domain.doctors.checker.name.repository.count"),
                Severity::Ok,
                crate::common::i18n::plural(
                    "domain.doctors.checker.message.repositories.configured",
                    repos.len() as f64,
                    &[(
                        "count",
                        &self.output.format_count(repos.len() as u64).to_string(),
                    )],
                ),
            ));

            // Check for outdated repos
            for repo in &repos {
                if repo.enabled
                    && let Some(last_update) = repo.metadata.last_updated
                {
                    let now = jiff::Timestamp::now();
                    let age = now - last_update;

                    let age_days = age.as_secs() / 86_400;
                    if age_days > 7 {
                        report.add_finding(
                            Finding::new(
                                crate::common::i18n::text(
                                    "domain.doctors.checker.category.repository",
                                ),
                                crate::common::i18n::text_with(
                                    "domain.doctors.checker.name.repository_item",
                                    &[("name", &repo.name)],
                                ),
                                Severity::Info,
                                crate::common::i18n::text_with(
                                    "domain.doctors.checker.message.repository.metadata.is.old",
                                    &[(
                                        "value0",
                                        &self
                                            .output
                                            .format_quantity(age_days as u64, "format.days_other")
                                            .to_string(),
                                    )],
                                ),
                            )
                            .with_fix(
                                crate::common::i18n::text(
                                    "domain.doctors.checker.fix.run_pkmgr_repos_update_refresh",
                                ),
                                true,
                            ),
                        );
                    }
                }
            }
        }

        Ok(())
    }

    /// Check language versions
    async fn check_languages(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.language.versions",
        ));

        let languages = vec![
            ("python", "python3", "--version"),
            ("node", "node", "--version"),
            ("ruby", "ruby", "--version"),
            ("go", "go", "version"),
            ("rust", "rustc", "--version"),
            ("java", "java", "-version"),
            ("php", "php", "--version"),
            ("dotnet", "dotnet", "--version"),
        ];

        for (name, cmd, arg) in languages {
            let check = Command::new(cmd).arg(arg).output();

            if check.is_ok() && check.unwrap().status.success() {
                report.add_finding(Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.languages"),
                    crate::common::i18n::text_with(
                        "domain.doctors.checker.name.language_version",
                        &[("language", name)],
                    ),
                    Severity::Ok,
                    crate::common::i18n::text_with(
                        "domain.doctors.checker.message.is.installed",
                        &[("value0", name)],
                    ),
                ));
            }
        }

        Ok(())
    }

    /// Check cache
    async fn check_cache(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.cache",
        ));

        let cache_manager = CacheManager::new(self.output.clone())?;
        let stats = cache_manager.get_stats()?;

        // Check cache size
        let severity = if stats.cache_usage_percent > 90.0 {
            Severity::Warning
        } else {
            Severity::Ok
        };

        report.add_finding(
            Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.cache"),
                crate::common::i18n::text("domain.doctors.checker.name.cache.usage"),
                severity,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.cache.using.0.of.limit",
                    &[
                        (
                            "value0",
                            &self.output.format_size(stats.total_size).to_string(),
                        ),
                        ("value1", &format!("{:.0}", stats.cache_usage_percent)),
                    ],
                ),
            )
            .with_fix(
                crate::common::i18n::text(
                    "domain.doctors.checker.fix.run.pkmgr.cache.clean.to.free.space",
                ),
                true,
            ),
        );

        // Check expired entries
        if stats.expired_entries > 0 {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.cache"),
                    crate::common::i18n::text("domain.doctors.checker.name.expired.entries"),
                    Severity::Info,
                    crate::common::i18n::plural(
                        "domain.doctors.checker.message.expired.cache.entries",
                        stats.expired_entries as f64,
                        &[(
                            "count",
                            &self
                                .output
                                .format_count(stats.expired_entries as u64)
                                .to_string(),
                        )],
                    ),
                )
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.run.pkmgr.cache.clean.expired",
                    ),
                    true,
                ),
            );
        }

        Ok(())
    }

    /// Check configuration
    async fn check_configuration(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.configuration",
        ));

        // Check config file
        let config_path = config_file_path()?;

        if config_path.exists() {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.configuration"),
                crate::common::i18n::text("domain.doctors.checker.name.config.file"),
                Severity::Ok,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.configuration.file.exists",
                ),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.configuration"),
                    crate::common::i18n::text("domain.doctors.checker.name.config.file"),
                    Severity::Info,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.using.default.configuration",
                    ),
                )
                .with_details(crate::common::i18n::text(
                    "domain.doctors.checker.details.create.config.with.pkmgr.config.set",
                )),
            );
        }

        // Check ~/.local/bin in PATH
        let path = std::env::var("PATH").unwrap_or_default();
        let local_bin = dirs::home_dir()
            .map(|h| h.join(".local").join("bin"))
            .unwrap_or_default();

        if path.contains(local_bin.to_str().unwrap_or("")) {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.configuration"),
                crate::common::i18n::text("domain.doctors.checker.name.path.configuration"),
                Severity::Ok,
                crate::common::i18n::text("domain.doctors.checker.message.local.bin.is.in.path"),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.configuration"),
                    crate::common::i18n::text("domain.doctors.checker.name.path.configuration"),
                    Severity::Warning,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.local.bin.not.in.path",
                    ),
                )
                .with_fix(
                    crate::common::i18n::text(
                        "domain.doctors.checker.fix.run.eval.pkmgr.shell.add",
                    ),
                    true,
                ),
            );
        }

        Ok(())
    }

    /// Check shell integration
    async fn check_shell(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.shell.integration",
        ));

        use crate::shell::ShellType;
        use crate::shell::detector::ShellDetector;

        let shell = ShellDetector::detect_default_shell().unwrap_or(ShellType::Unknown);

        if shell != ShellType::Unknown {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.shell"),
                crate::common::i18n::text("domain.doctors.checker.name.shell.detection"),
                Severity::Ok,
                crate::common::i18n::text_with(
                    "domain.doctors.checker.message.shell.detected",
                    &[("value0", shell.display_name())],
                ),
            ));

            // Check if integration installed
            if ShellDetector::is_integration_installed(&shell) {
                report.add_finding(Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.shell"),
                    crate::common::i18n::text("domain.doctors.checker.name.shell.integration"),
                    Severity::Ok,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.shell.integration.is.installed",
                    ),
                ));
            } else {
                report.add_finding(
                    Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.shell"),
                        crate::common::i18n::text("domain.doctors.checker.name.shell.integration"),
                        Severity::Info,
                        crate::common::i18n::text(
                            "domain.doctors.checker.message.shell.integration.not.installed",
                        ),
                    )
                    .with_fix(
                        crate::common::i18n::text(
                            "domain.doctors.checker.fix.run.eval.pkmgr.shell.load",
                        ),
                        false,
                    ),
                );
            }

            // Check if completions installed
            if ShellDetector::are_completions_installed(&shell) {
                report.add_finding(Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.shell"),
                    crate::common::i18n::text("domain.doctors.checker.name.shell.completions"),
                    Severity::Ok,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.shell.completions.are.installed",
                    ),
                ));
            } else {
                report.add_finding(
                    Finding::new(crate::common::i18n::text("domain.doctors.checker.category.shell"), crate::common::i18n::text("domain.doctors.checker.name.shell.completions"), Severity::Info, crate::common::i18n::text("domain.doctors.checker.message.shell.completions.not.installed"), )
                    .with_fix(crate::common::i18n::text("domain.doctors.checker.fix.run.eval.pkmgr.shell.init.or.write.pkmgr.shell.com"), false, ),
                );
            }
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.shell"),
                crate::common::i18n::text("domain.doctors.checker.name.shell.detection"),
                Severity::Info,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.could.not.detect.shell.type",
                ),
            ));
        }

        Ok(())
    }

    /// Check USB devices
    async fn check_usb_devices(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress(&crate::common::i18n::text(
            "domain.doctors.checker.checking.usb.devices",
        ));

        use crate::usb::device::DeviceDetector;

        let detector = DeviceDetector;
        let devices = detector.list_usb_devices()?;

        if devices.is_empty() {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.usb"),
                crate::common::i18n::text("domain.doctors.checker.name.usb.devices"),
                Severity::Info,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.no.usb.storage.devices.detected",
                ),
            ));
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.usb"),
                crate::common::i18n::text("domain.doctors.checker.name.usb.devices"),
                Severity::Ok,
                crate::common::i18n::plural(
                    "domain.doctors.checker.message.usb.storage.devices.detected",
                    devices.len() as f64,
                    &[(
                        "count",
                        &self.output.format_count(devices.len() as u64).to_string(),
                    )],
                ),
            ));

            for device in &devices {
                report.add_finding(
                    Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.usb"),
                        crate::common::i18n::text_with(
                            "domain.doctors.checker.name.usb_device",
                            &[("device", &device.name)],
                        ),
                        Severity::Info,
                        crate::common::i18n::text_with(
                            "domain.doctors.checker.message.message",
                            &[
                                (
                                    "value0",
                                    &device
                                        .model
                                        .as_ref()
                                        .unwrap_or(&"Unknown".to_string())
                                        .to_string(),
                                ),
                                (
                                    "value1",
                                    &self.output.format_size(device.size_bytes).to_string(),
                                ),
                            ],
                        ),
                    )
                    .with_details(crate::common::i18n::text_with(
                        "domain.doctors.checker.details.path.filesystem",
                        &[
                            ("value0", &format!("{}", device.path.display())),
                            ("value1", &format!("{:?}", device.filesystem)),
                        ],
                    )),
                );
            }
        }

        Ok(())
    }

    // Helper methods

    fn check_linux_package_manager(&self) -> Result<Option<String>> {
        let managers = vec![
            ("apt-get", "APT"),
            ("dnf", "DNF"),
            ("yum", "YUM"),
            ("pacman", "Pacman"),
            ("zypper", "Zypper"),
            ("apk", "APK"),
        ];

        for (cmd, name) in managers {
            if which::which(cmd).is_ok() {
                return Ok(Some(name.to_string()));
            }
        }

        Ok(None)
    }

    fn check_macos_package_manager(&self) -> Result<Option<String>> {
        if which::which("brew").is_ok() {
            Ok(Some("Homebrew".to_string()))
        } else if which::which("port").is_ok() {
            Ok(Some("MacPorts".to_string()))
        } else {
            Ok(None)
        }
    }

    fn check_windows_package_manager(&self) -> Result<Option<String>> {
        if which::which("winget").is_ok() {
            Ok(Some("WinGet".to_string()))
        } else if which::which("choco").is_ok() {
            Ok(Some("Chocolatey".to_string()))
        } else if which::which("scoop").is_ok() {
            Ok(Some("Scoop".to_string()))
        } else {
            Ok(None)
        }
    }

    async fn check_package_updates(&self, report: &mut HealthReport, pm: &str) -> Result<()> {
        match run_package_update_query(pm) {
            Ok(Some(update_count)) if update_count > 0 => report.add_finding(
                Finding::new(crate::common::i18n::text("domain.doctors.checker.category.packages"), crate::common::i18n::text("domain.doctors.checker.name.package.updates"), Severity::Warning, crate::common::i18n::plural("domain.doctors.checker.message.updates.available.from.pm.s.cached.package.data", update_count as f64, &[("count", &self.output.format_count(update_count as u64).to_string()), ("pm", pm)]), )
                .with_details(crate::common::i18n::text("domain.doctors.checker.details.this.check.did.not.refresh.repositories.or.install")),
            ),
            Ok(Some(_)) => report.add_finding(Finding::new(crate::common::i18n::text("domain.doctors.checker.category.packages"), crate::common::i18n::text("domain.doctors.checker.name.package.updates"), Severity::Ok, crate::common::i18n::text_with("domain.doctors.checker.message.no.updates.found.in.pm.s.current.package.data", &[("pm", pm)]), )),
            Ok(None) => report.add_finding(Finding::new(crate::common::i18n::text("domain.doctors.checker.category.packages"), crate::common::i18n::text("domain.doctors.checker.name.package.updates"), Severity::Info, crate::common::i18n::text_with("domain.doctors.checker.message.read.only.update.checks.are.not.supported.for.pm", &[("pm", pm)]), )),
            Err(_) => report.add_finding(
                Finding::new(crate::common::i18n::text("domain.doctors.checker.category.packages"), crate::common::i18n::text("domain.doctors.checker.name.package.updates"), Severity::Info, crate::common::i18n::text_with("domain.doctors.checker.message.could.not.check.updates.with.pm.no.changes.were.ma", &[("pm", pm)]), )
                .with_details(crate::common::i18n::text("domain.doctors.checker.details.the.package.manager.query.failed.or.was.unavailabl")),
            ),
        }
        Ok(())
    }

    async fn check_broken_packages(&self, report: &mut HealthReport, _pm: &str) -> Result<()> {
        // Platform-specific check for broken packages
        if self.platform.platform == Platform::Linux
            && self
                .platform
                .distribution
                .as_ref()
                .is_some_and(|d| d.contains("ubuntu") || d.contains("debian"))
        {
            let check = Command::new("dpkg").args(["--audit"]).output();

            if let Ok(output) = check {
                if output.stdout.is_empty() && output.status.success() {
                    report.add_finding(Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.packages"),
                        crate::common::i18n::text("domain.doctors.checker.name.package.integrity"),
                        Severity::Ok,
                        crate::common::i18n::text(
                            "domain.doctors.checker.message.no.broken.packages.detected",
                        ),
                    ));
                } else {
                    report.add_finding(
                        Finding::new(
                            crate::common::i18n::text("domain.doctors.checker.category.packages"),
                            crate::common::i18n::text(
                                "domain.doctors.checker.name.package.integrity",
                            ),
                            Severity::Error,
                            crate::common::i18n::text(
                                "domain.doctors.checker.message.broken.packages.detected",
                            ),
                        )
                        .with_fix(
                            crate::common::i18n::text("domain.doctors.checker.fix.run.pkmgr.fix"),
                            true,
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    async fn check_held_packages(&self, report: &mut HealthReport, _pm: &str) -> Result<()> {
        // Check for held/pinned packages
        if self.platform.platform == Platform::Linux
            && self
                .platform
                .distribution
                .as_ref()
                .is_some_and(|d| d.contains("ubuntu") || d.contains("debian"))
        {
            let check = Command::new("apt-mark").arg("showhold").output();

            if let Ok(output) = check
                && !output.stdout.is_empty()
            {
                let held_count = String::from_utf8_lossy(&output.stdout).lines().count();
                report.add_finding(
                    Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.packages"),
                        crate::common::i18n::text("domain.doctors.checker.name.held.packages"),
                        Severity::Info,
                        crate::common::i18n::plural(
                            "domain.doctors.checker.message.packages.are.held",
                            held_count as f64,
                            &[(
                                "count",
                                &self.output.format_count(held_count as u64).to_string(),
                            )],
                        ),
                    )
                    .with_details(crate::common::i18n::text(
                        "domain.doctors.checker.details.held.packages.will.not.be.updated",
                    )),
                );
            }
        }
        Ok(())
    }

    async fn check_temp_directory(&self, report: &mut HealthReport) -> Result<()> {
        let temp_dir = std::env::temp_dir();

        if let Ok(entries) = fs::read_dir(&temp_dir) {
            let file_count = entries.count();

            if file_count > 10000 {
                report.add_finding(
                    Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.storage"),
                        crate::common::i18n::text("domain.doctors.checker.name.temp.directory"),
                        Severity::Warning,
                        crate::common::i18n::plural(
                            "domain.doctors.checker.message.temp.directory.has.files",
                            file_count as f64,
                            &[(
                                "count",
                                &self.output.format_count(file_count as u64).to_string(),
                            )],
                        ),
                    )
                    .with_fix(
                        crate::common::i18n::text(
                            "domain.doctors.checker.fix.clean.temp.directory",
                        ),
                        false,
                    ),
                );
            }
        }

        Ok(())
    }

    async fn check_gpg_keys(&self, report: &mut HealthReport) -> Result<()> {
        let check = Command::new("gpg")
            .args(["--list-keys", "--with-colons"])
            .output();

        if let Ok(output) = check {
            let output_str = String::from_utf8_lossy(&output.stdout);
            let expired_count = output_str
                .lines()
                .filter(|line| line.contains(":e:"))
                .count();

            if expired_count > 0 {
                report.add_finding(
                    Finding::new(
                        crate::common::i18n::text("domain.doctors.checker.category.security"),
                        crate::common::i18n::text("domain.doctors.checker.name.gpg.keys"),
                        Severity::Warning,
                        crate::common::i18n::plural(
                            "domain.doctors.checker.message.gpg.keys.are.expired",
                            expired_count as f64,
                            &[(
                                "count",
                                &self.output.format_count(expired_count as u64).to_string(),
                            )],
                        ),
                    )
                    .with_fix(
                        crate::common::i18n::text(
                            "domain.doctors.checker.fix.run.pkmgr.repos.update.to.refresh.keys",
                        ),
                        true,
                    ),
                );
            } else {
                report.add_finding(Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.security"),
                    crate::common::i18n::text("domain.doctors.checker.name.gpg.keys"),
                    Severity::Ok,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.all.gpg.keys.are.valid",
                    ),
                ));
            }
        }

        Ok(())
    }

    async fn check_privileges(&self, report: &mut HealthReport) -> Result<()> {
        #[cfg(unix)]
        let is_elevated = unsafe { libc::geteuid() == 0 };
        #[cfg(windows)]
        let is_elevated = Command::new("net")
            .arg("session")
            .output()
            .is_ok_and(|output| output.status.success());
        #[cfg(not(any(unix, windows)))]
        let is_elevated = false;

        if is_elevated {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.security"),
                crate::common::i18n::text("domain.doctors.checker.name.admin.access"),
                Severity::Ok,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.running.with.administrator.privileges",
                ),
            ));
        } else if which::which("sudo").is_ok() {
            report.add_finding(Finding::new(crate::common::i18n::text("domain.doctors.checker.category.security"), crate::common::i18n::text("domain.doctors.checker.name.admin.access"), Severity::Info, crate::common::i18n::text("domain.doctors.checker.message.sudo.is.installed.pkmgr.does.not.test.or.invoke.it"), ));
        } else {
            report.add_finding(Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.security"),
                crate::common::i18n::text("domain.doctors.checker.name.admin.access"),
                Severity::Warning,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.not.running.with.administrator.privileges",
                ),
            ));
        }

        Ok(())
    }

    async fn check_ssl_certs(&self, report: &mut HealthReport) -> Result<()> {
        // Check for ca-certificates
        let cert_paths = vec![
            "/etc/ssl/certs",
            "/etc/pki/tls/certs",
            "/usr/share/ca-certificates",
        ];

        for path in cert_paths {
            if Path::new(path).exists() {
                report.add_finding(Finding::new(
                    crate::common::i18n::text("domain.doctors.checker.category.security"),
                    crate::common::i18n::text("domain.doctors.checker.name.ssl.certificates"),
                    Severity::Ok,
                    crate::common::i18n::text(
                        "domain.doctors.checker.message.ssl.certificate.store.found",
                    ),
                ));
                return Ok(());
            }
        }

        report.add_finding(
            Finding::new(
                crate::common::i18n::text("domain.doctors.checker.category.security"),
                crate::common::i18n::text("domain.doctors.checker.name.ssl.certificates"),
                Severity::Warning,
                crate::common::i18n::text(
                    "domain.doctors.checker.message.ssl.certificate.store.not.found",
                ),
            )
            .with_details(crate::common::i18n::text(
                "domain.doctors.checker.details.https.connections.may.fail",
            )),
        );

        Ok(())
    }
}

fn config_file_path() -> Result<std::path::PathBuf> {
    Ok(crate::core::config::Config::get_config_dir()?.join("config.toml"))
}

fn package_update_query_plan(pm: &str) -> Option<(&'static str, &'static [&'static str])> {
    match pm.to_ascii_lowercase().as_str() {
        "apt" | "apt-get" => Some(("apt-get", &["--simulate", "upgrade"])),
        "dnf" => Some(("dnf", &["--cacheonly", "check-update"])),
        "yum" => Some(("yum", &["--cacheonly", "check-update"])),
        "pacman" => Some(("pacman", &["-Qu"])),
        "homebrew" | "brew" => Some(("brew", &["outdated", "--quiet"])),
        "macports" | "port" => Some(("port", &["outdated"])),
        _ => None,
    }
}

fn run_package_update_query(pm: &str) -> Result<Option<usize>> {
    let Some((program, args)) = package_update_query_plan(pm) else {
        return Ok(None);
    };

    let mut command = Command::new(program);
    command.args(args);
    if matches!(pm.to_ascii_lowercase().as_str(), "homebrew" | "brew") {
        command.env("HOMEBREW_NO_AUTO_UPDATE", "1");
    }
    let output = command.output()?;
    let dnf_has_updates = matches!(pm.to_ascii_lowercase().as_str(), "dnf" | "yum")
        && output.status.code() == Some(100);
    if !output.status.success() && !dnf_has_updates {
        anyhow::bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.doctors.checker.package.manager.update.query.exited.with.status",
                &[("value0", &format!("{:?}", output.status.code()))]
            )
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(Some(count_package_updates(pm, &stdout)))
}

fn count_package_updates(pm: &str, stdout: &str) -> usize {
    let manager = pm.to_ascii_lowercase();
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| match manager.as_str() {
            "apt" | "apt-get" => line.starts_with("Inst "),
            "dnf" | "yum" => {
                !line.starts_with("Last ")
                    && !line.starts_with("Obsoleting ")
                    && line.split_whitespace().count() >= 3
            }
            "port" | "macports" => line.contains(" < "),
            _ => true,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_file_path_uses_the_stable_application_config_directory() {
        let expected = crate::core::config::Config::get_config_dir()
            .expect("stable config directory")
            .join("config.toml");

        assert_eq!(
            config_file_path().expect("configuration file path"),
            expected
        );
    }

    fn system_info(cpu_count: usize, memory_available: u64, disk_available: u64) -> SystemInfo {
        SystemInfo {
            os: "test".to_string(),
            distribution: "test".to_string(),
            version: "1".to_string(),
            kernel: "test".to_string(),
            architecture: "test".to_string(),
            hostname: "test".to_string(),
            uptime: "5 minutes".to_string(),
            cpu_count,
            memory_total: 8 * 1024 * 1024 * 1024,
            memory_available,
            disk_total: 20 * 1024 * 1024 * 1024,
            disk_available,
            pkmgr_version: "test".to_string(),
        }
    }

    fn checker() -> HealthChecker {
        HealthChecker::new(Output::new("never".to_string(), false), false)
            .expect("detect current platform")
    }

    #[tokio::test]
    async fn check_all_refuses_implicit_automatic_repairs() {
        let checker = HealthChecker::new(Output::new("never".to_string(), false), true)
            .expect("detect current platform");
        let error = checker
            .check_all()
            .await
            .expect_err("automated repairs must be explicitly handled by fix flow");
        assert!(error.to_string().contains("not supported"));
    }

    #[tokio::test]
    async fn system_check_reports_low_resource_and_recent_reboot_findings() {
        let checker = checker();
        let mut report = HealthReport::new(system_info(1, 512 * 1024 * 1024, 0));

        checker
            .check_system(&mut report)
            .await
            .expect("system check");

        assert!(report.findings.iter().any(|finding| {
            finding.name == "CPU Cores" && finding.severity == Severity::Warning
        }));
        assert!(
            report.findings.iter().any(|finding| {
                finding.name == "Memory" && finding.severity == Severity::Warning
            })
        );
        assert!(report.findings.iter().any(|finding| {
            finding.name == "Recent Reboot" && finding.severity == Severity::Info
        }));
    }

    #[tokio::test]
    async fn system_check_reports_supported_architecture_and_healthy_resources() {
        let checker = checker();
        let mut report = HealthReport::new(system_info(
            4,
            3 * 1024 * 1024 * 1024,
            15 * 1024 * 1024 * 1024,
        ));
        report.system_info.uptime = "2 hours".to_string();

        checker
            .check_system(&mut report)
            .await
            .expect("system check");

        assert!(
            report.findings.iter().any(|finding| {
                finding.name == "Architecture" && finding.severity == Severity::Ok
            })
        );
        assert!(
            report
                .findings
                .iter()
                .any(|finding| { finding.name == "CPU Cores" && finding.severity == Severity::Ok })
        );
        assert!(
            report
                .findings
                .iter()
                .any(|finding| { finding.name == "Memory" && finding.severity == Severity::Ok })
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|finding| finding.name == "Recent Reboot")
        );
    }

    #[tokio::test]
    async fn storage_check_categorizes_each_disk_space_threshold() {
        let checker = checker();
        for (available_gb, expected) in [
            (0, Severity::Critical),
            (4, Severity::Error),
            (9, Severity::Warning),
            (10, Severity::Ok),
        ] {
            let mut report = HealthReport::new(system_info(
                4,
                2 * 1024 * 1024 * 1024,
                available_gb * 1024 * 1024 * 1024,
            ));

            checker
                .check_storage(&mut report)
                .await
                .expect("storage check");

            let finding = report
                .findings
                .iter()
                .find(|finding| finding.name == "Disk Space")
                .expect("disk space finding");
            assert_eq!(finding.severity, expected);
            assert_eq!(finding.auto_fixable, available_gb < 10);
        }
    }

    #[tokio::test]
    async fn read_only_health_checks_cover_local_system_inspection() {
        let checker = checker();
        let mut report = HealthReport::new(system_info(
            4,
            2 * 1024 * 1024 * 1024,
            15 * 1024 * 1024 * 1024,
        ));

        checker
            .check_packages(&mut report)
            .await
            .expect("package check");
        checker
            .check_storage(&mut report)
            .await
            .expect("storage check");
        checker
            .check_security(&mut report)
            .await
            .expect("security check");
        checker
            .check_repositories(&mut report)
            .await
            .expect("repository check");
        checker
            .check_languages(&mut report)
            .await
            .expect("language check");
        checker.check_cache(&mut report).await.expect("cache check");
        checker
            .check_configuration(&mut report)
            .await
            .expect("configuration check");
        checker.check_shell(&mut report).await.expect("shell check");
        checker
            .check_usb_devices(&mut report)
            .await
            .expect("USB check");

        for category in [
            "Packages",
            "Storage",
            "Security",
            "Repository",
            "Languages",
            "Cache",
            "Configuration",
            "Shell",
            "USB",
        ] {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|finding| finding.category == category)
            );
        }
    }

    #[tokio::test]
    async fn update_check_reports_unsupported_managers_truthfully() {
        let checker = HealthChecker::new(Output::new("never".to_string(), false), false)
            .expect("detect current platform");
        let mut report = HealthReport::new(SystemInfo {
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
        });
        checker
            .check_package_updates(&mut report, "test")
            .await
            .expect("informational update check");
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].severity, Severity::Info);
        assert!(report.findings[0].message.contains("not supported"));
    }

    #[test]
    fn update_query_plans_are_read_only_and_do_not_refresh_package_sources() {
        assert_eq!(
            package_update_query_plan("APT"),
            Some(("apt-get", &["--simulate", "upgrade"][..]))
        );
        assert_eq!(
            package_update_query_plan("DNF"),
            Some(("dnf", &["--cacheonly", "check-update"][..]))
        );
        assert_eq!(
            package_update_query_plan("pacman"),
            Some(("pacman", &["-Qu"][..]))
        );
        assert_eq!(
            package_update_query_plan("brew"),
            Some(("brew", &["outdated", "--quiet"][..]))
        );
        assert_eq!(package_update_query_plan("winget"), None);
    }

    #[test]
    fn update_output_parser_skips_headers_and_counts_available_packages() {
        assert_eq!(
            count_package_updates(
                "apt",
                "Reading package lists... Done\nInst curl [8.0] (8.1 stable)\nInst wget [1.0] (1.1 stable)\n"
            ),
            2
        );
        assert_eq!(
            count_package_updates(
                "dnf",
                "Last metadata expiration check: now\nvim.x86_64 9.0 repo\ncurl.x86_64 8.0 repo\n"
            ),
            2
        );
        assert_eq!(count_package_updates("pacman", "\n"), 0);
        assert_eq!(count_package_updates("brew", "node\npython\n"), 2);
        assert_eq!(
            count_package_updates(
                "port",
                "The following ports are outdated:\n  curl @8.0 < 8.1\n"
            ),
            1
        );
    }

    #[tokio::test]
    async fn language_check_reports_only_successful_local_version_commands() {
        let checker = checker();
        let mut report = HealthReport::new(system_info(
            4,
            2 * 1024 * 1024 * 1024,
            15 * 1024 * 1024 * 1024,
        ));

        checker
            .check_languages(&mut report)
            .await
            .expect("language checks are local and read-only");

        assert!(
            report
                .findings
                .iter()
                .all(|finding| finding.category == "Languages")
        );
        assert!(
            report
                .findings
                .iter()
                .all(|finding| finding.severity == Severity::Ok
                    && finding.message.ends_with("is installed"))
        );
    }

    #[test]
    fn update_output_parser_handles_case_aliases_and_unrecognized_managers() {
        assert_eq!(
            count_package_updates("APT-GET", "Inst alpha\nConf beta\nInst gamma\n"),
            2
        );
        assert_eq!(
            count_package_updates(
                "YUM",
                "Last check\nObsoleting package\nalpha 1 repo\nshort\n"
            ),
            1
        );
        assert_eq!(
            count_package_updates("MACPORTS", "alpha @1 < 2\nbeta @2 < 3\nunchanged\n"),
            2
        );
        assert_eq!(count_package_updates("custom", "one\ntwo\n"), 2);
    }
}
