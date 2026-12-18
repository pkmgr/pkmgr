use super::{Profile, get_profile_templates};
use crate::core::config::Config;
use crate::ui::output::Output;
use crate::ui::prompt::Prompt;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

pub struct ProfileManager {
    output: Output,
    prompt: Prompt,
    current_profile: Option<String>,
}

impl ProfileManager {
    pub fn new(output: Output) -> Self {
        let prompt = output.prompt();
        Self {
            output,
            prompt,
            current_profile: Self::get_current_profile().ok(),
        }
    }

    /// Get the current active profile
    fn get_current_profile() -> Result<String> {
        let current_file = Profile::profile_dir()?.join("current");
        read_current_profile(&current_file)
    }

    /// Set the current active profile
    fn set_current_profile(&mut self, name: &str) -> Result<()> {
        let current_file = Profile::profile_dir()?.join("current");
        write_current_profile(&current_file, name)?;

        self.current_profile = Some(name.to_string());
        Ok(())
    }

    /// List all profiles
    pub fn list(&self) -> Result<()> {
        self.output.section("Available Profiles");

        let profiles = Profile::list_all()?;

        if profiles.is_empty() {
            self.output.info("No profiles found");
            self.output
                .info("Create a profile with: pkmgr profile create <name>");
            return Ok(());
        }

        let current = self.current_profile.as_deref().unwrap_or("default");

        for profile_name in profiles {
            let is_current = profile_name == current;
            let marker = if is_current { " (current)" } else { "" };

            // Try to load profile to get description
            if let Ok(profile) = Profile::load(&profile_name) {
                if !profile.description.is_empty() {
                    self.output.info(&format!(
                        "{}{} - {}",
                        profile_name, marker, profile.description
                    ));
                } else {
                    self.output.info(&format!("{}{}", profile_name, marker));
                }

                // Show inheritance
                if let Some(ref parent) = profile.parent {
                    self.output.info(&format!("  └─ Inherits from: {}", parent));
                }
            } else {
                self.output.info(&format!("{}{}", profile_name, marker));
            }
        }

        Ok(())
    }

    /// Show detailed profile information
    pub fn show(&self, name: &str) -> Result<()> {
        let profile = Profile::load(name)?;
        self.display_profile(&profile);
        Ok(())
    }

    fn display_profile(&self, profile: &Profile) {
        self.output.section(&format!("Profile: {}", profile.name));

        if !profile.description.is_empty() {
            self.output
                .info(&format!("Description: {}", profile.description));
        }

        if let Some(ref parent) = profile.parent {
            self.output.info(&format!("Inherits from: {}", parent));
        }

        self.output.info(&format!(
            "Created: {}",
            crate::format::datetime(&profile.created)
        ));
        self.output.info(&format!(
            "Updated: {}",
            crate::format::datetime(&profile.updated)
        ));

        // Settings
        self.output.section("Settings");
        self.output.info(&format!(
            "Install location: {:?}",
            profile.settings.install_location
        ));
        self.output.info(&format!(
            "Prefer binary: {}",
            profile.settings.prefer_binary
        ));
        self.output.info(&format!(
            "Allow prerelease: {}",
            profile.settings.allow_prerelease
        ));
        self.output.info(&format!(
            "Parallel downloads: {}",
            profile.settings.parallel_downloads
        ));
        self.output
            .info(&format!("Auto cleanup: {}", profile.settings.auto_cleanup));
        self.output.info(&format!(
            "Verify signatures: {}",
            profile.settings.verify_signatures
        ));

        // Packages
        if !profile.packages.system.is_empty() {
            self.output.section("System Packages");
            for pkg in &profile.packages.system {
                let version = pkg
                    .version
                    .as_ref()
                    .map(|v| format!(" ({})", v))
                    .unwrap_or_default();
                self.output.info(&format!("  - {}{}", pkg.name, version));
            }
        }

        if !profile.packages.languages.is_empty() {
            self.output.section("Language Packages");
            for (lang, pkgs) in &profile.packages.languages {
                self.output.info(&format!("  {}:", lang));
                for pkg in pkgs {
                    let version = pkg
                        .version
                        .as_ref()
                        .map(|v| format!(" ({})", v))
                        .unwrap_or_default();
                    self.output.info(&format!("    - {}{}", pkg.name, version));
                }
            }
        }

        if !profile.packages.binaries.is_empty() {
            self.output.section("Binary Tools");
            for bin in &profile.packages.binaries {
                let version = bin
                    .version
                    .as_ref()
                    .map(|v| format!("@{}", v))
                    .unwrap_or_default();
                self.output
                    .info(&format!("  - {}{}", bin.repository, version));
            }
        }

        // Repositories
        if !profile.repositories.is_empty() {
            self.output.section("Repositories");
            for repo in &profile.repositories {
                let name = repo.name.as_ref().unwrap_or(&repo.url);
                let status = if repo.enabled { "enabled" } else { "disabled" };
                self.output.info(&format!("  - {} [{}]", name, status));
            }
        }

        // Environment
        if !profile.environment.is_empty() {
            self.output.section("Environment Variables");
            for (key, value) in &profile.environment {
                self.output.info(&format!("  {}={}", key, value));
            }
        }
    }

