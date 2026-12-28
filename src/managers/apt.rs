use super::{validate_package_argument, validate_package_arguments};
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use std::collections::HashMap;

pub struct AptManager;

impl AptManager {
    pub fn new() -> Self {
        Self
    }

    async fn run_command(&self, cmd: &str, args: &[&str], needs_admin: bool) -> Result<String> {
        #[cfg(unix)]
        if needs_admin && unsafe { libc::geteuid() != 0 } {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.apt.this.operation.requires.administrator.privileges.rerun"
                )
            );
        }
        #[cfg(not(unix))]
        let _ = needs_admin;

        let mut command = Command::new(cmd);

        command.args(args);
        command.env("DEBIAN_FRONTEND", "noninteractive");

        let output = command
            .output()
            .await
            .context(crate::common::i18n::text_with(
                "domain.managers.apt.command_execution_failed",
                &[("command", cmd)],
            ))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.apt.command_failed_with_details",
                    &[("manager", cmd), ("details", stderr.trim())]
                )
            );
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn parse_apt_search(&self, search_output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();
        let mut current_package = None;

        for raw_line in search_output.lines() {
            let line = raw_line.trim();

            // Package line format: "package-name/suite,suite [version] [arch] [status]"
            if let Some((package_part, rest)) = line.split_once('/')
                && !package_part.is_empty()
                && !package_part.chars().any(char::is_whitespace)
            {
                if let Some(pkg) = current_package.take() {
                    packages.push(pkg);
                }

                let version = rest
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("unknown")
                    .to_string();

                current_package = Some(PackageInfo {
                    name: package_part.to_string(),
                    version,
                    description: None,
                    size: None,
                    installed: rest.contains("[installed"),
                    source: "apt".to_string(),
                });
            } else if raw_line.starts_with("  ") && current_package.is_some() {
                // Description line (indented)
                if let Some(ref mut pkg) = current_package {
                    pkg.description = Some(line.trim().to_string());
                }
            }
        }

        if let Some(pkg) = current_package {
            packages.push(pkg);
        }

        packages
    }

    fn parse_apt_show(&self, show_output: &str) -> Option<PackageInfo> {
        let mut name = String::new();
        let mut version = String::new();
        let mut description = None;
        let mut size = None;
        let mut installed = false;

        for line in show_output.lines() {
            let line = line.trim();
            if line.starts_with("Package:") {
                name = line.split(':').nth(1)?.trim().to_string();
            } else if line.starts_with("Version:") {
                version = line.split(':').nth(1)?.trim().to_string();
            } else if line.starts_with("Description:") {
                description = Some(line.split(':').nth(1)?.trim().to_string());
            } else if line.starts_with("Installed-Size:") {
                if let Some(size_str) = line.split(':').nth(1) {
                    // APT shows size in KB
                    if let Ok(kb) = size_str.trim().parse::<u64>() {
                        size = Some(kb * 1024);
                    }
                }
            } else if line.starts_with("Status:") && line.contains("installed") {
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
                source: "apt".to_string(),
            })
        } else {
            None
        }
    }
}

impl Default for AptManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for AptManager {
    fn name(&self) -> &str {
        "apt"
    }

    async fn is_available(&self) -> bool {
        which::which("apt").is_ok()
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        validate_package_argument(query, true)?;
        let output = self.run_command("apt", &["search", query], false).await?;
        let packages = self.parse_apt_search(&output);
        let total_count = packages.len();

        Ok(SearchResult {
            packages,
            total_count,
        })
    }

    async fn install(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        let mut args = vec!["install", "-y"];
        for package in packages {
            args.push(package);
        }

        let _output = self.run_command("apt", &args, true).await?;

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
        let mut args = vec!["remove", "-y"];
        for package in packages {
            args.push(package);
        }

        let _output = self.run_command("apt", &args, true).await?;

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
        self.run_command("apt", &["update"], true).await?;
        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        if let Some(packages) = packages {
            validate_package_arguments(packages, false)?;
        }
        let mut args = vec!["upgrade", "-y"];

        if let Some(pkgs) = packages {
            for package in pkgs {
                args.push(package);
            }
        }

        let _output = self.run_command("apt", &args, true).await?;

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
        let output = self
            .run_command("apt", &["list", "--installed"], false)
            .await?;
        let packages = self.parse_apt_search(&output);
        Ok(packages)
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        match self.run_command("apt", &["show", package], false).await {
            Ok(output) => Ok(self.parse_apt_show(&output)),
            Err(_) => Ok(None), // Package not found
        }
    }

    async fn is_installed(&self, packages: &[String]) -> Result<HashMap<String, bool>> {
        validate_package_arguments(packages, false)?;
        let mut result = HashMap::new();

        for package in packages {
            let is_installed = self
                .run_command("dpkg", &["-l", package], false)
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
    fn parses_search_packages_descriptions_and_installed_state() {
        let manager = AptManager::new();
        let packages = manager.parse_apt_search(
            "Listing... Done\nca-certificates/stable,now 20230311 all [installed]\n  Common CA certificates\ncurl/stable 8.5.0 amd64\n  Transfer data with URLs\n",
        );

        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "ca-certificates");
        assert_eq!(packages[0].version, "20230311");
        assert!(packages[0].installed);
        assert_eq!(
            packages[0].description.as_deref(),
            Some("Common CA certificates")
        );
        assert_eq!(packages[1].name, "curl");
        assert_eq!(
            packages[1].description.as_deref(),
            Some("Transfer data with URLs")
        );
    }

    #[test]
    fn parses_show_metadata_and_rejects_incomplete_records() {
        let manager = AptManager::new();
        let package = manager
            .parse_apt_show(
                "Package: curl\nVersion: 8.5.0\nInstalled-Size: 120\nDescription: command line tool\nStatus: install ok installed\n",
            )
            .expect("complete package metadata");
        assert_eq!(package.name, "curl");
        assert_eq!(package.version, "8.5.0");
        assert_eq!(package.size, Some(120 * 1024));
        assert!(package.installed);
        assert_eq!(package.description.as_deref(), Some("command line tool"));
        assert!(manager.parse_apt_show("Package: curl\n").is_none());
    }
}
