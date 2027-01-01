use super::{Profile, get_profile_templates};
use crate::core::config::Config;
use crate::ui::output::Output;
use crate::ui::prompt::Prompt;
use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;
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
        self.output.section(&crate::common::i18n::text(
            "domain.profiles.manager.available.profiles",
        ));

        let profiles = Profile::list_all()?;

        if profiles.is_empty() {
            self.output.info(&crate::common::i18n::text(
                "domain.profiles.manager.no.profiles.found",
            ));
            self.output.info(&crate::common::i18n::text(
                "domain.profiles.manager.create.a.profile.with.pkmgr.profile",
            ));
            return Ok(());
        }

        let current = self.current_profile.as_deref().unwrap_or("default");

        for profile_name in profiles {
            let is_current = profile_name == current;
            let marker = if is_current { " (current)" } else { "" };

            // Try to load profile to get description
            if let Ok(profile) = Profile::load(&profile_name) {
                if !profile.description.is_empty() {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.profiles.manager.profile_with_description",
                        &[
                            ("name", &profile_name),
                            ("marker", marker),
                            ("description", &profile.description),
                        ],
                    ));
                } else {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.profiles.manager.profile_list_item",
                        &[("name", &profile_name), ("marker", marker)],
                    ));
                }

                // Show inheritance
                if let Some(ref parent) = profile.parent {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.profiles.manager.inherits.from",
                        &[("value0", &parent.to_string())],
                    ));
                }
            } else {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.profile_list_item",
                    &[("name", &profile_name), ("marker", marker)],
                ));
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
        self.output.section(&crate::common::i18n::text_with(
            "domain.profiles.manager.profile_title",
            &[("value0", &profile.name.to_string())],
        ));

        if !profile.description.is_empty() {
            self.output.info(&crate::common::i18n::text_with(
                "domain.profiles.manager.description",
                &[("value0", &profile.description.to_string())],
            ));
        }

        if let Some(ref parent) = profile.parent {
            self.output.info(&crate::common::i18n::text_with(
                "domain.profiles.manager.inherits.from",
                &[("value0", &parent.to_string())],
            ));
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.created",
            &[(
                "value0",
                &crate::format::datetime(&profile.created).to_string(),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.updated",
            &[(
                "value0",
                &crate::format::datetime(&profile.updated).to_string(),
            )],
        ));

        // Settings
        self.output.section(&crate::common::i18n::text(
            "domain.profiles.manager.settings",
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.install.location",
            &[(
                "value0",
                &format!("{:?}", profile.settings.install_location),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.prefer_binary_label",
            &[("value0", &format!("{}", profile.settings.prefer_binary))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.allow.prerelease",
            &[("value0", &format!("{}", profile.settings.allow_prerelease))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.parallel.downloads",
            &[(
                "value0",
                &format!("{}", profile.settings.parallel_downloads),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.auto.cleanup",
            &[("value0", &format!("{}", profile.settings.auto_cleanup))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.manager.verify.signatures",
            &[("value0", &format!("{}", profile.settings.verify_signatures))],
        ));

        // Packages
        if !profile.packages.system.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.system.packages",
            ));
            for pkg in &profile.packages.system {
                let version = pkg
                    .version
                    .as_ref()
                    .map(|v| format!(" ({})", v))
                    .unwrap_or_default();
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.system_package_item",
                    &[("package", &pkg.name), ("version", &version)],
                ));
            }
        }

        if !profile.packages.languages.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.language.packages",
            ));
            for (lang, pkgs) in &profile.packages.languages {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.language_heading",
                    &[("language", lang)],
                ));
                for pkg in pkgs {
                    let version = pkg
                        .version
                        .as_ref()
                        .map(|v| format!(" ({})", v))
                        .unwrap_or_default();
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.profiles.manager.language_package_item",
                        &[("package", &pkg.name), ("version", &version)],
                    ));
                }
            }
        }

        if !profile.packages.binaries.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.binary.tools",
            ));
            for bin in &profile.packages.binaries {
                let version = bin
                    .version
                    .as_ref()
                    .map(|v| format!("@{}", v))
                    .unwrap_or_default();
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.binary_item",
                    &[("repository", &bin.repository), ("version", &version)],
                ));
            }
        }

        // Repositories
        if !profile.repositories.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.repositories",
            ));
            for repo in &profile.repositories {
                let name = repo.name.as_ref().unwrap_or(&repo.url);
                let status = if repo.enabled { "enabled" } else { "disabled" };
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.repository_item",
                    &[("name", name), ("status", status)],
                ));
            }
        }

        // Environment
        if !profile.environment.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.environment.variables",
            ));
            for (key, value) in &profile.environment {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.profiles.manager.environment_item",
                    &[("key", key), ("value", value)],
                ));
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
            bail!(
                "{}",
                crate::common::i18n::text_with("domain.profiles.already_exists", &[("name", name)])
            );
        }

        let profile = if let Some(template_name) = from_template {
            // Create from template
            let templates = get_profile_templates();
            let template = templates
                .iter()
                .find(|(n, _)| n == &template_name)
                .map(|(_, p)| p.clone())
                .ok_or_else(|| {
                    anyhow::anyhow!(crate::common::i18n::text_with(
                        "messages.profile_template_not_found",
                        &[("name", &template_name)],
                    ))
                })?;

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
            let description = self.prompt.input(&crate::common::i18n::text(
                "domain.profiles.manager.profile.description.optional",
            ))?;
            Profile::new(name.to_string()).with_description(description)
        };

        profile.save()?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.profiles.manager.profile.created.successfully",
            &[("value0", name)],
        ));

        if self.prompt.confirm(&crate::common::i18n::text(
            "domain.profiles.manager.set.as.current.profile",
        ))? {
            let mut manager = ProfileManager::new(self.output.clone());
            manager.use_profile(name).await?;
        }

        Ok(())
    }

    /// Create profile from current system state
    async fn create_from_current_state(&self, name: &str) -> Result<Profile> {
        self.output.progress(&crate::common::i18n::text(
            "domain.profiles.manager.capturing.current.system.state",
        ));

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
                &crate::common::i18n::text(
                    "domain.profiles.manager.reading.installed.system.packages",
                ),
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
        self.output.warn(&crate::common::i18n::text(
            "domain.profiles.manager.capture.includes.native.system.packa",
        ));

        // Capture current config settings
        if let Ok(config) = Config::load().await.context(crate::common::i18n::text(
            "domain.profiles.manager.loading.config",
        )) {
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

        self.output.progress(&crate::common::i18n::text_with(
            "domain.profiles.manager.switching.to.profile",
            &[("value0", name)],
        ));

        // Update current profile marker
        self.set_current_profile(name)?;

        // Apply profile settings to config
        self.apply_profile_settings(&profile).await?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.profiles.manager.now.using.profile",
            &[("value0", name)],
        ));

        Ok(())
    }

    /// Apply profile settings to configuration
    async fn apply_profile_settings(&self, profile: &Profile) -> Result<()> {
        if !profile.environment.is_empty() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.profiles.manager.this.profile.contains.environment.variables.which.pkmgr"
                )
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
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.profiles.manager.cannot.remove.the.currently.active.profile"
                )
            );
        }

        // Confirm deletion
        if !self
            .prompt
            .confirm(&format!("Delete profile '{}'?", name))?
        {
            self.output.info(&crate::common::i18n::text(
                "domain.profiles.manager.profile.deletion.cancelled",
            ));
            return Ok(());
        }

        Profile::delete(name)?;
        self.output.success(&crate::common::i18n::text_with(
            "domain.profiles.removed",
            &[("name", name)],
        ));

        Ok(())
    }

    /// Edit a profile in the default editor
    pub fn edit(&self, name: &str) -> Result<()> {
        let profile_path = super::profile_path(&Profile::profile_dir()?, name)?;

        if !profile_path.exists() {
            bail!(
                "{}",
                crate::common::i18n::text_with("domain.profiles.not_found", &[("name", name)])
            );
        }

        let editor = std::env::var("EDITOR").unwrap_or_else(|_| "nano".to_string());

        self.output.info(&crate::common::i18n::text_with(
            "domain.profiles.opening_editor",
            &[("editor", &editor)],
        ));

        let status = std::process::Command::new(&editor)
            .arg(&profile_path)
            .status()
            .context(crate::common::i18n::text(
                "domain.profiles.manager.failed.to.open.editor",
            ))?;

        if status.success() {
            self.output.success(&crate::common::i18n::text(
                "domain.profiles.manager.profile.edited.successfully",
            ));
        } else {
            bail!(
                "{}",
                crate::common::i18n::text("domain.profiles.manager.editor.exited.with.error")
            );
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
        self.output.section(&crate::common::i18n::text_with(
            "domain.profiles.manager.comparing.vs",
            &[("value0", profile1), ("value1", profile2)],
        ));

        // Compare settings
        if p1.settings.prefer_binary != p2.settings.prefer_binary {
            self.output.info(&crate::common::i18n::text_with(
                "domain.profiles.manager.prefer.binary.vs",
                &[
                    ("value0", &format!("{}", p1.settings.prefer_binary)),
                    ("value1", &format!("{}", p2.settings.prefer_binary)),
                ],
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
            self.output.info(&crate::common::i18n::text_with(
                "domain.profiles.manager.only.in",
                &[
                    ("value0", profile1),
                    (
                        "value1",
                        &only_in_p1
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                            .to_string(),
                    ),
                ],
            ));
        }

        if !only_in_p2.is_empty() {
            self.output.info(&crate::common::i18n::text_with(
                "domain.profiles.manager.only.in",
                &[
                    ("value0", profile2),
                    (
                        "value1",
                        &only_in_p2
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                            .to_string(),
                    ),
                ],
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

        self.output.section(&crate::common::i18n::text_with(
            "domain.profiles.applying",
            &[("name", name)],
        ));

        // Install system packages
        if !profile.packages.system.is_empty() {
            self.output.section(&crate::common::i18n::text(
                "domain.profiles.manager.installing.system.packages",
            ));
            let packages = profile
                .packages
                .system
                .iter()
                .map(|package| package.name.clone())
                .collect::<Vec<_>>();
            let result = self
                .output
                .with_spinner(
                    &crate::common::i18n::text(
                        "domain.profiles.manager.installing.profile.system.packages",
                    ),
                    package_manager
                        .as_ref()
                        .context(crate::common::i18n::text(
                            "domain.profiles.manager.package.manager.was.not.initialized",
                        ))?
                        .install(&packages),
                )
                .await?;
            if !result.success {
                bail!(
                    "{}",
                    crate::common::i18n::text_with(
                        "domain.profiles.package_install_failed",
                        &[("details", &result.message)]
                    )
                );
            }
        }

        self.output.success(&crate::common::i18n::text(
            "domain.profiles.manager.profile.applied.successfully",
        ));

        Ok(())
    }

    /// Compare a profile's supported package set with installed system packages and apply additions.
    pub async fn sync(&self, name: &str, yes: bool, dry_run: bool) -> Result<()> {
        let profile = Profile::load(name)?;
        let platform = crate::core::platform::PlatformInfo::detect_async().await?;
        let package_manager = crate::managers::PackageManagerFactory::create(&platform)?;
        if !package_manager.is_available().await {
            bail!(
                "Detected package manager '{}' is unavailable",
                package_manager.name()
            );
        }
        validate_profile_for_apply(&profile, Some(package_manager.name()))?;

        let desired = profile
            .packages
            .system
            .iter()
            .map(|package| package.name.clone())
            .collect::<BTreeSet<_>>();
        let installed = package_manager
            .list_installed()
            .await?
            .into_iter()
            .map(|package| package.name.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        let additions = desired
            .iter()
            .filter(|name| !installed.contains(&name.to_ascii_lowercase()))
            .cloned()
            .collect::<Vec<_>>();
        let rows = desired
            .iter()
            .map(|name| {
                vec![
                    name.clone(),
                    crate::common::i18n::text(if installed.contains(&name.to_ascii_lowercase()) {
                        "commands.profile.sync.present"
                    } else {
                        "commands.profile.sync.install"
                    }),
                ]
            })
            .collect::<Vec<_>>();
        self.output.print_header(&crate::common::i18n::text_with(
            "commands.profile.sync.header",
            &[("name", name)],
        ));
        if rows.is_empty() {
            self.output
                .info(&crate::common::i18n::text("commands.profile.sync.empty"));
            return Ok(());
        }
        self.output.print_table(
            &[
                &crate::common::i18n::text("commands.profile.sync.package"),
                &crate::common::i18n::text("commands.profile.sync.action"),
            ],
            &rows,
        );
        if additions.is_empty() {
            self.output
                .info(&crate::common::i18n::text("commands.profile.sync.current"));
            return Ok(());
        }
        if dry_run {
            return Ok(());
        }
        if !yes
            && !self
                .prompt
                .confirm(&crate::common::i18n::text("commands.profile.sync.confirm"))?
        {
            self.output
                .info(&crate::common::i18n::text("commands.profile.cancelled"));
            return Ok(());
        }
        let result = package_manager.install(&additions).await?;
        if !result.success {
            bail!("{}", result.message);
        }
        self.output.success(&crate::common::i18n::text(
            "commands.profile.sync.completed",
        ));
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
    if profile.scripts.has_commands() {
        unsupported
            .push("profile shell scripts (pkmgr does not execute commands stored in profiles)");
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
            .context(crate::common::i18n::text(
                "domain.profiles.manager.failed.to.read.current.profile",
            ))
            .map(|profile| profile.trim().to_string())
    } else {
        Ok("default".to_string())
    }
}

fn write_current_profile(current_file: &Path, name: &str) -> Result<()> {
    let profile_dir = current_file.parent().context(crate::common::i18n::text(
        "domain.profiles.manager.current.profile.path.has.no.parent.directory",
    ))?;
    fs::create_dir_all(profile_dir).context(crate::common::i18n::text(
        "domain.profiles.manager.failed.to.create.profile.directory",
    ))?;
    fs::write(current_file, name).context(crate::common::i18n::text(
        "domain.profiles.manager.failed.to.write.current.profile",
    ))?;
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
            "profile shell scripts",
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
    fn profile_apply_rejects_shell_scripts_before_applying_packages() {
        let mut profile = Profile::new("unsafe".into());
        profile
            .scripts
            .pre_install
            .push("touch /tmp/profile-ran".into());

        let error = validate_profile_for_apply(&profile, None)
            .expect_err("profile commands must not be executed");

        assert!(error.to_string().contains("profile shell scripts"));
        assert!(
            error
                .to_string()
                .contains("No profile changes were applied")
        );
    }
}