    /// Create a new profile
    pub async fn create(
        &self,
        name: &str,
        from_template: Option<String>,
        copy_current: bool,
    ) -> Result<()> {
        // Check if profile already exists
        if Profile::list_all()?.contains(&name.to_string()) {
            bail!("Profile '{}' already exists", name);
        }

        let profile = if let Some(template_name) = from_template {
            // Create from template
            let templates = get_profile_templates();
            let template = templates
                .iter()
                .find(|(n, _)| n == &template_name)
                .map(|(_, p)| p.clone())
                .ok_or_else(|| anyhow::anyhow!("Template '{}' not found", template_name))?;

            let mut profile = template;
            profile.name = name.to_string();
            profile.created = jiff::Timestamp::now();
            profile.updated = jiff::Timestamp::now();
            profile
        } else if copy_current {
            // Copy current system state
            self.create_from_current_state(name).await?
        } else {
            // Create empty profile
            let description = self.prompt.input("Profile description (optional): ")?;
            Profile::new(name.to_string()).with_description(description)
        };

        profile.save()?;

        self.output
            .success(&format!("Profile '{}' created successfully", name));

        if self.prompt.confirm("Set as current profile?")? {
            let mut manager = ProfileManager::new(self.output.clone());
            manager.use_profile(name).await?;
        }

        Ok(())
    }

    /// Create profile from current system state
    async fn create_from_current_state(&self, name: &str) -> Result<Profile> {
        self.output.progress("Capturing current system state...");

        let mut profile = Profile::new(name.to_string());
        profile.description =
            "Created from current system state (system packages and supported settings only)"
                .to_string();

        let platform = crate::core::platform::PlatformInfo::detect();
        let package_manager = crate::managers::PackageManagerFactory::create(&platform)?;
        if !package_manager.is_available().await {
            bail!(
                "Detected package manager '{}' is unavailable",
                package_manager.name()
            );
        }
        let installed = self
            .output
            .with_spinner(
                "Reading installed system packages",
                package_manager.list_installed(),
            )
            .await?;
        profile.packages.system = installed
            .into_iter()
            .map(|package| super::PackageSpec {
                name: package.name,
                version: Some(package.version),
                source: Some(package.source),
                options: Default::default(),
            })
            .collect();
        self.output.warn(
            "Capture includes native system packages and supported pkmgr settings; language packages, managed binaries, repositories, environment variables, and profile scripts are not discoverable from the current system APIs and were not captured",
        );

        // Capture current config settings
        if let Ok(config) = Config::load().await.context("loading config") {
            profile.settings.prefer_binary = config.defaults.prefer_binary;
            profile.settings.allow_prerelease = config.defaults.allow_prerelease;
            profile.settings.parallel_downloads = config.defaults.parallel_downloads;
            profile.settings.auto_cleanup = config.defaults.auto_cleanup;
            profile.settings.verify_signatures = config.security.verify_signatures;
        }

        Ok(profile)
    }

