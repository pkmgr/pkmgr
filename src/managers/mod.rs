use crate::core::{
    platform::{PackageManager as PlatformPackageManager, PlatformInfo},
    traits::PackageManager,
};
use anyhow::{Result, bail};

pub mod apt;
pub mod chocolatey;
pub mod dnf;
pub mod homebrew;
pub mod native;
pub mod pacman;
pub mod scoop;
pub mod winget;

pub(crate) fn package_result_message(
    language: &str,
    installing: bool,
    packages: &[String],
    errors: &[(String, String)],
) -> String {
    packages
        .iter()
        .map(|package| {
            let failed = errors.iter().find(|(name, _)| name == package);
            let key = match (installing, failed.is_some()) {
                (true, true) => "commands.install.failed",
                (true, false) => "commands.install.success",
                (false, true) => "commands.remove.failed",
                (false, false) => "commands.remove.success",
            };
            let reason = failed.map_or("", |(_, reason)| reason.as_str());
            crate::common::i18n::text_with_for(
                language,
                key,
                &[("package", package), ("reason", reason)],
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn package_upgrade_message(
    language: &str,
    packages: Option<&[String]>,
    error: Option<&str>,
) -> String {
    let Some(packages) = packages.filter(|packages| !packages.is_empty()) else {
        return error.map_or_else(
            || crate::common::i18n::text_for(language, "commands.update.all_updated"),
            |reason| {
                crate::common::i18n::text_with_for(
                    language,
                    "commands.update.error",
                    &[("reason", reason)],
                )
            },
        );
    };
    packages
        .iter()
        .map(|package| {
            let (key, reason) = match error {
                Some(reason) => ("commands.update.package_failed", reason),
                None => ("commands.update.package_success", ""),
            };
            crate::common::i18n::text_with_for(
                language,
                key,
                &[("package", package), ("reason", reason)],
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn validate_package_argument(value: &str, allow_whitespace: bool) -> Result<()> {
    if value.trim().is_empty()
        || value.trim_start().starts_with('-')
        || value.chars().any(char::is_control)
        || (!allow_whitespace && value.chars().any(char::is_whitespace))
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.managers.mod.invalid.package.or.query.argument.value"
            )
        );
    }
    Ok(())
}

pub(crate) fn validate_package_arguments(values: &[String], allow_whitespace: bool) -> Result<()> {
    for value in values {
        validate_package_argument(value, allow_whitespace)?;
    }
    Ok(())
}

pub struct PackageManagerFactory;

impl PackageManagerFactory {
    pub fn create(platform_info: &PlatformInfo) -> Result<Box<dyn PackageManager>> {
        let primary_manager = platform_info.primary_package_manager().ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text(
                "domain.doctors.checker.message.no.package.manager.detected"
            ))
        })?;

        match primary_manager {
            PlatformPackageManager::Apt => Ok(Box::new(apt::AptManager::new())),
            PlatformPackageManager::Dnf => Ok(Box::new(dnf::DnfManager::new())),
            PlatformPackageManager::Pacman => Ok(Box::new(pacman::PacmanManager::new())),
            PlatformPackageManager::Homebrew => Ok(Box::new(homebrew::HomebrewManager::new())),
            PlatformPackageManager::Winget => Ok(Box::new(winget::WingetManager::new())),
            PlatformPackageManager::Chocolatey => {
                Ok(Box::new(chocolatey::ChocolateyManager::new()))
            }
            PlatformPackageManager::Scoop => Ok(Box::new(scoop::ScoopManager::new())),
            PlatformPackageManager::Yum
            | PlatformPackageManager::Zypper
            | PlatformPackageManager::Apk
            | PlatformPackageManager::Emerge
            | PlatformPackageManager::Xbps
            | PlatformPackageManager::Pkg
            | PlatformPackageManager::PkgAdd
            | PlatformPackageManager::Pkgin
            | PlatformPackageManager::MacPorts => Ok(Box::new(native::NativeManager::new(
                (*primary_manager).clone(),
            )?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::{Architecture, Platform};

    fn is_validation_error<T>(result: Result<T>) -> bool {
        result.err().is_some_and(|error| {
            error
                .to_string()
                .contains("Invalid package or query argument")
        })
    }

    fn platform_info(manager: PlatformPackageManager) -> PlatformInfo {
        PlatformInfo {
            platform: Platform::Linux,
            architecture: Architecture::X86_64,
            package_managers: vec![manager],
            distribution: None,
            version: None,
        }
    }

    #[test]
    fn factory_creates_each_supported_manager() {
        for (platform_manager, expected_name) in [
            (PlatformPackageManager::Apt, "apt"),
            (PlatformPackageManager::Dnf, "dnf"),
            (PlatformPackageManager::Pacman, "pacman"),
            (PlatformPackageManager::Homebrew, "homebrew"),
            (PlatformPackageManager::Winget, "winget"),
            (PlatformPackageManager::Chocolatey, "chocolatey"),
            (PlatformPackageManager::Scoop, "scoop"),
            (PlatformPackageManager::Yum, "yum"),
            (PlatformPackageManager::Zypper, "zypper"),
            (PlatformPackageManager::Apk, "apk"),
            (PlatformPackageManager::Emerge, "emerge"),
            (PlatformPackageManager::Xbps, "xbps"),
            (PlatformPackageManager::Pkg, "pkg"),
            (PlatformPackageManager::PkgAdd, "pkg_add"),
            (PlatformPackageManager::Pkgin, "pkgin"),
            (PlatformPackageManager::MacPorts, "macports"),
        ] {
            let manager = PackageManagerFactory::create(&platform_info(platform_manager))
                .expect("supported manager");
            assert_eq!(manager.name(), expected_name);
        }
    }

    #[test]
    fn factory_errors_when_no_manager_is_detected() {
        let mut no_manager = platform_info(PlatformPackageManager::Apt);
        no_manager.package_managers.clear();
        assert!(
            PackageManagerFactory::create(&no_manager)
                .err()
                .expect("missing manager error")
                .to_string()
                .contains("No package manager")
        );
    }

    #[test]
    fn package_result_messages_follow_the_requested_locale() {
        let packages = vec!["demo".to_owned()];
        assert_eq!(
            package_result_message("es", true, &packages, &[]),
            "✅ Se instaló demo"
        );
        assert_eq!(
            package_result_message("es", false, &packages, &[("demo".into(), "falló".into())]),
            "❌ No se pudo eliminar demo: falló"
        );
        assert_eq!(
            package_upgrade_message("es", None, None),
            "Todos los paquetes se actualizaron correctamente"
        );
    }

    #[test]
    fn package_arguments_reject_options_and_control_characters() {
        for value in ["--allow-unauthenticated", " -force", "pkg\nname", "\t"] {
            assert!(validate_package_argument(value, true).is_err(), "{value:?}");
        }
        assert!(validate_package_argument("search terms", true).is_ok());
        assert!(validate_package_argument("package name", false).is_err());
    }

    #[tokio::test]
    async fn every_adapter_rejects_option_inputs_before_running_tools() {
        let managers: Vec<Box<dyn PackageManager>> = vec![
            Box::new(apt::AptManager::new()),
            Box::new(dnf::DnfManager::new()),
            Box::new(pacman::PacmanManager::new()),
            Box::new(homebrew::HomebrewManager::new()),
            Box::new(chocolatey::ChocolateyManager::new()),
            Box::new(scoop::ScoopManager::new()),
            Box::new(winget::WingetManager::new()),
            Box::new(
                native::NativeManager::new(PlatformPackageManager::Yum)
                    .expect("native package manager"),
            ),
        ];
        let packages = vec!["--allow-unauthenticated".to_owned()];

        for manager in managers {
            assert!(is_validation_error(manager.search(" --help").await));
            assert!(is_validation_error(manager.install(&packages).await));
            assert!(is_validation_error(manager.remove(&packages).await));
            assert!(is_validation_error(manager.upgrade(Some(&packages)).await));
            assert!(is_validation_error(manager.info("--help").await));
            assert!(is_validation_error(manager.is_installed(&packages).await));
        }
    }
}
