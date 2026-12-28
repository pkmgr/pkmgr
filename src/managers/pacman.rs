use super::{validate_package_argument, validate_package_arguments};
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static SEARCH_RESULTS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\S+)/(\S+)\s+(\S+)").expect("valid search regex"));

pub struct PacmanManager;

impl PacmanManager {
    pub fn new() -> Self {
        Self
    }

    async fn run_command(&self, args: &[&str], needs_admin: bool) -> Result<String> {
        #[cfg(unix)]
        if needs_admin && unsafe { libc::geteuid() != 0 } {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.pacman.this.operation.requires.administrator.privileges.rerun"
                )
            );
        }
        #[cfg(not(unix))]
        let _ = needs_admin;

        let mut cmd = Command::new("pacman");

        cmd.args(args);
        cmd.arg("--noconfirm"); // Auto-confirm
        cmd.env("LANG", "C"); // English output

        let output = cmd.output().await.context(crate::common::i18n::text(
            "domain.managers.pacman.failed.to.execute.pacman.command",
        ))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.pacman.command_failed",
                    &[("manager", "Pacman"), ("details", stderr.trim())]
                )
            );
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn parse_search_results(&self, search_output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in search_output.lines() {
            // Pacman search format: "repo/package-name version"
            //   description
            if let Some(captures) = SEARCH_RESULTS_RE.captures(line) {
                let name = captures[2].to_string();
                let version = captures[3].to_string();

                packages.push(PackageInfo {
                    name,
                    version,
                    description: None,
                    size: None,
                    installed: false,
                    source: "pacman".to_string(),
                });
            }
        }

        packages
    }

    fn parse_package_info(&self, info_output: &str) -> Option<PackageInfo> {
        let mut name = String::new();
        let mut version = String::new();
        let mut description = None;
        let mut size = None;
        let mut installed = false;

        for line in info_output.lines() {
            let line = line.trim();
            if line.starts_with("Name") {
                name = line.split(':').nth(1)?.trim().to_string();
            } else if line.starts_with("Version") {
                version = line.split(':').nth(1)?.trim().to_string();
            } else if line.starts_with("Description") {
                description = Some(line.split(':').nth(1)?.trim().to_string());
            } else if (line.starts_with("Installed Size") || line.starts_with("Download Size"))
                && let Some(size_str) = line.split(':').nth(1)
            {
                size = Self::parse_size(size_str.trim());
            }
        }

        // Check if it's showing local package info (installed)
        if info_output.contains("local/") {
            installed = true;
        }

        if !name.is_empty() && !version.is_empty() {
            Some(PackageInfo {
                name,
                version,
                description,
                size,
                installed,
                source: "pacman".to_string(),
            })
        } else {
            None
        }
    }

    fn parse_size(size_str: &str) -> Option<u64> {
        let re = Regex::new(r"([\d.]+)\s*([KMG]?i?B)").ok()?;
        let caps = re.captures(size_str)?;

        let number: f64 = caps.get(1)?.as_str().parse().ok()?;
        let unit = caps.get(2).map(|m| m.as_str()).unwrap_or("");

        let multiplier = match unit {
            "KiB" => 1024,
            "MiB" => 1024 * 1024,
            "GiB" => 1024 * 1024 * 1024,
            "KB" => 1000,
            "MB" => 1000 * 1000,
            "GB" => 1000 * 1000 * 1000,
            _ => 1,
        };

        Some((number * multiplier as f64) as u64)
    }

    fn parse_installed_packages(output: &str) -> Vec<PackageInfo> {
        output
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let name = parts.next()?;
                let version = parts.next()?;
                Some(PackageInfo {
                    name: name.to_string(),
                    version: version.to_string(),
                    description: None,
                    size: None,
                    installed: true,
                    source: "pacman".to_string(),
                })
            })
            .collect()
    }
}

impl Default for PacmanManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for PacmanManager {
    fn name(&self) -> &str {
        "pacman"
    }