    /// Switch to a profile
    pub async fn use_profile(&mut self, name: &str) -> Result<()> {
        // Verify profile exists
        let profile = Profile::load(name)?;

        self.output
            .progress(&format!("Switching to profile '{}'", name));

        // Update current profile marker
        self.set_current_profile(name)?;

        // Apply profile settings to config
        self.apply_profile_settings(&profile).await?;

        self.output
            .success(&format!("Now using profile '{}'", name));

        Ok(())
    }

    /// Apply profile settings to configuration
    async fn apply_profile_settings(&self, profile: &Profile) -> Result<()> {
        if !profile.environment.is_empty() {
            bail!(
                "This profile contains environment variables, which pkmgr cannot apply to the parent shell; apply those values in your shell before selecting this profile"
            )
        }

        let mut config = Config::load().await?;

        // Update config with profile settings
        config.defaults.prefer_binary = profile.settings.prefer_binary;
        config.defaults.allow_prerelease = profile.settings.allow_prerelease;
        config.defaults.parallel_downloads = profile.settings.parallel_downloads;
        config.defaults.parallel_operations = profile.settings.parallel_operations;
        config.defaults.auto_cleanup = profile.settings.auto_cleanup;
        config.defaults.auto_update_check = profile.settings.auto_update_check;
        config.defaults.confirm_major_updates = profile.settings.confirm_major_updates;
        config.defaults.keep_downloads = profile.settings.keep_downloads;
        config.defaults.use_cache = profile.settings.use_cache;

        config.security.verify_signatures = profile.settings.verify_signatures;
        config.security.verify_checksums = profile.settings.verify_checksums;
        config.security.allow_untrusted = profile.settings.allow_untrusted;

        config.save().await?;

        Ok(())
    }

    /// Remove a profile
    pub fn remove(&self, name: &str) -> Result<()> {
        // Don't allow removing the current profile
        if self.current_profile.as_ref() == Some(&name.to_string()) {
            bail!("Cannot remove the currently active profile");
        }

        // Confirm deletion
        if !self
            .prompt
            .confirm(&format!("Delete profile '{}'?", name))?
        {
            self.output.info("Profile deletion cancelled");
            return Ok(());
        }

        Profile::delete(name)?;
        self.output.success(&format!("Profile '{}' removed", name));

        Ok(())
    }

    /// Edit a profile in the default editor
    pub fn edit(&self, name: &str) -> Result<()> {
        let profile_path = super::profile_path(&Profile::profile_dir()?, name)?;

        if !profile_path.exists() {
            bail!("Profile '{}' not found", name);
        }

        let editor = std::env::var("EDITOR").unwrap_or_else(|_| "nano".to_string());

        self.output.info(&format!("Opening profile in {}", editor));

        let status = std::process::Command::new(&editor)
            .arg(&profile_path)
            .status()
            .context("Failed to open editor")?;

        if status.success() {
            self.output.success("Profile edited successfully");
        } else {
            bail!("Editor exited with error");
        }

        Ok(())
    }

    /// Compare two profiles
    pub fn diff(&self, profile1: &str, profile2: &str) -> Result<()> {
        let p1 = Profile::load(profile1)?;
        let p2 = Profile::load(profile2)?;
        self.display_diff(profile1, profile2, &p1, &p2);
        Ok(())
    }

