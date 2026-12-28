use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub mod exporter;
pub mod importer;
pub mod manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub created: jiff::Timestamp,
    pub updated: jiff::Timestamp,
    pub parent: Option<String>,
    pub settings: ProfileSettings,
    pub packages: ProfilePackages,
    pub repositories: Vec<ProfileRepository>,
    pub environment: HashMap<String, String>,
    pub scripts: ProfileScripts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileSettings {
    pub install_location: InstallLocation,
    pub prefer_binary: bool,
    pub allow_prerelease: bool,
    pub parallel_downloads: u32,
    pub parallel_operations: u32,
    pub auto_cleanup: bool,
    pub auto_update_check: bool,
    pub confirm_major_updates: bool,
    pub keep_downloads: bool,
    pub use_cache: bool,
    pub verify_signatures: bool,
    pub verify_checksums: bool,
    pub allow_untrusted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InstallLocation {
    Auto,
    System,
    User,
    Custom(PathBuf),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfilePackages {
    pub system: Vec<PackageSpec>,
    pub languages: HashMap<String, Vec<PackageSpec>>,
    pub binaries: Vec<BinarySpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageSpec {
    pub name: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub options: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinarySpec {
    pub repository: String,
    pub version: Option<String>,
    pub asset_pattern: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileRepository {
    pub url: String,
    pub name: Option<String>,
    pub enabled: bool,
    pub priority: u32,
    pub gpg_key_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileScripts {
    pub pre_install: Vec<String>,
    pub post_install: Vec<String>,
    pub pre_update: Vec<String>,
    pub post_update: Vec<String>,
}

impl ProfileScripts {
    pub fn has_commands(&self) -> bool {
        !self.pre_install.is_empty()
            || !self.post_install.is_empty()
            || !self.pre_update.is_empty()
            || !self.post_update.is_empty()
    }
}

impl Profile {
    pub fn new(name: String) -> Self {
        Self {
            name,
            description: String::new(),
            created: jiff::Timestamp::now(),
            updated: jiff::Timestamp::now(),
            parent: None,
            settings: ProfileSettings::default(),
            packages: ProfilePackages::default(),
            repositories: Vec::new(),
            environment: HashMap::new(),
            scripts: ProfileScripts::default(),
        }
    }

    pub fn with_description(mut self, description: String) -> Self {
        self.description = description;
        self
    }

    pub fn with_parent(mut self, parent: String) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Merge with another profile (for inheritance)
    pub fn merge(&mut self, other: &Profile) {
        // Merge packages
        merge_package_specs(&mut self.packages.system, &other.packages.system);

        // Merge language packages
        for (lang, pkgs) in &other.packages.languages {
            let entry = self.packages.languages.entry(lang.clone()).or_default();
            merge_package_specs(entry, pkgs);
        }

        // Merge binaries
        for bin in &other.packages.binaries {
            if !self
                .packages
                .binaries
                .iter()
                .any(|b| b.repository == bin.repository)
            {
                self.packages.binaries.push(bin.clone());
            }
        }

        // Merge repositories
        for repo in &other.repositories {
            if !self.repositories.iter().any(|r| r.url == repo.url) {
                self.repositories.push(repo.clone());
            }
        }

        // Merge environment variables (child overrides parent)
        for (key, value) in &other.environment {
            self.environment.insert(key.clone(), value.clone());
        }
    }

    /// Get the profile directory path
    pub fn profile_dir() -> Result<PathBuf> {
        Ok(crate::core::config::Config::get_config_dir()?.join("profiles"))
    }

    /// Load a profile from disk
    pub fn load(name: &str) -> Result<Self> {
        Self::load_from_directory(&Self::profile_dir()?, name)
    }

    fn load_from_directory(directory: &Path, name: &str) -> Result<Self> {
        Self::load_with_inheritance(directory, name, &mut HashSet::new())
    }

    fn load_with_inheritance(
        directory: &Path,
        name: &str,
        ancestors: &mut HashSet<String>,
    ) -> Result<Self> {
        if !ancestors.insert(name.to_string()) {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.profiles.inheritance_cycle",
                    &[("name", name)]
                )
            );
        }
        let result = (|| {
            let path = profile_path(directory, name)?;
            if !path.exists() {
                bail!(
                    "{}",
                    crate::common::i18n::text_with("domain.profiles.not_found", &[("name", name)])
                );
            }
            let content = fs::read_to_string(&path).context(crate::common::i18n::text(
                "domain.profiles.mod.failed.to.read.profile.file",
            ))?;
            let mut profile: Profile = toml::from_str(&content).context(
                crate::common::i18n::text("domain.profiles.mod.failed.to.parse.profile"),
            )?;
            if let Some(parent_name) = profile.parent.clone() {
                let mut parent = Self::load_with_inheritance(directory, &parent_name, ancestors)?;
                parent.merge(&profile);
                parent.name = profile.name;
                parent.description = profile.description;
                profile = parent;
            }
            Ok(profile)
        })();
        ancestors.remove(name);
        result
    }

    /// Save profile to disk
    pub fn save(&self) -> Result<()> {
        Self::save_to_directory(self, &Self::profile_dir()?)
    }

    fn save_to_directory(&self, directory: &Path) -> Result<()> {
        fs::create_dir_all(directory)?;
        set_profile_permissions(directory, 0o700)?;
        let path = profile_path(directory, &self.name)?;
        let content = toml::to_string_pretty(self).context(crate::common::i18n::text(
            "domain.profiles.mod.failed.to.serialize.profile",
        ))?;
        fs::write(&path, content).context(crate::common::i18n::text(
            "domain.profiles.mod.failed.to.write.profile.file",
        ))?;
        set_profile_permissions(&path, 0o600)?;
        log::info!(
            target: crate::core::logging::event_ids::PROFILE_SAVED,
            "Profile saved"
        );
        Ok(())
    }

    /// List all available profiles
    pub fn list_all() -> Result<Vec<String>> {
        Self::list_from_directory(&Self::profile_dir()?)
    }

    fn list_from_directory(directory: &Path) -> Result<Vec<String>> {
        if !directory.exists() {
            return Ok(Vec::new());
        }
        let mut profiles = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) == Some("toml")
                && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
            {
                profiles.push(name.to_string());
            }
        }
        profiles.sort();
        Ok(profiles)
    }

    /// Delete a profile
    pub fn delete(name: &str) -> Result<()> {
        Self::delete_from_directory(&Self::profile_dir()?, name)
    }

    fn delete_from_directory(directory: &Path, name: &str) -> Result<()> {
        let path = profile_path(directory, name)?;
        if path.exists() {
            fs::remove_file(path)?;
            Ok(())
        } else {
            bail!(
                "{}",
                crate::common::i18n::text_with("domain.profiles.not_found", &[("name", name)])
            );
        }
    }

    /// Create a copy of the profile
    pub fn copy(&self, new_name: &str) -> Result<Profile> {
        let mut new_profile = self.clone();
        new_profile.name = new_name.to_string();
        new_profile.created = jiff::Timestamp::now();
        new_profile.updated = jiff::Timestamp::now();
        new_profile.parent = Some(self.name.clone());

        new_profile.save()?;
        Ok(new_profile)
    }
}

fn profile_path(directory: &Path, name: &str) -> Result<PathBuf> {
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.profiles.mod.invalid.profile.name.use.letters.numbers.dots.underscor"
            )
        );
    }
    Ok(directory.join(format!("{name}.toml")))
}

