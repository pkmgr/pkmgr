use crate::core::{
    platform::{PackageManager as PlatformPackageManager, PlatformInfo},
    traits::PackageManager,
};
use anyhow::Result;

pub mod apt;
pub mod chocolatey;
pub mod dnf;
pub mod homebrew;
pub mod native;
pub mod pacman;
pub mod scoop;
pub mod winget;

pub struct PackageManagerFactory;

impl PackageManagerFactory {
    pub fn create(platform_info: &PlatformInfo) -> Result<Box<dyn PackageManager>> {
        let primary_manager = platform_info
            .primary_package_manager()
            .ok_or_else(|| anyhow::anyhow!("No package manager detected"))?;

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
}
