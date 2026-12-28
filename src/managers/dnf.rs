use super::{validate_package_argument, validate_package_arguments};
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use regex::Regex;
use std::collections::HashMap;

pub struct DnfManager;

impl DnfManager {
    pub fn new() -> Self {
        Self
    }

    async fn run_command(&self, args: &[&str], needs_admin: bool) -> Result<String> {
        #[cfg(unix)]
        if needs_admin && unsafe { libc::geteuid() != 0 } {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.dnf.this.operation.requires.administrator.privileges.rerun"
                )
            );
        }
        #[cfg(not(unix))]
        let _ = needs_admin;

        let mut cmd = Command::new("dnf");

        cmd.args(args);
        cmd.arg("-y"); // Auto-confirm
        cmd.arg("--quiet"); // Minimal output

        let output = cmd.output().await.context(crate::common::i18n::text(
            "domain.managers.dnf.failed.to.execute.dnf.command",
        ))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.dnf.command_failed",
                    &[("manager", "DNF"), ("details", stderr.trim())]
                )
            );
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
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
            } else if line.starts_with("Summary") {
                description = Some(line.split(':').nth(1)?.trim().to_string());
            } else if line.starts_with("Size") {
                if let Some(size_str) = line.split(':').nth(1) {
                    size = Self::parse_size(size_str.trim());
                }
            } else if line.contains("installed") {
                installed = true;
            }
        }

        if !name.is_empty() && !version.is_empty() {
            Some(PackageInfo {
                name,
                version,
                description,
                size,
                installed,
                source: "dnf".to_string(),
            })
        } else {
            None
        }
    }

    fn parse_size(size_str: &str) -> Option<u64> {
        let re = Regex::new(r"([\d.]+)\s*([kKmMgG]?)[Bb]?").ok()?;
        let caps = re.captures(size_str)?;

        let number: f64 = caps.get(1)?.as_str().parse().ok()?;
        let unit = caps
            .get(2)
            .map(|m| m.as_str().to_lowercase())
            .unwrap_or_default();

        let multiplier = match unit.as_str() {
            "k" => 1024,
            "m" => 1024 * 1024,
            "g" => 1024 * 1024 * 1024,
            _ => 1,
        };

        Some((number * multiplier as f64) as u64)
    }

    fn parse_search_results(&self, search_output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();
        let mut current_package = None;

        for line in search_output.lines() {
            let line = line.trim();

            // Package name line format: "package-name.arch : summary"
            if let Some(colon_pos) = line.find(" : ") {
                if let Some(pkg) = current_package.take() {
                    packages.push(pkg);
                }

                let (name_arch, summary) = line.split_at(colon_pos);
                let name = name_arch.split('.').next().unwrap_or(name_arch).trim();
                let summary = &summary[3..].trim(); // Remove " : "

                current_package = Some(PackageInfo {
                    name: name.to_string(),
                    version: "unknown".to_string(),
                    description: Some(summary.to_string()),
                    size: None,
                    installed: false,
                    source: "dnf".to_string(),
                });
            }
        }

        if let Some(pkg) = current_package {
            packages.push(pkg);
        }

        packages
    }
}

impl Default for DnfManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for DnfManager {
    fn name(&self) -> &str {
        "dnf"
    }

    async fn is_available(&self) -> bool {
        which::which("dnf").is_ok()
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        validate_package_argument(query, true)?;
        let output = self.run_command(&["search", query], false).await?;
        let packages = self.parse_search_results(&output);
        let total_count = packages.len();

        Ok(SearchResult {
            packages,
            total_count,
        })
    }

    async fn install(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        let mut args = vec!["install"];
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
        let mut args = vec!["remove"];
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
        self.run_command(&["check-update"], false).await?;
        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        if let Some(packages) = packages {
            validate_package_arguments(packages, false)?;
        }
        let mut args = vec!["upgrade"];

        if let Some(pkgs) = packages {
            for package in pkgs {
                args.push(package);
            }
        }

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
        let output = self.run_command(&["list", "installed"], false).await?;
        let packages = self.parse_search_results(&output);
        Ok(packages)
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        match self.run_command(&["info", package], false).await {
            Ok(output) => Ok(self.parse_package_info(&output)),
            Err(_) => Ok(None), // Package not found
        }
    }

    async fn is_installed(&self, packages: &[String]) -> Result<HashMap<String, bool>> {
        validate_package_arguments(packages, false)?;
        let mut result = HashMap::new();

        for package in packages {
            let is_installed = self
                .run_command(&["list", "installed", package], false)
                .await
                .is_ok();
            result.insert(package.clone(), is_installed);
        }

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_with_architecture_suffixes() {
        let packages = DnfManager::new().parse_search_results(
            "Available Packages\ncurl.x86_64 : Transfer data with URLs\nvim-enhanced.x86_64 : Vi IMproved\n",
        );
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "curl");
        assert_eq!(
            packages[0].description.as_deref(),
            Some("Transfer data with URLs")
        );
        assert_eq!(packages[1].name, "vim-enhanced");
    }

    #[test]
    fn parses_package_metadata_and_binary_size_units() {
        let manager = DnfManager::new();
        let package = manager
            .parse_package_info(
                "Name : curl\nVersion : 8.5.0\nSummary : URL transfer utility\nSize : 1.5 MiB\nFrom repo : @System (installed)\n",
            )
            .expect("complete DNF package info");
        assert_eq!(package.name, "curl");
        assert_eq!(package.version, "8.5.0");
        assert_eq!(package.description.as_deref(), Some("URL transfer utility"));
        assert_eq!(package.size, Some(1_572_864));
        assert!(package.installed);
        assert_eq!(DnfManager::parse_size("2 GB"), Some(2_147_483_648));
        assert_eq!(DnfManager::parse_size("unknown"), None);
        assert!(manager.parse_package_info("Name : curl\n").is_none());
    }
}