#[cfg(unix)]
fn set_profile_permissions(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_profile_permissions(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

fn merge_package_specs(target: &mut Vec<PackageSpec>, incoming: &[PackageSpec]) {
    for package in incoming {
        if let Some(existing) = target.iter_mut().find(|item| item.name == package.name) {
            existing.clone_from(package);
        } else {
            target.push(package.clone());
        }
    }
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            install_location: InstallLocation::Auto,
            prefer_binary: true,
            allow_prerelease: false,
            parallel_downloads: 4,
            parallel_operations: 2,
            auto_cleanup: true,
            auto_update_check: true,
            confirm_major_updates: true,
            keep_downloads: false,
            use_cache: true,
            verify_signatures: true,
            verify_checksums: true,
            allow_untrusted: false,
        }
    }
}

/// Predefined profile templates
pub fn get_profile_templates() -> Vec<(String, Profile)> {
    vec![
        ("development", create_development_profile()),
        ("server", create_server_profile()),
        ("minimal", create_minimal_profile()),
        ("security", create_security_profile()),
        ("data-science", create_data_science_profile()),
        ("devops", create_devops_profile()),
    ]
    .into_iter()
    .map(|(name, profile)| (name.to_string(), profile))
    .collect()
}

fn create_development_profile() -> Profile {
    let mut profile = Profile::new("development".to_string());
    profile.description = "Full development environment with common tools".to_string();

    // System packages
    profile.packages.system = vec![
        PackageSpec {
            name: "git".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "build-essential".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "curl".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "wget".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "vim".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "tmux".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
    ];

    // Language packages
    profile.packages.languages.insert(
        "node".to_string(),
        vec![
            PackageSpec {
                name: "typescript".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "eslint".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "prettier".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
        ],
    );

    profile.packages.languages.insert(
        "python".to_string(),
        vec![
            PackageSpec {
                name: "pip".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "virtualenv".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "black".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "pytest".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
        ],
    );

    // Binary tools
    profile.packages.binaries = vec![
        BinarySpec {
            repository: "jesseduffield/lazygit".to_string(),
            version: None,
            asset_pattern: None,
        },
        BinarySpec {
            repository: "jesseduffield/lazydocker".to_string(),
            version: None,
            asset_pattern: None,
        },
        BinarySpec {
            repository: "junegunn/fzf".to_string(),
            version: None,
            asset_pattern: None,
        },
    ];

    profile
}

fn create_server_profile() -> Profile {
    let mut profile = Profile::new("server".to_string());
    profile.description = "Server environment with monitoring and management tools".to_string();

    profile.packages.system = vec![
        PackageSpec {
            name: "nginx".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "docker-ce".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "htop".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "fail2ban".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "ufw".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
    ];

    profile
}

fn create_minimal_profile() -> Profile {
    let mut profile = Profile::new("minimal".to_string());
    profile.description = "Minimal system with only essential tools".to_string();

    profile.packages.system = vec![
        PackageSpec {
            name: "curl".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "nano".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "htop".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
    ];

    profile.settings.auto_cleanup = true;
    profile.settings.keep_downloads = false;

    profile
}

fn create_security_profile() -> Profile {
    let mut profile = Profile::new("security".to_string());
    profile.description = "Security-focused profile with hardened settings".to_string();

    profile.settings.verify_signatures = true;
    profile.settings.verify_checksums = true;
    profile.settings.allow_untrusted = false;

    profile.packages.system = vec![
        PackageSpec {
            name: "nmap".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "wireshark".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "metasploit-framework".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "lynis".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
    ];

    profile
}

fn create_data_science_profile() -> Profile {
    let mut profile = Profile::new("data-science".to_string());
    profile.description = "Data science environment with Python and R".to_string();

    profile.packages.languages.insert(
        "python".to_string(),
        vec![
            PackageSpec {
                name: "jupyter".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "pandas".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "numpy".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "scikit-learn".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
            PackageSpec {
                name: "matplotlib".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            },
        ],
    );

    profile
}

fn create_devops_profile() -> Profile {
    let mut profile = Profile::new("devops".to_string());
    profile.description = "DevOps tools for CI/CD and infrastructure".to_string();

    profile.packages.system = vec![
        PackageSpec {
            name: "docker-ce".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "kubectl".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "terraform".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
        PackageSpec {
            name: "ansible".to_string(),
            version: None,
            source: None,
            options: HashMap::new(),
        },
    ];

    profile.packages.binaries = vec![
        BinarySpec {
            repository: "helm/helm".to_string(),
            version: None,
            asset_pattern: None,
        },
        BinarySpec {
            repository: "kubernetes-sigs/kind".to_string(),
            version: None,
            asset_pattern: None,
        },
    ];

    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_paths_reject_traversal_and_controls() {
        let directory = Path::new("/tmp/profiles");
        for name in ["", "../outside", "a/b", "a\\b", "..", "bad\nname"] {
            assert!(profile_path(directory, name).is_err(), "accepted {name:?}");
        }
    }

    #[test]
    fn profile_paths_accept_safe_names() {
        assert_eq!(
            profile_path(Path::new("/tmp/profiles"), "work-laptop_2.0").expect("safe profile path"),
            Path::new("/tmp/profiles/work-laptop_2.0.toml")
        );
    }

    #[cfg(unix)]
    #[test]
    fn profile_permissions_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().expect("temporary directory");
        let file = temp.path().join("profile.toml");
        fs::write(&file, "profile").expect("create profile file");
        set_profile_permissions(temp.path(), 0o700).expect("restrict profile directory");
        set_profile_permissions(&file, 0o600).expect("restrict profile file");
        assert_eq!(
            fs::metadata(temp.path())
                .expect("directory metadata")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&file)
                .expect("file metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn profile_storage_round_trips_inheritance_lists_and_deletes_safely() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let directory = temp.path().join("profiles");
        let mut parent =
            Profile::new("base".to_string()).with_description("base profile".to_string());
        parent
            .environment
            .insert("MODE".to_string(), "base".to_string());
        parent.packages.system.push(PackageSpec {
            name: "tool".to_string(),
            version: Some("1.0".to_string()),
            source: None,
            options: HashMap::new(),
        });
        parent.save_to_directory(&directory).expect("save parent");

        let mut child = Profile::new("child".to_string())
            .with_description("child profile".to_string())
            .with_parent("base".to_string());
        child
            .environment
            .insert("MODE".to_string(), "child".to_string());
        child.packages.system.push(PackageSpec {
            name: "tool".to_string(),
            version: Some("2.0".to_string()),
            source: None,
            options: HashMap::new(),
        });
        child.save_to_directory(&directory).expect("save child");

        let loaded =
            Profile::load_from_directory(&directory, "child").expect("load inherited profile");
        assert_eq!(loaded.name, "child");
        assert_eq!(loaded.description, "child profile");
        assert_eq!(
            loaded.environment.get("MODE").map(String::as_str),
            Some("child")
        );
        assert_eq!(loaded.packages.system.len(), 1);
        assert_eq!(loaded.packages.system[0].version.as_deref(), Some("2.0"));
        assert_eq!(
            Profile::list_from_directory(&directory).expect("list profiles"),
            ["base", "child"]
        );
        Profile::delete_from_directory(&directory, "child").expect("delete child");
        assert!(Profile::delete_from_directory(&directory, "child").is_err());
        assert!(Profile::load_from_directory(&directory, "../outside").is_err());
        assert!(
            Profile::list_from_directory(&temp.path().join("missing"))
                .expect("list missing")
                .is_empty()
        );
    }

    #[test]
    fn profile_inheritance_cycles_and_missing_parents_are_errors() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let directory = temp.path().join("profiles");
        Profile::new("first".to_string())
            .with_parent("second".to_string())
            .save_to_directory(&directory)
            .expect("save first");
        Profile::new("second".to_string())
            .with_parent("first".to_string())
            .save_to_directory(&directory)
            .expect("save second");
        assert!(
            Profile::load_from_directory(&directory, "first")
                .unwrap_err()
                .to_string()
                .contains("cycle")
        );
        Profile::new("orphan".to_string())
            .with_parent("absent".to_string())
            .save_to_directory(&directory)
            .expect("save orphan");
        assert!(Profile::load_from_directory(&directory, "orphan").is_err());
    }

    #[test]
    fn merge_applies_child_environment_values() {
        let mut parent = Profile::new("parent".to_string());
        parent
            .environment
            .insert("MODE".to_string(), "parent".to_string());
        let mut child = Profile::new("child".to_string());
        child
            .environment
            .insert("MODE".to_string(), "child".to_string());
        parent.merge(&child);
        assert_eq!(
            parent.environment.get("MODE").map(String::as_str),
            Some("child")
        );
    }

    #[test]
    fn predefined_templates_cover_supported_profiles_with_real_package_data() {
        let templates = get_profile_templates();
        let names: Vec<_> = templates.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "development",
                "server",
                "minimal",
                "security",
                "data-science",
                "devops"
            ]
        );
        for (name, profile) in &templates {
            assert_eq!(&profile.name, name);
            assert!(!profile.description.trim().is_empty(), "{name}");
            let packages = profile.packages.system.len()
                + profile
                    .packages
                    .languages
                    .values()
                    .map(Vec::len)
                    .sum::<usize>()
                + profile.packages.binaries.len();
            assert!(packages > 0, "{name} should contain installable entries");
        }

        let development = &templates[0].1;
        assert!(
            development
                .packages
                .system
                .iter()
                .any(|package| package.name == "git")
        );
        let security = &templates[3].1;
        assert!(security.settings.verify_signatures);
        assert!(security.settings.verify_checksums);
        assert!(!security.settings.allow_untrusted);
        let data_science = &templates[4].1;
        assert!(data_science.packages.languages.contains_key("python"));
        let devops = &templates[5].1;
        assert!(
            devops
                .packages
                .binaries
                .iter()
                .any(|binary| binary.repository == "helm/helm")
        );
    }

    #[test]
    fn merge_replaces_package_specs_by_name() {
        let mut parent = Profile::new("parent".to_string());
        parent.packages.system.push(PackageSpec {
            name: "tool".to_string(),
            version: Some("1.0".to_string()),
            source: None,
            options: HashMap::new(),
        });
        let mut child = Profile::new("child".to_string());
        child.packages.system.push(PackageSpec {
            name: "tool".to_string(),
            version: Some("2.0".to_string()),
            source: None,
            options: HashMap::new(),
        });
        parent.merge(&child);
        assert_eq!(parent.packages.system.len(), 1);
        assert_eq!(parent.packages.system[0].version.as_deref(), Some("2.0"));
    }
}
