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

static SEARCH_OUTPUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\S+)\s+(\S+)\s+(.+)$").expect("valid search regex"));
static LIST_OUTPUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\S+)\s+(\S+)$").expect("valid list regex"));

pub struct ChocolateyManager {
    output: Output,
}

impl ChocolateyManager {
    pub fn new() -> Self {
        Self {
            output: Output::new("auto".to_string(), true),
        }
    }

    /// Check whether Chocolatey is installed without making system changes.
    async fn ensure_available(&self) -> Result<bool> {
        if self.is_available().await {
            return Ok(true);
        }

        self.output.info(&crate::common::i18n::text(
            "domain.managers.chocolatey.chocolatey.is.not.installed.install",
        ));
        Ok(false)
    }

    /// Execute chocolatey command with proper error handling
    async fn execute_choco(&self, args: &[&str]) -> Result<std::process::Output> {
        Command::new("choco")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context(crate::common::i18n::text(
                "domain.managers.chocolatey.failed.to.execute.chocolatey.command",
            ))
    }

    /// Parse chocolatey search output
    fn parse_search_output(&self, output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in output.lines() {
            if let Some(captures) = SEARCH_OUTPUT_RE.captures(line) {
                packages.push(PackageInfo {
                    name: captures[1].to_string(),
                    version: captures[2].to_string(),
                    description: Some(captures[3].to_string()),
                    size: None,
                    installed: false,
                    source: "chocolatey".to_string(),
                });
            }
        }

        packages
    }

    /// Parse chocolatey list output for installed packages
    fn parse_list_output(&self, output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in output.lines() {
            if let Some(captures) = LIST_OUTPUT_RE.captures(line) {
                packages.push(PackageInfo {
                    name: captures[1].to_string(),
                    version: captures[2].to_string(),
                    description: None,
                    size: None,
                    installed: true,
                    source: "chocolatey".to_string(),
                });
            }
        }

        packages
    }
}

impl Default for ChocolateyManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for ChocolateyManager {
    fn name(&self) -> &str {
        "chocolatey"
    }

    async fn is_available(&self) -> bool {
        Command::new("choco")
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

        let output = self
            .execute_choco(&["search", query, "--limit-output"])
            .await?;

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

        let mut args = vec!["install", "-y"];
        let package_args: Vec<&str> = packages.iter().map(|s| s.as_str()).collect();
        args.extend(package_args);

        let output = self.execute_choco(&args).await?;

        if output.status.success() {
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
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            let errors = packages
                .iter()
                .cloned()
                .map(|package| (package, error.trim().to_owned()))
                .collect::<Vec<_>>();
            Ok(InstallResult {
                success: false,
                message: super::package_result_message(
                    crate::common::i18n::current_language(),
                    true,
                    packages,
                    &errors,
                ),
                packages_installed: vec![],
            })
        }
    }

    async fn remove(&self, packages: &[String]) -> Result<InstallResult> {
        validate_package_arguments(packages, false)?;
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let mut args = vec!["uninstall", "-y"];
        let package_args: Vec<&str> = packages.iter().map(|s| s.as_str()).collect();
        args.extend(package_args);

        let output = self.execute_choco(&args).await?;

        if output.status.success() {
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
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            let errors = packages
                .iter()
                .cloned()
                .map(|package| (package, error.trim().to_owned()))
                .collect::<Vec<_>>();
            Ok(InstallResult {
                success: false,
                message: super::package_result_message(
                    crate::common::i18n::current_language(),
                    false,
                    packages,
                    &errors,
                ),
                packages_installed: vec![],
            })
        }
    }

    async fn update(&self) -> Result<()> {
        if !self.ensure_available().await? {
            return Err(anyhow::anyhow!(crate::common::i18n::text(
                "commands.install.manager_unavailable"
            )));
        }

        let output = self.execute_choco(&["upgrade", "chocolatey"]).await?;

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
            let mut args = vec!["upgrade", "-y"];
            let package_args: Vec<&str> = packages.iter().map(|s| s.as_str()).collect();
            args.extend(package_args);
            args
        } else {
            vec!["upgrade", "all", "-y"]
        };

        let output = self.execute_choco(&args).await?;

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
            return Ok(vec![]);
        }

        let output = self
            .execute_choco(&["list", "--local-only", "--limit-output"])
            .await?;

        if !output.status.success() {
            return Ok(vec![]);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(self.parse_list_output(&stdout))
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        if !self.ensure_available().await? {
            return Ok(None);
        }

        let output = self
            .execute_choco(&["info", package, "--limit-output"])
            .await?;

        if !output.status.success() {
            return Ok(None);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let packages = self.parse_search_output(&stdout);
        Ok(packages.into_iter().next())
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
    fn parses_search_and_installed_package_rows() {
        let manager = ChocolateyManager::new();
        let found = manager.parse_search_output(
            "curl 8.5.0 Transfer data with URLs\nInvalid row\nvim 9.1.0 Text editor\n",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "curl");
        assert_eq!(
            found[0].description.as_deref(),
            Some("Transfer data with URLs")
        );

        let installed = manager.parse_list_output("curl 8.5.0\nvim 9.1.0\ninvalid row extra\n");
        assert_eq!(installed.len(), 2);
        assert!(installed.iter().all(|package| package.installed));
        assert_eq!(installed[1].version, "9.1.0");
    }
}
