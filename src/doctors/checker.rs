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
                "Automated repairs are not supported by the health checker; use `pkmgr fix` to inspect known recovery actions"
            )
        }
        self.output.section("🏥 Running System Health Checks");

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
        self.output.progress("Checking system...");

        // Check OS support
        let supported_os = matches!(
            self.platform.platform,
            Platform::Linux | Platform::MacOs | Platform::Windows
        );
        if supported_os {
            report.add_finding(Finding::new(
                "System",
                "OS Support",
                Severity::Ok,
                format!("Operating system {:?} is supported", self.platform.platform),
            ));
        } else {
            report.add_finding(
                Finding::new(
                    "System",
                    "OS Support",
                    Severity::Warning,
                    format!(
                        "Operating system {:?} has limited support",
                        self.platform.platform
                    ),
                )
                .with_details("Some features may not work correctly"),
            );
        }

        // Check architecture
        let supported_arch = matches!(
            self.platform.architecture,
            Architecture::X86_64 | Architecture::Aarch64
        );
        if supported_arch {
            report.add_finding(Finding::new(
                "System",
                "Architecture",
                Severity::Ok,
                format!("Architecture {:?} is supported", self.platform.architecture),
            ));
        } else {
            report.add_finding(Finding::new(
                "System",
                "Architecture",
                Severity::Warning,
                format!(
                    "Architecture {:?} has limited support",
                    self.platform.architecture
                ),
            ));
        }

        // Check uptime (warn if just rebooted)
        if report.system_info.uptime.contains("minutes")
            && !report.system_info.uptime.contains("hours")
        {
            report.add_finding(
                Finding::new(
                    "System",
                    "Recent Reboot",
                    Severity::Info,
                    "System was recently rebooted",
                )
                .with_details(format!("Uptime: {}", report.system_info.uptime)),
            );
        }

        // Check CPU
        if report.system_info.cpu_count < 2 {
            report.add_finding(
                Finding::new(
                    "System",
                    "CPU Cores",
                    Severity::Warning,
                    "System has limited CPU cores",
                )
                .with_details("Performance may be impacted for parallel operations"),
            );
        } else {
            report.add_finding(Finding::new(
                "System",
                "CPU Cores",
                Severity::Ok,
                format!(
                    "{} CPU cores available",
                    self.output
                        .format_count(report.system_info.cpu_count as u64)
                ),
            ));
        }

        // Check memory
        let memory_available_gb = report.system_info.memory_available / (1024 * 1024 * 1024);

        if memory_available_gb < 1 {
            report.add_finding(
                Finding::new(
                    "System",
                    "Memory",
                    Severity::Warning,
                    "Low available memory",
                )
                .with_details(format!(
                    "{} available of {} total",
                    self.output.format_size(report.system_info.memory_available),
                    self.output.format_size(report.system_info.memory_total)
                ))
                .with_fix("Close unnecessary applications to free memory", false),
            );
        } else {
            report.add_finding(Finding::new(
                "System",
                "Memory",
                Severity::Ok,
                format!(
                    "{} memory available",
                    self.output.format_size(report.system_info.memory_available)
                ),
            ));
        }

        Ok(())
    }

    /// Check package managers
    async fn check_packages(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking package management...");

        // Check for package manager
        let pm_check = match self.platform.platform {
            Platform::Linux => self.check_linux_package_manager(),
            Platform::MacOs => self.check_macos_package_manager(),
            Platform::Windows => self.check_windows_package_manager(),
            _ => Ok(None),
        };

        if let Ok(Some(pm_name)) = pm_check {
            report.add_finding(Finding::new(
                "Packages",
                "Package Manager",
                Severity::Ok,
                format!("{} is available", pm_name),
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
                    "Packages",
                    "Package Manager",
                    Severity::Critical,
                    "No package manager detected",
                )
                .with_fix("Install a supported package manager", false),
            );
        }

        Ok(())
    }

    /// Check storage
    async fn check_storage(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking storage...");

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
            format!(
                "{} disk space available",
                self.output.format_size(report.system_info.disk_available)
            )
        } else {
            format!(
                "Low disk space: {} available ({}% used)",
                self.output.format_size(report.system_info.disk_available),
                disk_usage_percent
            )
        };

        let mut finding = Finding::new("Storage", "Disk Space", severity.clone(), message);

        if severity != Severity::Ok {
            finding = finding
                .with_details(format!(
                    "{} of {} total",
                    self.output.format_size(disk_available),
                    self.output.format_size(disk_total)
                ))
                .with_fix("Run 'pkmgr cache clean' to free space", true);
        }

        report.add_finding(finding);

        // Check temp directory
        self.check_temp_directory(report).await?;

        Ok(())
    }

    /// Check network connectivity
    async fn check_network(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking network...");

        // Check DNS resolution
        let dns_check = Command::new("nslookup").args(["github.com"]).output();

        if dns_check.is_ok() && dns_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                "Network",
                "DNS Resolution",
                Severity::Ok,
                "DNS resolution working",
            ));
        } else {
            report.add_finding(
                Finding::new(
                    "Network",
                    "DNS Resolution",
                    Severity::Error,
                    "DNS resolution failing",
                )
                .with_fix("Check network settings and DNS configuration", false),
            );
        }

        // Check internet connectivity
        let ping_check = Command::new("ping")
            .args(["-c", "1", "-W", "2", "8.8.8.8"])
            .output();

        if ping_check.is_ok() && ping_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                "Network",
                "Internet Connectivity",
                Severity::Ok,
                "Internet connection available",
            ));
        } else {
            report.add_finding(
                Finding::new(
                    "Network",
                    "Internet Connectivity",
                    Severity::Warning,
                    "Internet connection issues detected",
                )
                .with_details("Package downloads may fail"),
            );
        }

        // Check proxy settings
        if std::env::var("HTTP_PROXY").is_ok() || std::env::var("HTTPS_PROXY").is_ok() {
            report.add_finding(
                Finding::new(
                    "Network",
                    "Proxy Configuration",
                    Severity::Info,
                    "Proxy settings detected",
                )
                .with_details("Using configured proxy for network requests"),
            );
        }

        Ok(())
    }

    /// Check security settings
    async fn check_security(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking security...");

        // Check GPG
        let gpg_check = Command::new("gpg").arg("--version").output();

        if gpg_check.is_ok() && gpg_check.unwrap().status.success() {
            report.add_finding(Finding::new(
                "Security",
                "GPG",
                Severity::Ok,
                "GPG is installed",
            ));

            // Check for expired keys
            self.check_gpg_keys(report).await?;
        } else {
            report.add_finding(
                Finding::new("Security", "GPG", Severity::Warning, "GPG not installed")
                    .with_details("Package signature verification will be limited")
                    .with_fix("Install GPG for package verification", false),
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
        self.output.progress("Checking repositories...");

        let repo_manager = RepositoryManager::new(self.output.clone(), self.platform.clone());
        let repos = match repo_manager.list() {
            Ok(repos) => repos,
            Err(error)
                if error
                    .to_string()
                    .contains("is not supported for package manager") =>
            {
                report.add_finding(
                    Finding::new(
                        "Repository",
                        "Repository List",
                        Severity::Info,
                        "Repository listing is not supported on this platform",
                    )
                    .with_details(error.to_string()),
                );
                return Ok(());
            }
            Err(error) => return Err(error),
        };

        if repos.is_empty() {
            report.add_finding(
                Finding::new(
                    "Repository",
                    "Repository List",
                    Severity::Warning,
                    "No repositories configured",
                )
                .with_details("Limited packages available"),
            );
        } else {
            report.add_finding(Finding::new(
                "Repository",
                "Repository Count",
                Severity::Ok,
                format!(
                    "{} repositories configured",
                    self.output.format_count(repos.len() as u64)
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
                                "Repository",
                                format!("Repository: {}", repo.name),
                                Severity::Info,
                                format!(
                                    "Repository metadata is {} old",
                                    self.output
                                        .format_quantity(age_days as u64, "format.days_other")
                                ),
                            )
                            .with_fix("Run 'pkmgr repos update' to refresh", true),
                        );
                    }
                }
            }
        }

        Ok(())
    }

    /// Check language versions
    async fn check_languages(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking language versions...");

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
                    "Languages",
                    format!("{} Version", name),
                    Severity::Ok,
                    format!("{} is installed", name),
                ));
            }
        }

        Ok(())
    }

    /// Check cache
    async fn check_cache(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking cache...");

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
                "Cache",
                "Cache Usage",
                severity,
                format!(
                    "Cache using {} ({:.0}% of limit)",
                    self.output.format_size(stats.total_size),
                    stats.cache_usage_percent
                ),
            )
            .with_fix("Run 'pkmgr cache clean' to free space", true),
        );

        // Check expired entries
        if stats.expired_entries > 0 {
            report.add_finding(
                Finding::new(
                    "Cache",
                    "Expired Entries",
                    Severity::Info,
                    format!(
                        "{} expired cache entries",
                        self.output.format_count(stats.expired_entries as u64)
                    ),
                )
                .with_fix("Run 'pkmgr cache clean --expired'", true),
            );
        }

        Ok(())
    }

    /// Check configuration
    async fn check_configuration(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking configuration...");

        // Check config file
        let config_path = config_file_path()?;

        if config_path.exists() {
            report.add_finding(Finding::new(
                "Configuration",
                "Config File",
                Severity::Ok,
                "Configuration file exists",
            ));
        } else {
            report.add_finding(
                Finding::new(
                    "Configuration",
                    "Config File",
                    Severity::Info,
                    "Using default configuration",
                )
                .with_details("Create config with 'pkmgr config set'"),
            );
        }

        // Check ~/.local/bin in PATH
        let path = std::env::var("PATH").unwrap_or_default();
        let local_bin = dirs::home_dir()
            .map(|h| h.join(".local").join("bin"))
            .unwrap_or_default();

        if path.contains(local_bin.to_str().unwrap_or("")) {
            report.add_finding(Finding::new(
                "Configuration",
                "PATH Configuration",
                Severity::Ok,
                "~/.local/bin is in PATH",
            ));
        } else {
            report.add_finding(
                Finding::new(
                    "Configuration",
                    "PATH Configuration",
                    Severity::Warning,
                    "~/.local/bin not in PATH",
                )
                .with_fix("Run 'eval $(pkmgr shell add)'", true),
            );
        }

        Ok(())
    }

    /// Check shell integration
    async fn check_shell(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking shell integration...");

        use crate::shell::ShellType;
        use crate::shell::detector::ShellDetector;

        let shell = ShellDetector::detect_default_shell().unwrap_or(ShellType::Unknown);

        if shell != ShellType::Unknown {
            report.add_finding(Finding::new(
                "Shell",
                "Shell Detection",
                Severity::Ok,
                format!("{} shell detected", shell.display_name()),
            ));

            // Check if integration installed
            if ShellDetector::is_integration_installed(&shell) {
                report.add_finding(Finding::new(
                    "Shell",
                    "Shell Integration",
                    Severity::Ok,
                    "Shell integration is installed",
                ));
            } else {
                report.add_finding(
                    Finding::new(
                        "Shell",
                        "Shell Integration",
                        Severity::Info,
                        "Shell integration not installed",
                    )
                    .with_fix("Run 'eval $(pkmgr shell load)'", false),
                );
            }

            // Check if completions installed
            if ShellDetector::are_completions_installed(&shell) {
                report.add_finding(Finding::new(
                    "Shell",
                    "Shell Completions",
                    Severity::Ok,
                    "Shell completions are installed",
                ));
            } else {
                report.add_finding(
                    Finding::new(
                        "Shell",
                        "Shell Completions",
                        Severity::Info,
                        "Shell completions not installed",
                    )
                    .with_fix(
                        "Run 'eval \"$(pkmgr --shell init)\"' or write 'pkmgr --shell completions <shell>' to the shell's completion directory",
                        false,
                    ),
                );
            }
        } else {
            report.add_finding(Finding::new(
                "Shell",
                "Shell Detection",
                Severity::Info,
                "Could not detect shell type",
            ));
        }

        Ok(())
    }

    /// Check USB devices
    async fn check_usb_devices(&self, report: &mut HealthReport) -> Result<()> {
        self.output.progress("Checking USB devices...");

        use crate::usb::device::DeviceDetector;

        let detector = DeviceDetector;
        let devices = detector.list_usb_devices()?;

        if devices.is_empty() {
            report.add_finding(Finding::new(
                "USB",
                "USB Devices",
                Severity::Info,
                "No USB storage devices detected",
            ));
        } else {
            report.add_finding(Finding::new(
                "USB",
                "USB Devices",
                Severity::Ok,
                format!(
                    "{} USB storage devices detected",
                    self.output.format_count(devices.len() as u64)
                ),
            ));

            for device in &devices {
                report.add_finding(
                    Finding::new(
                        "USB",
                        format!("Device: {}", device.name),
                        Severity::Info,
                        format!(
                            "{} - {}",
                            device.model.as_ref().unwrap_or(&"Unknown".to_string()),
                            self.output.format_size(device.size_bytes)
                        ),
                    )
                    .with_details(format!(
                        "Path: {}, Filesystem: {:?}",
                        device.path.display(),
                        device.filesystem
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
                Finding::new(
                    "Packages",
                    "Package Updates",
                    Severity::Warning,
                    format!(
                        "{} updates available from {pm}'s cached package data",
                        self.output.format_count(update_count as u64)
                    ),
                )
                .with_details("This check did not refresh repositories or install updates"),
            ),
            Ok(Some(_)) => report.add_finding(Finding::new(
                "Packages",
                "Package Updates",
                Severity::Ok,
                format!("No updates found in {pm}'s current package data"),
            )),
            Ok(None) => report.add_finding(Finding::new(
                "Packages",
                "Package Updates",
                Severity::Info,
                format!("Read-only update checks are not supported for {pm}"),
            )),
            Err(_) => report.add_finding(
                Finding::new(
                    "Packages",
                    "Package Updates",
                    Severity::Info,
                    format!("Could not check updates with {pm}; no changes were made"),
                )
                .with_details("The package manager query failed or was unavailable"),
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
                        "Packages",
                        "Package Integrity",
                        Severity::Ok,
                        "No broken packages detected",
                    ));
                } else {
                    report.add_finding(
                        Finding::new(
                            "Packages",
                            "Package Integrity",
                            Severity::Error,
                            "Broken packages detected",
                        )
                        .with_fix("Run 'pkmgr fix'", true),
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
                        "Packages",
                        "Held Packages",
                        Severity::Info,
                        format!(
                            "{} packages are held",
                            self.output.format_count(held_count as u64)
                        ),
                    )
                    .with_details("Held packages will not be updated"),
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
                        "Storage",
                        "Temp Directory",
                        Severity::Warning,
                        format!(
                            "Temp directory has {} files",
                            self.output.format_count(file_count as u64)
                        ),
                    )
                    .with_fix("Clean temp directory", false),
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
                        "Security",
                        "GPG Keys",
                        Severity::Warning,
                        format!(
                            "{} GPG keys are expired",
                            self.output.format_count(expired_count as u64)
                        ),
                    )
                    .with_fix("Run 'pkmgr repos update' to refresh keys", true),
                );
            } else {
                report.add_finding(Finding::new(
                    "Security",
                    "GPG Keys",
                    Severity::Ok,
                    "All GPG keys are valid",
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
                "Security",
                "Admin Access",
                Severity::Ok,
                "Running with administrator privileges",
            ));
        } else if which::which("sudo").is_ok() {
            report.add_finding(Finding::new(
                "Security",
                "Admin Access",
                Severity::Info,
                "sudo is installed; pkmgr does not test or invoke it automatically",
            ));
        } else {
            report.add_finding(Finding::new(
                "Security",
                "Admin Access",
                Severity::Warning,
                "Not running with administrator privileges",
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
                    "Security",
                    "SSL Certificates",
                    Severity::Ok,
                    "SSL certificate store found",
                ));
                return Ok(());
            }
        }

        report.add_finding(
            Finding::new(
                "Security",
                "SSL Certificates",
                Severity::Warning,
                "SSL certificate store not found",
            )
            .with_details("HTTPS connections may fail"),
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
            "package manager update query exited with status {:?}",
            output.status.code()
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
