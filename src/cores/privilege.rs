use anyhow::{Result, bail};
use std::path::PathBuf;
use std::process::Command;

use crate::core::platform::{Platform, PlatformInfo};
use crate::ui::output::Output;

pub struct PrivilegeManager {
    platform: PlatformInfo,
    output: Output,
}

impl PrivilegeManager {
    pub fn new(output: Output) -> Result<Self> {
        Ok(Self {
            platform: Platform::detect()?,
            output,
        })
    }

    pub fn is_root(&self) -> bool {
        #[cfg(unix)]
        {
            unsafe { libc::geteuid() == 0 }
        }

        #[cfg(windows)]
        {
            self.check_windows_admin()
        }

        #[cfg(not(any(unix, windows)))]
        {
            false
        }
    }

    pub fn has_privileges(&self) -> PrivilegeStatus {
        if self.is_root() {
            return PrivilegeStatus::Root;
        }

        match self.platform.platform {
            Platform::Linux | Platform::MacOs if self.is_in_sudo_group() => {
                PrivilegeStatus::Available
            }
            Platform::Windows if self.check_windows_elevation() => PrivilegeStatus::Available,
            _ => PrivilegeStatus::None,
        }
    }

    fn is_in_sudo_group(&self) -> bool {
        #[cfg(unix)]
        if let Ok(output) = Command::new("groups").output() {
            let groups = String::from_utf8_lossy(&output.stdout);
            return groups
                .split_whitespace()
                .any(|group| matches!(group, "sudo" | "wheel" | "admin"));
        }
        false
    }

    #[cfg(windows)]
    fn check_windows_admin(&self) -> bool {
        Command::new("net")
            .arg("session")
            .output()
            .is_ok_and(|output| output.status.success())
    }

    #[cfg(windows)]
    fn check_windows_elevation(&self) -> bool {
        self.check_windows_admin()
    }

    #[cfg(not(windows))]
    fn check_windows_elevation(&self) -> bool {
        false
    }

    pub fn escalate_command(&self, command: &[String], operation: &str) -> Result<Vec<String>> {
        if self.is_root() {
            return Ok(command.to_vec());
        }
        bail!(
            "{operation} requires administrator privileges. Rerun the command explicitly with the platform's administrator mechanism."
        );
    }

    pub fn check_configuration(&self) -> Result<()> {
        self.output.section("Current Privilege Status");
        match self.has_privileges() {
            PrivilegeStatus::Root => self.output.success("Running with administrator privileges"),
            PrivilegeStatus::Available => self.output.info(
                "Administrator access may be available; pkmgr will not elevate commands automatically",
            ),
            PrivilegeStatus::None => self.output.info(
                "No administrator access detected; user-scope features remain available",
            ),
        }
        Ok(())
    }

    pub fn determine_install_location(&self, prefer_user: bool) -> InstallLocation {
        let _ = prefer_user;
        InstallLocation::User
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PrivilegeStatus {
    Root,
    Available,
    None,
}

impl PrivilegeStatus {
    pub fn can_escalate(&self) -> bool {
        matches!(self, PrivilegeStatus::Root | PrivilegeStatus::Available)
    }

    pub fn is_passwordless(&self) -> bool {
        matches!(self, PrivilegeStatus::Root)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstallLocation {
    System,
    User,
}

impl InstallLocation {
    pub fn base_dir(&self) -> PathBuf {
        match self {
            InstallLocation::System => PathBuf::from("/usr/local"),
            InstallLocation::User => dirs::home_dir()
                .map(|home| home.join(".local"))
                .unwrap_or_else(|| PathBuf::from("~/.local")),
        }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.base_dir().join("bin")
    }

    pub fn share_dir(&self) -> PathBuf {
        self.base_dir()
            .join("share")
            .join(crate::core::build_info::INTERNAL_ORG)
            .join(crate::core::build_info::INTERNAL_NAME)
    }

    pub fn config_dir(&self) -> PathBuf {
        match self {
            InstallLocation::System => PathBuf::from("/etc")
                .join(crate::core::build_info::INTERNAL_ORG)
                .join(crate::core::build_info::INTERNAL_NAME),
            InstallLocation::User => {
                crate::core::config::Config::get_config_dir().unwrap_or_else(|_| {
                    PathBuf::from("~/.config")
                        .join(crate::core::build_info::INTERNAL_ORG)
                        .join(crate::core::build_info::INTERNAL_NAME)
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privilege_status_reports_whether_elevation_is_available() {
        assert!(PrivilegeStatus::Root.can_escalate());
        assert!(PrivilegeStatus::Available.can_escalate());
        assert!(!PrivilegeStatus::None.can_escalate());
        assert!(PrivilegeStatus::Root.is_passwordless());
        assert!(!PrivilegeStatus::Available.is_passwordless());
        assert!(!PrivilegeStatus::None.is_passwordless());
    }

    #[test]
    fn system_install_paths_use_the_system_prefix_and_stable_identity() {
        let location = InstallLocation::System;
        let identity = PathBuf::from(crate::core::build_info::INTERNAL_ORG)
            .join(crate::core::build_info::INTERNAL_NAME);

        assert_eq!(location.base_dir(), PathBuf::from("/usr/local"));
        assert_eq!(location.bin_dir(), PathBuf::from("/usr/local/bin"));
        assert_eq!(
            location.share_dir(),
            PathBuf::from("/usr/local/share").join(identity.clone())
        );
        assert_eq!(location.config_dir(), PathBuf::from("/etc").join(identity));
    }

    #[test]
    fn manager_always_selects_user_scope_without_escalating() {
        let manager = PrivilegeManager {
            platform: PlatformInfo {
                platform: Platform::Linux,
                architecture: crate::core::platform::Architecture::X86_64,
                package_managers: Vec::new(),
                distribution: None,
                version: None,
            },
            output: Output::with_ui_mode(
                "never".to_string(),
                false,
                crate::core::ui_mode::DetectedUiMode::Cli,
            ),
        };

        assert_eq!(
            manager.determine_install_location(true),
            InstallLocation::User
        );
        assert_eq!(
            manager.determine_install_location(false),
            InstallLocation::User
        );
    }
}
