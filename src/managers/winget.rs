use super::{validate_package_argument, validate_package_arguments};
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use crate::ui::output::Output;
use anyhow::{Context, Result};
use async_trait::async_trait;
use regex::Regex;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::LazyLock;

static TABLE_ROW_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(.*?)\s{2,}(\S+)\s{2,}(\S+)(?:\s{2,}.*)?$").expect("valid winget table regex")
});

pub struct WingetManager {
    output: Output,
}

impl WingetManager {
    pub fn new() -> Self {
        Self {
            output: Output::new("auto".to_string(), true),
        }
    }

    /// Check whether winget is installed without making system changes.
    async fn ensure_available(&self) -> Result<bool> {
        if self.is_available().await {
            return Ok(true);
        }

        self.output.info(&crate::common::i18n::text(
            "domain.managers.winget.windows.package.manager.is.not.insta",
        ));
        Ok(false)
    }

    /// Execute winget command with proper error handling
    async fn execute_winget(&self, args: &[&str]) -> Result<std::process::Output> {
        Command::new("winget")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context(crate::common::i18n::text(
                "domain.managers.winget.failed.to.execute.winget.command",
            ))
    }

    /// Parse winget search output
    fn parse_search_output(&self, output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in output.lines() {
            // Skip header lines and separators
            if line.starts_with("Name") || line.starts_with("---") || line.trim().is_empty() {
                continue;
            }

            if let Some(captures) = TABLE_ROW_RE.captures(line) {
                packages.push(PackageInfo {
                    name: captures[2].to_string(),
                    version: captures[3].to_string(),
                    description: None,
                    size: None,
                    installed: false,
                    source: "winget".to_string(),
                });
            }
        }

        packages
    }

    /// Parse winget list output for installed packages
    fn parse_list_output(&self, output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in output.lines() {
            // Skip header lines and separators
            if line.starts_with("Name") || line.starts_with("---") || line.trim().is_empty() {
                continue;
            }

            if let Some(captures) = TABLE_ROW_RE.captures(line) {
                packages.push(PackageInfo {
                    name: captures[2].to_string(),
                    version: captures[3].to_string(),
                    description: None,
                    size: None,
                    installed: true,
                    source: "winget".to_string(),
                });
            }
        }

        packages
    }

    fn parse_info_output(&self, package: &str, output: &str) -> Option<PackageInfo> {
        let mut version = None;
        let mut description = None;

        for line in output.lines() {
            if let Some(value) = line.strip_prefix("Version:") {
                version = Some(value.trim().to_string());
            } else if let Some(value) = line.strip_prefix("Description:") {
                description = Some(value.trim().to_string());
            }
        }

        let version = version.filter(|value| !value.is_empty())?;
        Some(PackageInfo {
            name: package.to_string(),
            version,
            description,
            size: None,
            installed: false,
            source: "winget".to_string(),
        })
    }
}

impl Default for WingetManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for WingetManager {
    fn name(&self) -> &str {
        "winget"
    }