    fn display_diff(&self, profile1: &str, profile2: &str, p1: &Profile, p2: &Profile) {
        self.output
            .section(&format!("Comparing {} vs {}", profile1, profile2));

        // Compare settings
        if p1.settings.prefer_binary != p2.settings.prefer_binary {
            self.output.info(&format!(
                "Prefer binary: {} vs {}",
                p1.settings.prefer_binary, p2.settings.prefer_binary
            ));
        }

        // Compare packages
        let p1_system: std::collections::HashSet<_> =
            p1.packages.system.iter().map(|p| &p.name).collect();
        let p2_system: std::collections::HashSet<_> =
            p2.packages.system.iter().map(|p| &p.name).collect();

        let only_in_p1: Vec<_> = p1_system.difference(&p2_system).collect();
        let only_in_p2: Vec<_> = p2_system.difference(&p1_system).collect();

        if !only_in_p1.is_empty() {
            self.output.info(&format!(
                "\nOnly in {}: {}",
                profile1,
                only_in_p1
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }

        if !only_in_p2.is_empty() {
            self.output.info(&format!(
                "Only in {}: {}",
                profile2,
                only_in_p2
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }

    /// Apply a profile (install all packages)
    pub async fn apply(&self, name: &str) -> Result<()> {
        let profile = Profile::load(name)?;
        let package_manager = if profile.packages.system.is_empty() {
            None
        } else {
            let platform = crate::core::platform::PlatformInfo::detect();
            let manager = crate::managers::PackageManagerFactory::create(&platform)?;
            if !manager.is_available().await {
                bail!(
                    "Detected package manager '{}' is unavailable",
                    manager.name()
                );
            }
            Some(manager)
        };
        validate_profile_for_apply(
            &profile,
            package_manager.as_ref().map(|manager| manager.name()),
        )?;

        self.output.section(&format!("Applying profile: {}", name));

        // Run pre-install scripts
        if !profile.scripts.pre_install.is_empty() {
            self.output.progress("Running pre-install scripts...");
            for script in &profile.scripts.pre_install {
                self.run_script(script)?;
            }
        }

        // Install system packages
        if !profile.packages.system.is_empty() {
            self.output.section("Installing system packages");
            let packages = profile
                .packages
                .system
                .iter()
                .map(|package| package.name.clone())
                .collect::<Vec<_>>();
            let result = self
                .output
                .with_spinner(
                    "Installing profile system packages",
                    package_manager
                        .as_ref()
                        .context("package manager was not initialized")?
                        .install(&packages),
                )
                .await?;
            if !result.success {
                bail!("Profile package installation failed: {}", result.message);
            }
        }

        // Run post-install scripts
        if !profile.scripts.post_install.is_empty() {
            self.output.progress("Running post-install scripts...");
            for script in &profile.scripts.post_install {
                self.run_script(script)?;
            }
        }

        self.output.success("Profile applied successfully");

        Ok(())
    }

    /// Run a script command
    fn run_script(&self, script: &str) -> Result<()> {
        self.output.info(&format!("Running: {}", script));

        let status = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .status()
            .context("Failed to run script")?;

        if !status.success() {
            bail!("Script failed: {}", script);
        }

        Ok(())
    }
}

fn validate_profile_for_apply(profile: &Profile, native_manager: Option<&str>) -> Result<()> {
    let mut unsupported = Vec::new();
    if !profile.repositories.is_empty() {
        unsupported.push("repositories (add them with `pkmgr repos add` first)");
    }
    if !profile.packages.languages.is_empty() {
        unsupported
            .push("language runtimes and packages (install them with `pkmgr language` first)");
    }
    if !profile.packages.binaries.is_empty() {
        unsupported.push("managed binaries (install them with `pkmgr binary` first)");
    }
    if profile
        .packages
        .system
        .iter()
        .any(|package| package.version.is_some())
    {
        unsupported.push("pinned system package versions (the native package API only installs current repository versions)");
    }
    if profile.packages.system.iter().any(|package| {
        package
            .source
            .as_deref()
            .is_some_and(|source| Some(source) != native_manager)
    }) {
        unsupported.push(
            "system package source constraints (the native package API selects configured sources)",
        );
    }
    if profile
        .packages
        .system
        .iter()
        .any(|package| !package.options.is_empty())
    {
        unsupported.push(
            "system package options (the native package API does not accept per-package options)",
        );
    }
    if !profile.environment.is_empty() {
        unsupported.push("environment variables (apply them in your shell before continuing)");
    }
    if !profile.scripts.pre_update.is_empty() || !profile.scripts.post_update.is_empty() {
        unsupported
            .push("pre-update and post-update scripts (profile apply does not perform updates)");
    }

    if unsupported.is_empty() {
        Ok(())
    } else {
        bail!(
            "Profile cannot be fully applied; unsupported entries: {}. No profile changes were applied",
            unsupported.join("; ")
        )
    }
}

fn read_current_profile(current_file: &Path) -> Result<String> {
    if current_file.exists() {
        fs::read_to_string(current_file)
            .context("Failed to read current profile")
            .map(|profile| profile.trim().to_string())
    } else {
        Ok("default".to_string())
    }
}

fn write_current_profile(current_file: &Path, name: &str) -> Result<()> {
    let profile_dir = current_file
        .parent()
        .context("Current profile path has no parent directory")?;
    fs::create_dir_all(profile_dir).context("Failed to create profile directory")?;
    fs::write(current_file, name).context("Failed to write current profile")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{BinarySpec, PackageSpec, ProfileRepository};
    use std::collections::HashMap;

    fn manager() -> ProfileManager {
        let output = Output::new("never".to_string(), false);
        ProfileManager {
            prompt: Prompt::new(false),
            output,
            current_profile: None,
        }
    }

    #[test]
    fn profile_edit_rejects_path_traversal_before_opening_an_editor() {
        let error = manager()
            .edit("../outside")
            .expect_err("profile paths must reject traversal");
        assert!(error.to_string().contains("Invalid profile name"));
    }

    #[test]
    fn profile_apply_planner_accepts_fully_supported_profile() {
        let mut profile = Profile::new("test".into());
        profile.packages.system.push(PackageSpec {
            name: "curl".into(),
            version: None,
            source: None,
            options: HashMap::new(),
        });
        profile.scripts.pre_install.push("echo pre".into());
        profile.scripts.post_install.push("echo post".into());
        assert!(validate_profile_for_apply(&profile, Some("apt")).is_ok());
    }

    #[test]
    fn profile_apply_planner_reports_all_unsupported_entries_before_execution() {
        let mut profile = Profile::new("test".into());
        profile.packages.system.push(PackageSpec {
            name: "curl".into(),
            version: Some("1.2".into()),
            source: Some("foreign-manager".into()),
            options: HashMap::from([("feature".into(), "enabled".into())]),
        });
        profile.packages.languages.insert(
            "python".into(),
            vec![PackageSpec {
                name: "requests".into(),
                version: Some("2.0".into()),
                source: None,
                options: HashMap::new(),
            }],
        );
        profile.packages.binaries.push(BinarySpec {
            repository: "owner/tool".into(),
            version: Some("v1".into()),
            asset_pattern: None,
        });
        profile.repositories.push(ProfileRepository {
            url: "https://example.test/repo".into(),
            name: Some("example".into()),
            enabled: true,
            priority: 1,
            gpg_key_url: None,
        });
        profile.environment.insert("KEY".into(), "value".into());
        profile.scripts.pre_update.push("echo update".into());

        let error = validate_profile_for_apply(&profile, Some("apt"))
            .expect_err("unsupported data rejected");
        let message = error.to_string();
        for expected in [
            "repositories",
            "language runtimes and packages",
            "managed binaries",
            "pinned system package versions",
            "system package source constraints",
            "system package options",
            "environment variables",
            "pre-update and post-update scripts",
            "No profile changes were applied",
        ] {
            assert!(
                message.contains(expected),
                "missing {expected:?} from {message:?}"
            );
        }
    }

    #[test]
    fn current_profile_defaults_when_marker_is_missing() {
        let temp = tempfile::tempdir().expect("temporary directory");
        assert_eq!(
            read_current_profile(&temp.path().join("profiles/current")).expect("read default"),
            "default"
        );
    }

    #[test]
    fn current_profile_marker_is_trimmed_and_written_in_temp_directory() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let current_file = temp.path().join("nested/profiles/current");
        write_current_profile(&current_file, "work").expect("write current profile");
        assert_eq!(
            read_current_profile(&current_file).expect("read current profile"),
            "work"
        );
        std::fs::write(&current_file, "\n  work  \n").expect("write padded marker");
        assert_eq!(
            read_current_profile(&current_file).expect("read trimmed profile"),
            "work"
        );
    }

    #[test]
    fn current_profile_io_errors_are_reported() {
        let temp = tempfile::tempdir().expect("temporary directory");
        assert!(read_current_profile(temp.path()).is_err());
        assert!(write_current_profile(temp.path(), "work").is_err());
    }

    #[test]
    fn profile_display_covers_optional_sections_and_package_versions() {
        let mut profile = Profile::new("work".into()).with_description("Work profile".into());
        profile.parent = Some("base".into());
        profile.packages.system.extend([
            PackageSpec {
                name: "curl".into(),
                version: Some("8.0".into()),
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "git".into(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
        ]);
        profile.packages.languages.insert(
            "python".into(),
            vec![PackageSpec {
                name: "requests".into(),
                version: Some("2.0".into()),
                source: None,
                options: HashMap::new(),
            }],
        );
        profile.packages.binaries.push(BinarySpec {
            repository: "owner/tool".into(),
            version: Some("v1".into()),
            asset_pattern: None,
        });
        profile.repositories.extend([
            ProfileRepository {
                url: "https://example.test/enabled".into(),
                name: Some("enabled repo".into()),
                enabled: true,
                priority: 1,
                gpg_key_url: None,
            },
            ProfileRepository {
                url: "https://example.test/disabled".into(),
                name: None,
                enabled: false,
                priority: 2,
                gpg_key_url: None,
            },
        ]);
        profile.environment.insert("APP_MODE".into(), "work".into());

        manager().display_profile(&profile);
        manager().display_profile(&Profile::new("empty".into()));
    }

    #[test]
    fn profile_diff_reports_setting_and_package_membership_changes() {
        let mut left = Profile::new("left".into());
        left.settings.prefer_binary = true;
        left.packages
            .system
            .extend(["left-only", "shared"].map(|name| PackageSpec {
                name: name.into(),
                version: None,
                source: None,
                options: HashMap::new(),
            }));
        let mut right = Profile::new("right".into());
        right
            .packages
            .system
            .extend(["right-only", "shared"].map(|name| PackageSpec {
                name: name.into(),
                version: None,
                source: None,
                options: HashMap::new(),
            }));
        let manager = manager();

        manager.display_diff("left", "right", &left, &right);
        manager.display_diff("same-left", "same-right", &right, &right);
    }

    #[tokio::test]
    async fn current_state_capture_reads_native_packages_without_saving_a_profile() {
        let profile = manager()
            .create_from_current_state("captured-test")
            .await
            .expect("capture the current package inventory");

        assert_eq!(profile.name, "captured-test");
        assert!(profile.description.contains("current system state"));
        assert!(
            profile
                .packages
                .system
                .iter()
                .all(|package| package.version.is_some())
        );
    }

    #[tokio::test]
    async fn applying_profiles_refuses_environment_changes_before_loading_config() {
        let mut profile = Profile::new("environment".into());
        profile.environment.insert("APP_MODE".into(), "work".into());

        let error = manager()
            .apply_profile_settings(&profile)
            .await
            .expect_err("profile environment cannot mutate the parent shell");
        assert!(
            error
                .to_string()
                .contains("cannot apply to the parent shell")
        );
    }

    #[test]
    fn manager_rejects_removing_the_active_profile_and_editing_a_missing_profile() {
        let mut manager = manager();
        manager.current_profile = Some("active".to_string());
        assert!(manager.remove("active").is_err());

        let missing = format!("missing-{}", uuid::Uuid::new_v4());
        assert!(manager.edit(&missing).is_err());
        assert!(manager.show(&missing).is_err());
        assert!(manager.diff(&missing, "other-missing").is_err());
    }

    #[test]
    fn profile_scripts_propagate_success_and_failure_without_hidden_recovery() {
        let manager = manager();
        assert!(manager.run_script("true").is_ok());
        assert!(manager.run_script("false").is_err());
    }
}
