use super::{validate_package_argument, validate_package_arguments};
use crate::core::platform::PackageManager as PlatformPackageManager;
use crate::core::process::Command;
use crate::core::{InstallResult, PackageInfo, PackageManager, SearchResult};
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use std::collections::{HashMap, HashSet};
use std::process::Output;

#[derive(Debug, Clone, Copy)]
enum Operation {
    Search,
    Install,
    Remove,
    Refresh,
    Upgrade,
    ListInstalled,
}

#[derive(Debug, PartialEq, Eq)]
struct CommandPlan {
    program: &'static str,
    args: Vec<String>,
    requires_admin: bool,
}

pub struct NativeManager {
    manager: PlatformPackageManager,
}

impl NativeManager {
    pub fn new(manager: PlatformPackageManager) -> Result<Self> {
        if !matches!(
            manager.clone(),
            PlatformPackageManager::Yum
                | PlatformPackageManager::Zypper
                | PlatformPackageManager::Apk
                | PlatformPackageManager::Emerge
                | PlatformPackageManager::Xbps
                | PlatformPackageManager::Pkg
                | PlatformPackageManager::PkgAdd
                | PlatformPackageManager::Pkgin
                | PlatformPackageManager::MacPorts
        ) {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.native.manager_unsupported",
                    &[("manager", &manager.to_string())]
                )
            );
        }
        Ok(Self { manager })
    }

    fn program(&self) -> &'static str {
        match &self.manager {
            PlatformPackageManager::Yum => "yum",
            PlatformPackageManager::Zypper => "zypper",
            PlatformPackageManager::Apk => "apk",
            PlatformPackageManager::Emerge => "emerge",
            PlatformPackageManager::Xbps => "xbps-install",
            PlatformPackageManager::Pkg => "pkg",
            PlatformPackageManager::PkgAdd => "pkg_add",
            PlatformPackageManager::Pkgin => "pkgin",
            PlatformPackageManager::MacPorts => "port",
            _ => "unsupported",
        }
    }

    fn plan(&self, operation: Operation, values: &[String]) -> Result<CommandPlan> {
        validate_package_arguments(values, matches!(operation, Operation::Search))?;
        if matches!(operation, Operation::Search) && values.is_empty() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.native.a.package.search.query.is.required"
                )
            );
        }
        if matches!(operation, Operation::Install | Operation::Remove) && values.is_empty() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.native.at.least.one.package.name.is.required"
                )
            );
        }
        let program = match (&self.manager, operation) {
            (PlatformPackageManager::PkgAdd, Operation::Search | Operation::ListInstalled) => {
                "pkg_info"
            }
            (PlatformPackageManager::PkgAdd, Operation::Remove) => "pkg_delete",
            (PlatformPackageManager::Xbps, Operation::Search | Operation::ListInstalled) => {
                "xbps-query"
            }
            _ => self.program(),
        };
        let mut args: Vec<String> = Vec::new();
        let mut requires_admin = false;

        match (self.manager.clone(), operation) {
            (PlatformPackageManager::Yum, Operation::Search) => {
                args.extend(["search".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Yum, Operation::Install) => {
                args.extend(["install".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Yum, Operation::Remove) => {
                args.extend(["remove".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Yum, Operation::Refresh) => {
                args.extend(["makecache".to_string()]);
                requires_admin = true;
            }
            (PlatformPackageManager::Yum, Operation::Upgrade) => {
                args.extend(["update".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Yum, Operation::ListInstalled) => {
                args.extend(["list".to_string(), "installed".to_string()]);
            }
            (PlatformPackageManager::Zypper, Operation::Search) => {
                args.extend(["search".to_string(), "--details".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Zypper, Operation::Install) => {
                args.extend(["--non-interactive".to_string(), "install".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Zypper, Operation::Remove) => {
                args.extend(["--non-interactive".to_string(), "remove".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Zypper, Operation::Refresh) => {
                args.extend(["--non-interactive".to_string(), "refresh".to_string()]);
                requires_admin = true;
            }
            (PlatformPackageManager::Zypper, Operation::Upgrade) => {
                args.extend(["--non-interactive".to_string(), "update".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Zypper, Operation::ListInstalled) => {
                args.extend([
                    "search".to_string(),
                    "--installed-only".to_string(),
                    "--details".to_string(),
                ]);
            }
            (PlatformPackageManager::Apk, Operation::Search) => {
                args.extend(["search".to_string(), "-v".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Apk, Operation::Install) => {
                args.push("add".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Apk, Operation::Remove) => {
                args.push("del".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Apk, Operation::Refresh) => {
                args.push("update".to_string());
                requires_admin = true;
            }
            (PlatformPackageManager::Apk, Operation::Upgrade) => {
                args.push("upgrade".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Apk, Operation::ListInstalled) => {
                args.extend(["info".to_string(), "-v".to_string()]);
            }
            (PlatformPackageManager::Emerge, Operation::Search) => {
                args.extend(["--search".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Emerge, Operation::Install) => {
                args.extend(["--ask=n".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Emerge, Operation::Remove) => {
                args.extend(["--unmerge".to_string(), "--ask=n".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Emerge, Operation::Refresh) => {
                args.extend(["--sync".to_string()]);
                requires_admin = true;
            }
            (PlatformPackageManager::Emerge, Operation::Upgrade) => {
                args.extend([
                    "--update".to_string(),
                    "--deep".to_string(),
                    "--newuse".to_string(),
                ]);
                if values.is_empty() {
                    args.push("@world".to_string());
                } else {
                    args.extend(values.iter().cloned());
                }
                requires_admin = true;
            }
            (PlatformPackageManager::Xbps, Operation::Search) => {
                args.extend(["-Rs".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Xbps, Operation::Install) => {
                args.extend(["-S".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Xbps, Operation::Remove) => {
                args.extend(["-R".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Xbps, Operation::Refresh) => {
                args.extend(["-S".to_string()]);
                requires_admin = true;
            }
            (PlatformPackageManager::Xbps, Operation::Upgrade) => {
                args.extend(["-Su".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Xbps, Operation::ListInstalled) => {
                args.extend(["-l".to_string()]);
            }
            (PlatformPackageManager::Pkg, Operation::Search) => {
                args.push("search".to_string());
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Pkg, Operation::Install) => {
                args.extend(["install".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkg, Operation::Remove) => {
                args.extend(["delete".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkg, Operation::Refresh) => {
                args.extend(["update".to_string(), "-f".to_string()]);
                requires_admin = true;
            }
            (PlatformPackageManager::Pkg, Operation::Upgrade) => {
                args.extend(["upgrade".to_string(), "-y".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkg, Operation::ListInstalled) => {
                args.push("info".to_string());
            }
            (PlatformPackageManager::PkgAdd, Operation::Search) => {
                args.extend(["-Q".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::PkgAdd, Operation::Install) => {
                args.extend(["-I".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::PkgAdd, Operation::Remove) => {
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::PkgAdd, Operation::Refresh) => {
                bail!(
                    "{}",
                    crate::common::i18n::text(
                        "domain.managers.native.openbsd.pkg.add.has.no.separate.metadata.refresh.operat"
                    )
                )
            }
            (PlatformPackageManager::PkgAdd, Operation::Upgrade) => {
                args.push("-u".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::PkgAdd, Operation::ListInstalled) => {
                args.extend(["-a".to_string()]);
            }
            (PlatformPackageManager::Pkgin, Operation::Search) => {
                args.extend(["search".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::Pkgin, Operation::Install) => {
                args.extend(["-y".to_string(), "install".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkgin, Operation::Remove) => {
                args.extend(["-y".to_string(), "remove".to_string()]);
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkgin, Operation::Refresh) => {
                args.push("update".to_string());
                requires_admin = true;
            }
            (PlatformPackageManager::Pkgin, Operation::Upgrade) => {
                args.extend(["-y".to_string()]);
                if values.is_empty() {
                    args.push("full-upgrade".to_string());
                } else {
                    args.push("upgrade".to_string());
                    args.extend(values.iter().cloned());
                }
                requires_admin = true;
            }
            (PlatformPackageManager::Pkgin, Operation::ListInstalled) => {
                args.push("list".to_string());
            }
            (PlatformPackageManager::MacPorts, Operation::Search) => {
                args.extend(["search".to_string()]);
                args.extend(values.iter().cloned());
            }
            (PlatformPackageManager::MacPorts, Operation::Install) => {
                args.push("install".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::MacPorts, Operation::Remove) => {
                args.push("uninstall".to_string());
                args.extend(values.iter().cloned());
                requires_admin = true;
            }
            (PlatformPackageManager::MacPorts, Operation::Refresh) => {
                args.push("selfupdate".to_string());
                requires_admin = true;
            }
            (PlatformPackageManager::MacPorts, Operation::Upgrade) => {
                args.push("upgrade".to_string());
                if values.is_empty() {
                    args.push("outdated".to_string());
                } else {
                    args.extend(values.iter().cloned());
                }
                requires_admin = true;
            }
            (PlatformPackageManager::MacPorts, Operation::ListInstalled) => {
                args.push("installed".to_string());
            }
            _ => bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.managers.native.operation_unsupported",
                    &[("manager", &self.manager.to_string())]
                )
            ),
        }

        Ok(CommandPlan {
            program,
            args,
            requires_admin,
        })
    }

    async fn run(&self, plan: &CommandPlan) -> Result<Output> {
        #[cfg(unix)]
        if plan.requires_admin && unsafe { libc::geteuid() != 0 } {
            bail!(
                "{} requires administrator privileges; rerun the requested pkmgr operation explicitly with sudo",
                self.manager
            );
        }

        Command::new(plan.program)
            .args(&plan.args)
            .output()
            .await
            .with_context(|| {
                crate::common::i18n::text_with(
                    "domain.managers.native.run_command",
                    &[("manager", &self.manager.to_string())],
                )
            })
    }

    fn ensure_success(&self, output: Output) -> Result<String> {
        if !output.status.success() {
            bail!(
                "{} failed: {}",
                self.manager,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn parse_output(&self, output: &str, installed: bool) -> Vec<PackageInfo> {
        match &self.manager {
            PlatformPackageManager::Zypper => parse_zypper(output, installed),
            PlatformPackageManager::Emerge => parse_emerge(output),
            PlatformPackageManager::MacPorts => parse_macports(output, installed),
            PlatformPackageManager::Yum if installed => parse_yum_installed(output),
            PlatformPackageManager::Yum => parse_yum_search(output),
            PlatformPackageManager::Xbps => parse_xbps(output, installed),
            _ => parse_versioned_lines(output, self.manager_name(), installed),
        }
    }

    fn manager_name(&self) -> &'static str {
        match &self.manager {
            PlatformPackageManager::Yum => "yum",
            PlatformPackageManager::Zypper => "zypper",
            PlatformPackageManager::Apk => "apk",
            PlatformPackageManager::Emerge => "emerge",
            PlatformPackageManager::Xbps => "xbps",
            PlatformPackageManager::Pkg => "pkg",
            PlatformPackageManager::PkgAdd => "pkg_add",
            PlatformPackageManager::Pkgin => "pkgin",
            PlatformPackageManager::MacPorts => "macports",
            _ => "native",
        }
    }
}

#[async_trait]
impl PackageManager for NativeManager {
    fn name(&self) -> &str {
        self.manager_name()
    }

    async fn is_available(&self) -> bool {
        which::which(self.program()).is_ok()
            && (self.manager != PlatformPackageManager::Xbps || which::which("xbps-query").is_ok())
    }

    async fn search(&self, query: &str) -> Result<SearchResult> {
        let output = self.ensure_success(
            self.run(&self.plan(Operation::Search, &[query.to_string()])?)
                .await?,
        )?;
        let packages = self.parse_output(&output, false);
        let total_count = packages.len();
        Ok(SearchResult {
            packages,
            total_count,
        })
    }

    async fn install(&self, packages: &[String]) -> Result<InstallResult> {
        self.ensure_success(self.run(&self.plan(Operation::Install, packages)?).await?)?;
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
        self.ensure_success(self.run(&self.plan(Operation::Remove, packages)?).await?)?;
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
        let plan = self.plan(Operation::Refresh, &[])?;
        let output = self.run(&plan).await?;
        self.ensure_success(output)?;
        Ok(())
    }

    async fn upgrade(&self, packages: Option<&[String]>) -> Result<InstallResult> {
        let packages = packages.unwrap_or_default();
        self.ensure_success(self.run(&self.plan(Operation::Upgrade, packages)?).await?)?;
        Ok(InstallResult {
            success: true,
            message: super::package_upgrade_message(
                crate::common::i18n::current_language(),
                Some(packages),
                None,
            ),
            packages_installed: packages.to_vec(),
        })
    }

    async fn list_installed(&self) -> Result<Vec<PackageInfo>> {
        if self.manager == PlatformPackageManager::Emerge {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.managers.native.installed.package.listing.for.emerge.requires.optional"
                )
            )
        }
        let output =
            self.ensure_success(self.run(&self.plan(Operation::ListInstalled, &[])?).await?)?;
        Ok(self.parse_output(&output, true))
    }

    async fn info(&self, package: &str) -> Result<Option<PackageInfo>> {
        validate_package_argument(package, false)?;
        bail!(
            "Package detail lookup is not supported reliably for {}",
            self.manager
        )
    }

    async fn is_installed(&self, packages: &[String]) -> Result<HashMap<String, bool>> {
        validate_package_arguments(packages, false)?;
        let installed = self
            .list_installed()
            .await?
            .into_iter()
            .map(|package| package.name)
            .collect::<HashSet<_>>();
        Ok(packages
            .iter()
            .map(|package| (package.clone(), installed.contains(package)))
            .collect())
    }
}

fn parse_versioned_lines(output: &str, source: &str, installed: bool) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with("---") || line.starts_with("Last ") {
                return None;
            }
            let token = line.split_whitespace().next()?;
            let token = token.trim_matches(['[', ']', '*']);
            let (name, version) = split_version(token)?;
            let description = line
                .split_once(':')
                .map(|(_, description)| description.trim().to_string())
                .filter(|description| !description.is_empty());
            Some(PackageInfo {
                name: name.to_string(),
                version: version.to_string(),
                description,
                size: None,
                installed,
                source: source.to_string(),
            })
        })
        .collect()
}

fn parse_yum_search(output: &str) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let (name, description) = line.trim().split_once(" : ")?;
            let name = strip_architecture(name.trim());
            if name.is_empty() {
                return None;
            }
            Some(PackageInfo {
                name: name.to_string(),
                version: "unknown".to_string(),
                description: Some(description.trim().to_string()).filter(|value| !value.is_empty()),
                size: None,
                installed: false,
                source: "yum".to_string(),
            })
        })
        .collect()
}

fn parse_yum_installed(output: &str) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = strip_architecture(parts.next()?);
            let version = parts.next()?;
            if name.is_empty() || name == "Installed" || name == "Available" {
                return None;
            }
            Some(PackageInfo {
                name: name.to_string(),
                version: version.to_string(),
                description: None,
                size: None,
                installed: true,
                source: "yum".to_string(),
            })
        })
        .collect()
}

fn strip_architecture(package: &str) -> &str {
    let Some((name, architecture)) = package.rsplit_once('.') else {
        return package;
    };
    if matches!(
        architecture,
        "x86_64" | "i686" | "aarch64" | "noarch" | "src"
    ) {
        name
    } else {
        package
    }
}

fn parse_xbps(output: &str, installed: bool) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let token = if let Some(rest) = line.strip_prefix("[*]") {
                rest.split_whitespace().next()?
            } else if let Some(rest) = line.strip_prefix("[ ]") {
                rest.split_whitespace().next()?
            } else {
                line.split_whitespace().next()?
            };
            let (name, version) = split_version(token)?;
            Some(PackageInfo {
                name: name.to_string(),
                version: version.to_string(),
                description: line
                    .split_once('(')
                    .and_then(|(_, value)| value.strip_suffix(')'))
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string),
                size: None,
                installed: installed || line.starts_with("[*]"),
                source: "xbps".to_string(),
            })
        })
        .collect()
}

fn parse_zypper(output: &str, installed: bool) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let columns = line.split('|').map(str::trim).collect::<Vec<_>>();
            if columns.len() < 5 || columns[1].is_empty() || columns[1] == "Name" {
                return None;
            }
            Some(PackageInfo {
                name: columns[1].to_string(),
                version: columns[3].to_string(),
                description: None,
                size: None,
                installed: installed || columns[0] == "i",
                source: "zypper".to_string(),
            })
        })
        .collect()
}

fn parse_emerge(output: &str) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix('*')?.trim();
            let atom = rest.split_whitespace().next()?;
            let version = rest.split_once('[')?.1.split(']').next()?.trim();
            if !atom.contains('/') || version.is_empty() {
                return None;
            }
            Some(PackageInfo {
                name: atom.to_string(),
                version: version.to_string(),
                description: None,
                size: None,
                installed: false,
                source: "emerge".to_string(),
            })
        })
        .collect()
}

fn parse_macports(output: &str, installed: bool) -> Vec<PackageInfo> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with("The following") || line.starts_with("No ports")
            {
                return None;
            }
            let (name, rest) = line.split_once('@')?;
            let version = rest.split_whitespace().next()?.trim_matches(['(', ')']);
            if name.is_empty() || version.is_empty() {
                return None;
            }
            Some(PackageInfo {
                name: name.to_string(),
                version: version.to_string(),
                description: None,
                size: None,
                installed,
                source: "macports".to_string(),
            })
        })
        .collect()
}

fn split_version(value: &str) -> Option<(&str, &str)> {
    value
        .match_indices('-')
        .rev()
        .find_map(|(index, _)| {
            let version = &value[index + 1..];
            version
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit())
                .then_some((&value[..index], version))
        })
        .filter(|(name, version)| !name.is_empty() && !version.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::PackageManager as PlatformPackageManager;

    fn manager(kind: PlatformPackageManager) -> NativeManager {
        NativeManager::new(kind).expect("supported native manager")
    }

    #[test]
    fn creates_command_plans_for_each_native_manager_without_escalation() {
        let package = vec!["curl".to_string()];
        for (kind, program, prefix) in [
            (PlatformPackageManager::Yum, "yum", vec!["install", "-y"]),
            (
                PlatformPackageManager::Zypper,
                "zypper",
                vec!["--non-interactive", "install"],
            ),
            (PlatformPackageManager::Apk, "apk", vec!["add"]),
            (PlatformPackageManager::Emerge, "emerge", vec!["--ask=n"]),
            (PlatformPackageManager::Xbps, "xbps-install", vec!["-S"]),
            (PlatformPackageManager::Pkg, "pkg", vec!["install", "-y"]),
            (PlatformPackageManager::PkgAdd, "pkg_add", vec!["-I"]),
            (
                PlatformPackageManager::Pkgin,
                "pkgin",
                vec!["-y", "install"],
            ),
            (PlatformPackageManager::MacPorts, "port", vec!["install"]),
        ] {
            let plan = manager(kind)
                .plan(Operation::Install, &package)
                .expect("plan install");
            assert_eq!(plan.program, program);
            assert_eq!(
                plan.args
                    .iter()
                    .take(prefix.len())
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                prefix
            );
            assert!(plan.requires_admin);
            assert_eq!(plan.args.last().map(String::as_str), Some("curl"));
        }
    }

    #[test]
    fn rejects_option_like_or_shell_injected_values_and_refreshless_pkg_add() {
        let yum = manager(PlatformPackageManager::Yum);
        assert!(
            yum.plan(Operation::Install, &["--help".to_string()])
                .is_err()
        );
        let search = yum
            .plan(Operation::Search, &["curl;id".to_string()])
            .expect("search terms are passed as literal arguments");
        assert_eq!(search.args.last().map(String::as_str), Some("curl;id"));
        assert!(
            yum.plan(Operation::Search, &["text editor".to_string()])
                .is_ok()
        );
        assert!(yum.plan(Operation::Install, &[]).is_err());
        assert!(
            manager(PlatformPackageManager::PkgAdd)
                .plan(Operation::Refresh, &[])
                .is_err()
        );
        assert_eq!(
            manager(PlatformPackageManager::PkgAdd)
                .plan(Operation::Search, &["curl".to_string()])
                .expect("pkg_info search")
                .program,
            "pkg_info"
        );
        assert_eq!(
            manager(PlatformPackageManager::PkgAdd)
                .plan(Operation::Remove, &["curl".to_string()])
                .expect("pkg_delete remove")
                .program,
            "pkg_delete"
        );
        let xbps = manager(PlatformPackageManager::Xbps);
        assert_eq!(
            xbps.plan(Operation::Search, &["curl".to_string()])
                .expect("xbps-query search")
                .program,
            "xbps-query"
        );
        assert_eq!(
            xbps.plan(Operation::ListInstalled, &[])
                .expect("xbps-query listing")
                .program,
            "xbps-query"
        );
        assert!(NativeManager::new(PlatformPackageManager::Apt).is_err());
    }

    #[test]
    fn plans_keep_queries_unprivileged_and_mutating_operations_explicitly_privileged() {
        let zypper = manager(PlatformPackageManager::Zypper);
        let search = zypper
            .plan(Operation::Search, &["text editor".to_string()])
            .expect("search plan");
        assert!(!search.requires_admin);
        assert_eq!(search.args.last().map(String::as_str), Some("text editor"));

        let refresh = zypper.plan(Operation::Refresh, &[]).expect("refresh plan");
        assert!(refresh.requires_admin);
        assert!(!refresh.args.iter().any(|argument| argument == "sudo"));
    }

    #[tokio::test]
    async fn unsupported_queries_return_errors_instead_of_empty_successes() {
        let emerge = manager(PlatformPackageManager::Emerge);
        let error = emerge
            .list_installed()
            .await
            .expect_err("emerge listing requires optional qlist support");
        assert!(error.to_string().contains("qlist"));

        let error = emerge
            .info(&crate::common::i18n::text("domain.managers.native.curl"))
            .await
            .expect_err("unsupported package info must not look like missing package");
        assert!(error.to_string().contains("not supported reliably"));
    }

    #[test]
    fn parses_versioned_packages_and_native_table_formats() {
        let parsed = parse_versioned_lines(
            "curl-8.5.0-r0 description\ninvalid row\nopenssl-3.2.1-r1 OpenSSL toolkit\n",
            "apk",
            true,
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "curl");
        assert_eq!(parsed[0].version, "8.5.0-r0");
        assert!(parsed[0].installed);

        let yum_search = parse_yum_search("curl.x86_64 : Transfer data with URLs\n");
        assert_eq!(yum_search[0].name, "curl");
        assert_eq!(
            yum_search[0].description.as_deref(),
            Some("Transfer data with URLs")
        );
        let yum_installed = parse_yum_installed("curl.x86_64 8.5.0-1 @updates\n");
        assert_eq!(yum_installed[0].name, "curl");
        assert_eq!(yum_installed[0].version, "8.5.0-1");

        let xbps = parse_xbps(
            "[*] curl-8.5.0_1 (HTTP client)\n[ ] vim-9.1.0_2 (editor)\n",
            false,
        );
        assert_eq!(xbps.len(), 2);
        assert_eq!(xbps[0].name, "curl");
        assert!(xbps[0].installed);
        assert_eq!(xbps[1].version, "9.1.0_2");

        let zypper = parse_zypper(
            "S | Name | Type | Version | Arch | Repository\n--+------+-------+---------+------+----------\ni | curl | package | 8.5.0 | x86_64 | repo\n",
            false,
        );
        assert_eq!(zypper.len(), 1);
        assert_eq!(zypper[0].name, "curl");
        assert!(zypper[0].installed);

        let ports = parse_macports(
            "The following ports are currently installed:\n  curl @8.5.0_1 (active)\n",
            true,
        );
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].version, "8.5.0_1");
    }

    #[test]
    fn parses_emerge_search_atoms() {
        let parsed = parse_emerge("*  sys-apps/portage [3.0.50]\n*  net-misc/curl [8.5.0]\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "sys-apps/portage");
        assert_eq!(parsed[0].version, "3.0.50");
    }
}