    async fn is_available(&self) -> bool {
        Command::new("winget")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|status| status.success())
            .unwrap_or(false)
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        validate_package_argument(query, true)?;
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let output = self.execute_winget(&["search", query]).await?;

        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!(crate::common::i18n::text_with(
                "commands.search.failed",
                &[("reason", error.trim())],
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let packages = self.parse_search_output(&stdout);
        let total_count = packages.len();

        Ok(SearchResult {
            packages,
            total_count,
        })
    }

    async fn install(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let mut errors = Vec::new();

        for package in packages {
            let output = self
                .execute_winget(&["install", package, "--silent"])
                .await?;

            if !output.status.success() {
                let error = String::from_utf8_lossy(&output.stderr);
                errors.push((package.clone(), error.trim().to_owned()));
            }
        }

        let success = errors.is_empty();
        let message = super::package_result_message(
            crate::common::i18n::current_language(),
            true,
            packages,
            &errors,
        );

        Ok(InstallResult {
            success,
            message,
            packages_installed: packages.to_vec(),
        })
    }

    async fn remove(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let mut errors = Vec::new();

        for package in packages {
            let output = self
                .execute_winget(&["uninstall", package, "--silent"])
                .await?;

            if !output.status.success() {
                let error = String::from_utf8_lossy(&output.stderr);
                errors.push((package.clone(), error.trim().to_owned()));
            }
        }

        let success = errors.is_empty();
        let message = super::package_result_message(
            crate::common::i18n::current_language(),
            false,
            packages,
            &errors,
        );

        Ok(InstallResult {
            success,
            message,
            packages_installed: packages.to_vec(),
        })
    }

    async fn update(&self) -> Result<()> {
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let output = self.execute_winget(&["source", "update"]).await?;

        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!(crate::common::i18n::text_with(
                "commands.update.error",
                &[("reason", error.trim())],
            )));
        }

        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        if let Some(packages) = packages {
            validate_package_arguments(packages, false)?;
        }
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let args = if let Some(packages) = packages {
            let mut args = vec!["upgrade"];
            let package_args: Vec<&str> = packages.iter().map(|s| s.as_str()).collect();
            args.extend(package_args);
            args.push("--silent");
            args
        } else {
            vec!["upgrade", "--all", "--silent"]
        };

        let output = self.execute_winget(&args).await?;

        if output.status.success() {
            let packages_upgraded = packages.map(|p| p.to_vec()).unwrap_or_default();
            Ok(InstallResult {
                success: true,
                message: super::package_upgrade_message(
                    crate::common::i18n::current_language(),
                    packages,
                    None,
                ),
                packages_installed: packages_upgraded,
            })
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            Ok(InstallResult {
                success: false,
                message: super::package_upgrade_message(
                    crate::common::i18n::current_language(),
                    packages,
                    Some(error.trim()),
                ),
                packages_installed: vec![],
            })
        }
    }

    async fn list_installed(&self) -> Result<Vec<PackageInfo>> {
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let output = self.execute_winget(&["list"]).await?;

        if !output.status.success() {
            return Err(anyhow::anyhow!(crate::common::i18n::text_with(
                "commands.info.failed",
                &[("reason", String::from_utf8_lossy(&output.stderr).trim())],
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(self.parse_list_output(&stdout))
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let output = self.execute_winget(&["show", package]).await?;

        if !output.status.success() {
            return Ok(None);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);

        Ok(self.parse_info_output(package, &stdout))
    }

    async fn is_installed(&self, packages: &[String]) -> Result<HashMap<String, bool>> {
        validate_package_arguments(packages, false)?;
        let installed_packages = self.list_installed().await?;
        let installed_names: std::collections::HashSet<String> =
            installed_packages.into_iter().map(|p| p.name).collect();

        Ok(packages
            .iter()
            .map(|package| (package.clone(), installed_names.contains(package)))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_winget_rows_with_display_names_containing_spaces() {
        let manager = WingetManager::new();
        let search = manager.parse_search_output(
            "Name                          Id                          Version\n----------------------------  --------------------------  -------\nMicrosoft Edge                Microsoft.Edge              128.0.0\n",
        );
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].name, "Microsoft.Edge");
        assert_eq!(search[0].version, "128.0.0");
        assert!(!search[0].installed);

        let installed = manager.parse_list_output(
            "Name                          Id                          Version\n----------------------------  --------------------------  -------\nMicrosoft Edge                Microsoft.Edge              127.0.0\n",
        );
        assert_eq!(installed.len(), 1);
        assert!(installed[0].installed);
        assert_eq!(installed[0].name, "Microsoft.Edge");
        assert!(manager.parse_search_output("no table row").is_empty());
        let info = manager
            .parse_info_output("Microsoft.Edge", "Version: 128.0.0\nDescription: Browser\n")
            .expect("package info");
        assert_eq!(info.version, "128.0.0");
        assert_eq!(info.description.as_deref(), Some("Browser"));
        assert!(
            manager
                .parse_info_output("Microsoft.Edge", "Description: Browser\n")
                .is_none()
        );
    }
}
