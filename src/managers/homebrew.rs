use super::{validate_package_argument, validate_package_arguments};
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;

pub struct HomebrewManager;

impl HomebrewManager {
    pub fn new() -> Self {
        Self
    }

    async fn run_command(&self, args: &[&str]) -> Result<String> {
        let output = Command::new("brew")
            .args(args)
            .env("HOMEBREW_NO_AUTO_UPDATE", "1") // Disable auto-update during operations
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context(crate::common::i18n::text(
                "domain.managers.homebrew.failed.to.execute.brew.command",
            ))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.homebrew.command_failed",
                    &[("manager", "Brew"), ("details", stderr.trim())]
                )
            );
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn parse_search_json(&self, json_output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        if let Ok(data) = serde_json::from_str::<Value>(json_output) {
            if let Some(formulae) = data.get("formulae").and_then(|v| v.as_array()) {
                for formula in formulae {
                    if let (Some(name), Some(version), Some(desc)) = (
                        formula.get("name").and_then(|v| v.as_str()),
                        formula.get("version").and_then(|v| v.as_str()),
                        formula.get("desc").and_then(|v| v.as_str()),
                    ) {
                        packages.push(PackageInfo {
                            name: name.to_string(),
                            version: version.to_string(),
                            description: Some(desc.to_string()),
                            size: None,
                            installed: false,
                            source: "homebrew".to_string(),
                        });
                    }
                }
            }

            if let Some(casks) = data.get("casks").and_then(|v| v.as_array()) {
                for cask in casks {
                    if let (Some(token), Some(version), Some(name)) = (
                        cask.get("token").and_then(|v| v.as_str()),
                        cask.get("version").and_then(|v| v.as_str()),
                        cask.get("name")
                            .and_then(|v| v.as_array())
                            .and_then(|arr| arr.first())
                            .and_then(|v| v.as_str()),
                    ) {
                        packages.push(PackageInfo {
                            name: token.to_string(),
                            version: version.to_string(),
                            description: Some(name.to_string()),
                            size: None,
                            installed: false,
                            source: "homebrew".to_string(),
                        });
                    }
                }
            }
        }

        packages
    }

    fn parse_list_output(&self, list_output: &str) -> Vec<PackageInfo> {
        let mut packages = Vec::new();

        for line in list_output.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                packages.push(PackageInfo {
                    name: parts[0].to_string(),
                    version: parts[1].to_string(),
                    description: None,
                    size: None,
                    installed: true,
                    source: "homebrew".to_string(),
                });
            }
        }

        packages
    }

    fn parse_info_json(&self, json_output: &str) -> Option<PackageInfo> {
        if let Ok(data) = serde_json::from_str::<Value>(json_output)
            && let Some(formula_array) = data.as_array()
            && let Some(formula) = formula_array.first()
        {
            let name = formula.get("name").and_then(|v| v.as_str())?;
            let version = formula.get("version").and_then(|v| v.as_str())?;
            let desc = formula
                .get("desc")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            // Check if installed
            let installed = formula
                .get("installed")
                .and_then(|v| v.as_array())
                .map(|arr| !arr.is_empty())
                .unwrap_or(false);

            return Some(PackageInfo {
                name: name.to_string(),
                version: version.to_string(),
                description: desc,
                size: None,
                installed,
                source: "homebrew".to_string(),
            });
        }

        None
    }
}

impl Default for HomebrewManager {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PackageManager for HomebrewManager {
    fn name(&self) -> &str {
        "homebrew"
    }

    async fn is_available(&self) -> bool {
        which::which("brew").is_ok()
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        validate_package_argument(query, true)?;
        let output = self.run_command(&["search", query, "--json"]).await?;
        let packages = self.parse_search_json(&output);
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

        let _output = self.run_command(&args).await?;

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
        let mut args = vec!["uninstall"];
        for package in packages {
            args.push(package);
        }

        let _output = self.run_command(&args).await?;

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
        self.run_command(&["update"]).await?;
        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        if let Some(packages) = packages {
            validate_package_arguments(packages, false)?;
        }
        let args = if let Some(pkgs) = packages {
            let mut args = vec!["upgrade"];
            for package in pkgs {
                args.push(package);
            }
            args
        } else {
            vec!["upgrade"]
        };

        let _output = self.run_command(&args).await?;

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
        let output = self.run_command(&["list", "--versions"]).await?;
        Ok(self.parse_list_output(&output))
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        match self.run_command(&["info", package, "--json"]).await {
            Ok(output) => Ok(self.parse_info_json(&output)),
            Err(_) => Ok(None),
        }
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
    fn parses_formula_and_cask_search_json() {
        let manager = HomebrewManager::new();
        let packages = manager.parse_search_json(
            r#"{"formulae":[{"name":"wget","version":"1.25.0","desc":"Network downloader"},{"name":"invalid"}],"casks":[{"token":"firefox","version":"128.0","name":["Firefox"]}]}"#,
        );
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "wget");
        assert_eq!(
            packages[0].description.as_deref(),
            Some("Network downloader")
        );
        assert_eq!(packages[1].name, "firefox");
        assert_eq!(packages[1].description.as_deref(), Some("Firefox"));
        assert!(manager.parse_search_json("invalid json").is_empty());
    }

    #[test]
    fn parses_installed_list_and_info_state() {
        let manager = HomebrewManager::new();
        let installed = manager.parse_list_output("git 2.45.0\nnode 22.0.0\n");
        assert_eq!(installed.len(), 2);
        assert_eq!(installed[0].name, "git");
        assert!(installed[0].installed);

        let info = manager
            .parse_info_json(
                r#"[{"name":"git","version":"2.45.0","desc":"Version control","installed":[{"version":"2.45.0"}]}]"#,
            )
            .expect("formula info");
        assert!(info.installed);
        assert_eq!(info.description.as_deref(), Some("Version control"));
        assert!(manager.parse_info_json("{}").is_none());
    }
}