    async fn is_available(&self) -> bool {
        which::which("pacman").is_ok()
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        validate_package_argument(query, true)?;
        let output = self.run_command(&["-Ss", query], false).await?;
        let packages = self.parse_search_results(&output);
        let total_count = packages.len();

        Ok(SearchResult {
            packages,
            total_count,
        })
    }

    async fn install(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        let mut args = vec!["-S"];
        for package in packages {
            args.push(package);
        }

        let _output = self.run_command(&args, true).await?;

        Ok(InstallResult {
            success: true,
            message: super::package_result_message(
                crate::common::i18n::current_language(),
                true,
                packages,
                &[],
            ),
            packages_installed: packages.to_vec(),
        })
    }

    async fn remove(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        let mut args = vec!["-R"];
        for package in packages {
            args.push(package);
        }

        let _output = self.run_command(&args, true).await?;

        Ok(InstallResult {
            success: true,
            message: super::package_result_message(
                crate::common::i18n::current_language(),
                false,
                packages,
                &[],
            ),
            packages_installed: packages.to_vec(),
        })
    }

    async fn update(&self) -> Result<()> {
        self.run_command(&["-Sy"], true).await?;
        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        if let Some(packages) = packages {
            validate_package_arguments(packages, false)?;
        }
        let args = if let Some(pkgs) = packages {
            let mut args = vec!["-S"];
            for package in pkgs {
                args.push(package);
            }
            args
        } else {
            vec!["-Syu"]
        };

        let _output = self.run_command(&args, true).await?;

        Ok(InstallResult {
            success: true,
            message: super::package_upgrade_message(
                crate::common::i18n::current_language(),
                packages,
                None,
            ),
            packages_installed: packages.map(|p| p.to_vec()).unwrap_or_default(),
        })
    }

    async fn list_installed(&self) -> Result<Vec<PackageInfo>> {
        let output = self.run_command(&["-Q"], false).await?;
        Ok(Self::parse_installed_packages(&output))
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        // Try local package first
        if let Ok(output) = self.run_command(&["-Qi", package], false).await {
            return Ok(self.parse_package_info(&output));
        }

        // Try remote package
        match self.run_command(&["-Si", package], false).await {
            Ok(output) => Ok(self.parse_package_info(&output)),
            Err(_) => Ok(None),
        }
    }

    async fn is_installed(&self, packages: &[String]) -> Result<HashMap<String, bool>> {
        validate_package_arguments(packages, false)?;
        let mut result = HashMap::new();

        for package in packages {
            let is_installed = self.run_command(&["-Q", package], false).await.is_ok();
            result.insert(package.clone(), is_installed);
        }

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_and_ignores_non_package_lines() {
        let packages = PacmanManager::new()
            .parse_search_results("core/curl 8.5.0-1\n    command line tool\nextra/vim 9.1.0-2\n");
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "curl");
        assert_eq!(packages[0].version, "8.5.0-1");
        assert_eq!(packages[1].name, "vim");
    }

    #[test]
    fn parses_package_info_sizes_and_local_install_state() {
        let manager = PacmanManager::new();
        let local = manager
            .parse_package_info(
                "local/curl 8.5.0-1\nName : curl\nVersion : 8.5.0-1\nDescription : URL transfer tool\nInstalled Size : 2.5 MiB\n",
            )
            .expect("package info");
        assert_eq!(local.name, "curl");
        assert!(local.installed);
        assert_eq!(local.size, Some(2_621_440));
        assert_eq!(local.description.as_deref(), Some("URL transfer tool"));
        assert_eq!(PacmanManager::parse_size("2 MB"), Some(2_000_000));
        assert_eq!(PacmanManager::parse_size("invalid"), None);
        assert!(
            manager
                .parse_package_info("Name : missing version\n")
                .is_none()
        );
    }

    #[test]
    fn parses_installed_package_listing() {
        let parsed = PacmanManager::parse_installed_packages("curl 8.5.0-1\nvim 9.1.0-2\n");
        assert_eq!(parsed.len(), 2);
        assert!(parsed.iter().all(|package| package.installed));
    }
}
