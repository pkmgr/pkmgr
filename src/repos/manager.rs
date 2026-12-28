use super::{Repository, RepositoryType, detector::RepositoryDetector, gpg::GpgManager};
use crate::core::platform::{PackageManager, PlatformInfo};
use crate::core::process::Command;
use crate::ui::output::Output;
use anyhow::{Context, Result, bail};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub struct RepositoryManager {
    output: Output,
    platform: PlatformInfo,
    detector: RepositoryDetector,
    gpg: GpgManager,
}

impl RepositoryManager {
    pub fn new(output: Output, platform: PlatformInfo) -> Self {
        Self {
            detector: RepositoryDetector::new(),
            gpg: GpgManager::new(output.clone()),
            output,
            platform,
        }
    }

    /// List all repositories
    pub fn list(&self) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();

        let pm_name = self
            .platform
            .primary_package_manager()
            .map(|pm| pm.to_string())
            .unwrap_or_default();
        match pm_name.as_str() {
            "apt" => repos.extend(self.list_apt_repos()?),
            "dnf" | "yum" => repos.extend(self.list_yum_repos()?),
            "pacman" => repos.extend(self.list_pacman_repos()?),
            "brew" | "winget" | "choco" | "scoop" => {
                repos.extend(self.list_native_sources(&pm_name)?)
            }
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.repository.listing.is.not.supported.for.package.manager"
                )
            ),
        }

        Ok(repos)
    }

    /// List APT repositories
    fn list_apt_repos(&self) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();

        // Read main sources.list
        let sources_file = Path::new("/etc/apt/sources.list");
        if sources_file.exists() {
            let content = fs::read_to_string(sources_file).context(crate::common::i18n::text(
                "domain.repos.manager.reading.etc.apt.sources.list",
            ))?;
            repos.extend(self.parse_apt_sources(&content)?);
        }

        let sources_dir = Path::new("/etc/apt/sources.list.d");
        if sources_dir.exists() {
            for entry in fs::read_dir(sources_dir).context(crate::common::i18n::text(
                "domain.repos.manager.reading.apt.sources.directory",
            ))? {
                let path = entry?.path();
                if path.extension().and_then(|extension| extension.to_str()) == Some("list") {
                    let content = fs::read_to_string(&path).with_context(|| {
                        crate::common::i18n::text_with(
                            "domain.repos.read_apt_file",
                            &[("path", &path.display().to_string())],
                        )
                    })?;
                    repos.extend(self.parse_apt_sources(&content)?);
                }
            }
        }

        Ok(repos)
    }

    /// Parse APT sources format
    fn parse_apt_sources(&self, content: &str) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();

        for line in content.lines() {
            let line = line.trim();

            // Skip comments and empty lines
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            // Parse deb or deb-src lines
            if line.starts_with("deb ") || line.starts_with("deb-src ") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                let mut index = 1;
                if parts.get(index).is_some_and(|part| part.starts_with('[')) {
                    while index < parts.len() {
                        let options_end = parts[index].ends_with(']');
                        index += 1;
                        if options_end {
                            break;
                        }
                    }
                }
                if parts.len() >= index + 2 {
                    let url = parts[index].to_string();
                    let suite = parts[index + 1].to_string();
                    let components: Vec<String> = parts[index + 2..]
                        .iter()
                        .map(|component| (*component).to_string())
                        .collect();
                    let name = self.guess_repo_name(&url, &suite);
                    let mut repo = Repository::new(name, url, RepositoryType::Apt);
                    repo.suites = vec![suite];
                    repo.components = components;
                    repos.push(repo);
                }
            }
        }

        Ok(repos)
    }

    /// List YUM/DNF repositories
    fn list_yum_repos(&self) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();

        let repo_dir = Path::new("/etc/yum.repos.d");
        if repo_dir.exists() {
            for entry in fs::read_dir(repo_dir).context(crate::common::i18n::text(
                "domain.repos.manager.reading.yum.repository.directory",
            ))? {
                let path = entry?.path();
                if path.extension().and_then(|extension| extension.to_str()) == Some("repo") {
                    let content = fs::read_to_string(&path).with_context(|| {
                        crate::common::i18n::text_with(
                            "domain.repos.read_repository_file",
                            &[("path", &path.display().to_string())],
                        )
                    })?;
                    repos.extend(self.parse_yum_repo(&content)?);
                }
            }
        }

        Ok(repos)
    }

    /// Parse YUM/DNF repo format
    fn parse_yum_repo(&self, content: &str) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();
        let mut current_repo: Option<Repository> = None;
        let mut in_section = false;

        for line in content.lines() {
            let line = line.trim();

            if line.starts_with('[') && line.ends_with(']') {
                // Save previous repo
                if let Some(repo) = current_repo.take() {
                    repos.push(repo);
                }

                // Start new repo
                let name = line[1..line.len() - 1].to_string();
                current_repo = Some(Repository::new(name, String::new(), RepositoryType::Yum));
                in_section = true;
            } else if in_section && line.contains('=') {
                let parts: Vec<&str> = line.splitn(2, '=').collect();
                if parts.len() == 2 {
                    let key = parts[0].trim();
                    let value = parts[1].trim();

                    if let Some(ref mut repo) = current_repo {
                        match key {
                            "baseurl" | "mirrorlist" => repo.url = value.to_string(),
                            "enabled" => match crate::core::boolean::parse(value) {
                                Some(enabled) => repo.enabled = enabled,
                                None if !value.trim().is_empty() => {
                                    log::warn!(
                                        target: crate::core::logging::event_ids::REPOSITORY_ENABLED_INVALID,
                                        "Ignoring unrecognized enabled value for repo {}",
                                        repo.name
                                    );
                                }
                                None => {}
                            },
                            "gpgkey" => {
                                repo.gpg_key = Some(super::GpgKeyInfo {
                                    fingerprint: String::new(),
                                    key_id: String::new(),
                                    key_server: None,
                                    key_url: Some(value.to_string()),
                                    trusted: false,
                                    expires: None,
                                    last_refreshed: None,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        // Save last repo
        if let Some(repo) = current_repo {
            repos.push(repo);
        }

        Ok(repos)
    }

    /// List Pacman repositories
    fn list_pacman_repos(&self) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();

        let pacman_config = Path::new("/etc/pacman.conf");
        if pacman_config.exists() {
            let content = fs::read_to_string(pacman_config).context(crate::common::i18n::text(
                "domain.repos.manager.reading.etc.pacman.conf",
            ))?;
            repos.extend(parse_pacman_repos(&content));
        }

        Ok(repos)
    }

    /// Add a repository
    pub async fn add(&self, repo_spec: &str) -> Result<()> {
        self.output.progress(&crate::common::i18n::text_with(
            "domain.repos.manager.adding.repository",
            &[("value0", repo_spec)],
        ));

        // Check if it's a known repository pattern
        if let Some(repo) = self.detector.detect_required_repository(repo_spec) {
            // Repository auto-detected
            self.output.info(&crate::common::i18n::text_with(
                "domain.repos.manager.auto.detected.repository",
                &[(
                    "value0",
                    &repo
                        .metadata
                        .vendor
                        .as_ref()
                        .unwrap_or(&repo.name)
                        .to_string(),
                )],
            ));

            // Add GPG key if specified
            if let Some(ref key_info) = repo.gpg_key
                && let Some(ref key_url) = key_info.key_url
            {
                self.gpg.import_key_from_url(key_url).await?;
                self.output.success(&crate::common::i18n::text(
                    "domain.repos.manager.gpg.key.imported.successfully",
                ));
            }

            // Write repository configuration
            self.write_repo_config(&repo).await?;

            // Update package cache
            self.refresh_after_add().await?;

            self.output.success(&crate::common::i18n::text_with(
                "domain.repos.manager.repository.added.successfully",
                &[("value0", &repo.name.to_string())],
            ));
        } else if repo_spec.starts_with("http://") || repo_spec.starts_with("https://") {
            // URL provided
            self.add_repo_from_url(repo_spec).await?;
        } else if repo_spec.starts_with("ppa:") {
            // PPA repository (Ubuntu)
            self.add_ppa(repo_spec).await?;
        } else {
            // Try to interpret as a package that needs a repository
            if let Some(repo) = self.detector.detect_required_repository(repo_spec) {
                return Box::pin(self.add(&repo.url)).await;
            }

            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.repos.unknown_format",
                    &[("format", repo_spec)]
                )
            );
        }

        Ok(())
    }

    /// Add repository from URL
    async fn add_repo_from_url(&self, url: &str) -> Result<()> {
        let name = if matches!(self.get_repo_type(), RepositoryType::Homebrew) {
            homebrew_tap_name(url)?
        } else {
            self.guess_repo_name(url, "")
        };
        let repo_type = self.get_repo_type();

        let repo = Repository::new(name.clone(), url.to_string(), repo_type);

        // Check if it's a mirror
        if let Some(mirror_info) = self.detector.detect_mirror(url) {
            self.output.warn(&crate::common::i18n::text_with(
                "domain.repos.manager.detected.mirror",
                &[("value0", &mirror_info.to_string())],
            ));
        }

        self.write_repo_config(&repo).await?;
        self.refresh_after_add().await?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.repos.manager.repository_added_label",
            &[("value0", &name.to_string())],
        ));
        Ok(())
    }

    /// Add PPA repository (Ubuntu/Debian)
    async fn add_ppa(&self, ppa: &str) -> Result<()> {
        if !self
            .platform
            .package_managers
            .contains(&PackageManager::Apt)
        {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.ppa.repositories.are.only.supported.on.apt.based.system"
                )
            );
        }

        self.output.progress(&crate::common::i18n::text_with(
            "domain.repos.manager.adding.ppa",
            &[("value0", ppa)],
        ));

        // Use add-apt-repository if available
        if Path::new("/usr/bin/add-apt-repository").exists() {
            let output = Command::new("add-apt-repository")
                .arg("-y")
                .arg(ppa)
                .output()
                .await
                .context(crate::common::i18n::text(
                    "domain.repos.manager.failed.to.add.ppa",
                ))?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                bail!(
                    "{}",
                    crate::common::i18n::text_with(
                        "domain.repos.add_ppa_failed",
                        &[("details", &stderr)]
                    )
                );
            }

            self.update_cache().await?;
            self.output.success(&crate::common::i18n::text(
                "domain.repos.manager.ppa.added.successfully",
            ));
        } else {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.add.apt.repository.not.found.install.software.propertie"
                )
            );
        }

        Ok(())
    }

    /// Remove a repository
    pub async fn remove(&self, repo_name: &str) -> Result<()> {
        self.output.progress(&crate::common::i18n::text_with(
            "domain.repos.manager.removing.repository",
            &[("value0", repo_name)],
        ));

        let pm_name = self
            .platform
            .primary_package_manager()
            .map(|pm| pm.to_string())
            .unwrap_or_default();
        match pm_name.as_str() {
            "apt" => self.remove_apt_repo(repo_name)?,
            "dnf" | "yum" => self.remove_yum_repo(repo_name)?,
            "pacman" => self.remove_pacman_repo(repo_name)?,
            "brew" | "winget" | "choco" | "scoop" => {
                self.remove_native_source(&pm_name, repo_name).await?
            }
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.repository.removal.is.not.supported.for.package.manager"
                )
            ),
        }

        self.output.success(&crate::common::i18n::text_with(
            "domain.repos.manager.repository.removed",
            &[("value0", repo_name)],
        ));
        Ok(())
    }

    /// Remove APT repository
    fn remove_apt_repo(&self, repo_name: &str) -> Result<()> {
        validate_repo_id(repo_name)?;
        let path = Path::new("/etc/apt/sources.list.d").join(format!("{repo_name}.list"));
        remove_managed_repo_file(&path, repo_name)?;
        self.output.info(&crate::common::i18n::text_with(
            "domain.repos.manager.removed_item",
            &[("value0", &format!("{}", path.display()))],
        ));
        Ok(())
    }

    /// Remove YUM/DNF repository
    fn remove_yum_repo(&self, repo_name: &str) -> Result<()> {
        validate_repo_id(repo_name)?;
        let repo_dir = Path::new("/etc/yum.repos.d");
        for entry in fs::read_dir(repo_dir).context(crate::common::i18n::text(
            "domain.repos.manager.reading.yum.repository.directory",
        ))? {
            let path = entry?.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("repo") {
                continue;
            }
            let content = fs::read_to_string(&path).with_context(|| {
                crate::common::i18n::text_with(
                    "domain.repos.read_repository_file",
                    &[("path", &path.display().to_string())],
                )
            })?;
            if let Some(updated) = remove_managed_repo_section(&content, repo_name)? {
                if updated.trim().is_empty() {
                    fs::remove_file(&path).with_context(|| {
                        crate::common::i18n::text_with(
                            "domain.repos.remove_repository_file",
                            &[("path", &path.display().to_string())],
                        )
                    })?;
                } else {
                    replace_file_atomically(&path, updated.as_bytes())?;
                }
                self.output.info(&crate::common::i18n::text_with(
                    "domain.repos.manager.removed.repository.repo.name",
                    &[("repo_name", repo_name)],
                ));
                return Ok(());
            }
        }
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.repos.manager.managed.repository.repo.name.was.not.found"
            )
        )
    }

    fn remove_pacman_repo(&self, repo_name: &str) -> Result<()> {
        validate_repo_id(repo_name)?;
        let path = Path::new("/etc/pacman.conf");
        let content = fs::read_to_string(path).context(crate::common::i18n::text(
            "domain.repos.manager.reading.etc.pacman.conf",
        ))?;
        let updated = remove_managed_repo_section(&content, repo_name)?.ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text_with(
                "domain.repos.manager.managed.repository.repo.name.was.not.found",
                &[("repo_name", repo_name)],
            ))
        })?;
        replace_file_atomically(path, updated.as_bytes())?;
        self.output.info(&crate::common::i18n::text_with(
            "domain.repos.manager.removed.repository.repo.name",
            &[("repo_name", repo_name)],
        ));
        Ok(())
    }

    /// Update repository cache
    pub async fn update_cache(&self) -> Result<()> {
        let pm_name = self
            .platform
            .primary_package_manager()
            .map(|pm| pm.to_string())
            .unwrap_or_default();
        self.output
            .with_spinner(&crate::common::i18n::text("domain.repos.manager.updating.repository.cache"), async {
                let status = match pm_name.as_str() {
                    "apt" => Command::new("apt-get").arg("update").output().await,
                    "dnf" => Command::new("dnf").arg("makecache").output().await,
                    "yum" => Command::new("yum").arg("makecache").output().await,
                    "pacman" => Command::new("pacman").arg("-Sy").output().await,
                    "brew" => Command::new("brew").arg("update").output().await,
                    "winget" => {
                        Command::new("winget")
                            .args(["source", "update"])
                            .output()
                            .await
                    }
                    "scoop" => Command::new("scoop").arg("update").output().await,
                    "choco" => bail!("{}", crate::common::i18n::text("domain.repos.manager.chocolatey.refreshes.package.metadata.on.demand")),
                    _ => {
                        bail!("{}", crate::common::i18n::text("domain.repos.manager.repository.cache.updates.are.not.supported.for.package"))
                    }
                }
                .with_context(|| {
                    crate::common::i18n::text_with(
                        "domain.repos.refresh_failed",
                        &[("pm_name", &pm_name)],
                    )
                })?;
                if !status.status.success() {
                    bail!("{}", crate::common::i18n::text_with("domain.repos.manager.pm.name.repository.refresh.failed", &[("pm_name", &pm_name.to_string()), ("value0", String::from_utf8_lossy(&status.stderr).trim())]));
                }
                Ok::<(), anyhow::Error>(())
            })
            .await?;

        self.output.success(&crate::common::i18n::text(
            "domain.repos.manager.repository.cache.updated",
        ));
        Ok(())
    }

    /// Write repository configuration
    async fn write_repo_config(&self, repo: &Repository) -> Result<()> {
        let pm_name = self
            .platform
            .primary_package_manager()
            .map(|pm| pm.to_string())
            .unwrap_or_default();
        match pm_name.as_str() {
            "apt" => self.write_apt_repo(repo),
            "dnf" | "yum" => self.write_yum_repo(repo),
            "pacman" => self.write_pacman_repo(repo),
            "brew" | "winget" | "choco" | "scoop" => self.add_native_source(&pm_name, repo).await,
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.repository.configuration.is.not.supported.for.package.m"
                )
            ),
        }?;
        log::info!(
            target: crate::core::logging::event_ids::SECURITY_REPOSITORY_ADDED,
            "Repository trust configuration changed"
        );
        Ok(())
    }

    /// Write APT repository configuration
    fn write_apt_repo(&self, repo: &Repository) -> Result<()> {
        validate_repo_id(&repo.name)?;
        validate_config_value("APT repository URL", &repo.url)?;
        if repo.suites.is_empty() {
            bail!(
                "APT repository '{}' has no distribution suite configured",
                repo.name
            );
        }
        let path = Path::new("/etc/apt/sources.list.d").join(format!("{}.list", repo.name));

        let mut content = String::new();
        content.push_str(&format!("# {} - Added by pkmgr\n", repo.name));

        if let Some(ref desc) = repo.metadata.description {
            content.push_str(&format!("# {}\n", desc));
        }

        content.push('\n');

        for suite in &repo.suites {
            content.push_str(&format!(
                "deb {} {} {}\n",
                repo.url,
                suite,
                repo.components.join(" ")
            ));
        }

        write_new_file(&path, content.as_bytes())?;

        self.output.info(&crate::common::i18n::text_with(
            "domain.repos.manager.created",
            &[("value0", &format!("{}", path.display()))],
        ));
        Ok(())
    }

    /// Write YUM/DNF repository configuration
    fn write_yum_repo(&self, repo: &Repository) -> Result<()> {
        validate_repo_id(&repo.name)?;
        validate_config_value("YUM repository URL", &repo.url)?;
        validate_config_value(
            "YUM repository description",
            repo.metadata.description.as_deref().unwrap_or(&repo.name),
        )?;
        let filename = format!("{}.repo", repo.name);
        let path = PathBuf::from("/etc/yum.repos.d").join(&filename);

        let mut content = String::new();
        content.push_str("# Added by pkmgr\n");
        content.push_str(&format!("[{}]\n", repo.name));
        content.push_str(&format!(
            "name={}\n",
            repo.metadata.description.as_ref().unwrap_or(&repo.name)
        ));
        content.push_str(&format!("baseurl={}\n", repo.url));
        content.push_str(&format!(
            "enabled={}\n",
            if repo.enabled { "1" } else { "0" }
        ));
        content.push_str("gpgcheck=1\n");

        if let Some(ref key) = repo.gpg_key
            && let Some(ref key_url) = key.key_url
        {
            content.push_str(&format!("gpgkey={}\n", key_url));
        }

        write_new_file(&path, content.as_bytes())?;

        self.output.info(&crate::common::i18n::text_with(
            "domain.repos.manager.created",
            &[("value0", &format!("{}", path.display()))],
        ));
        Ok(())
    }

    fn write_pacman_repo(&self, repo: &Repository) -> Result<()> {
        validate_repo_id(&repo.name)?;
        validate_config_value("Pacman repository URL", &repo.url)?;
        let path = Path::new("/etc/pacman.conf");
        let mut content = fs::read_to_string(path).context(crate::common::i18n::text(
            "domain.repos.manager.reading.etc.pacman.conf",
        ))?;
        if content
            .lines()
            .any(|line| line.trim() == format!("[{}]", repo.name))
        {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.repos.already_exists",
                    &[("name", &repo.name)]
                )
            );
        }
        if !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&format!(
            "\n# Added by pkmgr\n[{}]\nServer = {}\nSigLevel = Optional TrustAll\n",
            repo.name, repo.url
        ));
        replace_file_atomically(path, content.as_bytes())?;
        Ok(())
    }

    fn list_native_sources(&self, pm: &str) -> Result<Vec<Repository>> {
        let (program, args): (&str, &[&str]) = match pm {
            "brew" => ("brew", &["tap"]),
            "winget" => ("winget", &["source", "list"]),
            "choco" => ("choco", &["source", "list", "--limit-output"]),
            "scoop" => ("scoop", &["bucket", "list"]),
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.native.source.listing.is.not.supported.for.pm"
                )
            ),
        };
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .with_context(|| {
                crate::common::i18n::text_with(
                    "domain.repos.source_listing_failed",
                    &[("program", program)],
                )
            })?;
        if !output.status.success() {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.repos.manager.pm.source.listing.failed",
                    &[
                        ("pm", pm),
                        ("value0", String::from_utf8_lossy(&output.stderr).trim())
                    ]
                )
            );
        }
        Ok(parse_native_sources(
            pm,
            &String::from_utf8_lossy(&output.stdout),
        ))
    }

    async fn add_native_source(&self, pm: &str, repo: &Repository) -> Result<()> {
        validate_config_value("repository source", &repo.url)?;
        let (program, args): (&str, Vec<&str>) = match pm {
            "brew" => {
                validate_native_source_name(&repo.name, true)?;
                ("brew", vec!["tap", &repo.name, &repo.url])
            }
            "winget" => {
                validate_native_source_name(&repo.name, false)?;
                (
                    "winget",
                    vec!["source", "add", "--name", &repo.name, "--arg", &repo.url],
                )
            }
            "choco" => {
                validate_native_source_name(&repo.name, false)?;
                (
                    "choco",
                    vec!["source", "add", "--name", &repo.name, "--source", &repo.url],
                )
            }
            "scoop" => {
                validate_native_source_name(&repo.name, false)?;
                ("scoop", vec!["bucket", "add", &repo.name, &repo.url])
            }
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.native.source.addition.is.not.supported.for.pm"
                )
            ),
        };
        run_source_command(program, &args).await
    }

    async fn remove_native_source(&self, pm: &str, name: &str) -> Result<()> {
        validate_native_source_name(name, pm == "brew")?;
        if !self
            .list_native_sources(pm)?
            .iter()
            .any(|repo| repo.name == name)
        {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.repository.source.name.was.not.found.in.pm"
                )
            );
        }
        let (program, args): (&str, Vec<&str>) = match pm {
            "brew" => ("brew", vec!["untap", name]),
            "winget" => ("winget", vec!["source", "remove", "--name", name]),
            "choco" => ("choco", vec!["source", "remove", "--name", name, "--yes"]),
            "scoop" => ("scoop", vec!["bucket", "rm", name]),
            _ => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.repos.manager.native.source.removal.is.not.supported.for.pm"
                )
            ),
        };
        run_source_command(program, &args).await
    }

    async fn refresh_after_add(&self) -> Result<()> {
        if matches!(self.get_repo_type(), RepositoryType::Chocolatey) {
            Ok(())
        } else {
            self.update_cache().await
        }
    }

    /// Guess repository name from URL
    fn guess_repo_name(&self, url: &str, suite: &str) -> String {
        // Try to extract from known patterns
        for known in super::get_known_repositories() {
            for pattern in known.patterns {
                if url.contains(pattern) {
                    return known.name.to_string();
                }
            }
        }

        // Extract from URL
        if let Some(domain) = url.split_once("://").map(|(_, rest)| rest) {
            let host = domain.split('/').next().unwrap_or_default();
            let name = if host.is_empty() {
                domain
                    .trim_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            } else {
                host.replace('.', "-")
                    .replace("www-", "")
                    .replace("-com", "")
                    .replace("-org", "")
            };
            if !name.is_empty() {
                return if suite.is_empty() {
                    name
                } else {
                    format!("{name}-{suite}")
                };
            }
        }

        "custom-repo".to_string()
    }

    /// Get repository type for current platform
    fn get_repo_type(&self) -> RepositoryType {
        let pm_name = self
            .platform
            .primary_package_manager()
            .map(|pm| pm.to_string())
            .unwrap_or_default();
        match pm_name.as_str() {
            "apt" => RepositoryType::Apt,
            "dnf" => RepositoryType::Dnf,
            "yum" => RepositoryType::Yum,
            "pacman" => RepositoryType::Pacman,
            "brew" => RepositoryType::Homebrew,
            "winget" => RepositoryType::Winget,
            "choco" => RepositoryType::Chocolatey,
            "scoop" => RepositoryType::Scoop,
            "zypper" => RepositoryType::Zypper,
            _ => RepositoryType::Custom(pm_name),
        }
    }
}

fn validate_repo_id(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_- .".contains(&c) && c != b' ')
    {
        bail!(
            "{}",
            crate::common::i18n::text_with("domain.repos.invalid_name", &[("name", name)])
        );
    }
    Ok(())
}

fn validate_native_source_name(name: &str, allow_slash: bool) -> Result<()> {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        || !name.bytes().all(|c| {
            c.is_ascii_alphanumeric() || b"_-./".contains(&c) && (allow_slash || c != b'/')
        })
    {
        bail!(
            "{}",
            crate::common::i18n::text_with("domain.repos.invalid_source_name", &[("name", name)])
        );
    }
    Ok(())
}

fn validate_config_value(field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().any(|c| c.is_control()) {
        bail!(
            "{}",
            crate::common::i18n::text_with("domain.repos.invalid_field_value", &[("field", field)])
        );
    }
    Ok(())
}

fn write_new_file(path: &Path, content: &[u8]) -> Result<()> {
    let parent = path.parent().context(crate::common::i18n::text(
        "domain.repos.manager.repository.configuration.path.has.no.parent",
    ))?;
    let mut temporary = NamedTempFile::new_in(parent).context(crate::common::i18n::text(
        "domain.repos.manager.creating.temporary.repository.configuration",
    ))?;
    temporary
        .write_all(content)
        .context(crate::common::i18n::text(
            "domain.repos.manager.writing.repository.configuration",
        ))?;
    temporary
        .as_file()
        .sync_all()
        .context(crate::common::i18n::text(
            "domain.repos.manager.syncing.repository.configuration",
        ))?;
    temporary
        .persist_noclobber(path)
        .map_err(|e| e.error)
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.repos.create_without_overwrite_failed",
                &[("path", &path.display().to_string())],
            )
        })?;
    Ok(())
}

fn replace_file_atomically(path: &Path, content: &[u8]) -> Result<()> {
    let metadata = fs::metadata(path).with_context(|| {
        crate::common::i18n::text_with(
            "domain.repos.read_permissions_failed",
            &[("path", &path.display().to_string())],
        )
    })?;
    let parent = path.parent().context(crate::common::i18n::text(
        "domain.repos.manager.repository.configuration.path.has.no.parent",
    ))?;
    let mut temporary = NamedTempFile::new_in(parent).context(crate::common::i18n::text(
        "domain.repos.manager.creating.temporary.repository.configuration",
    ))?;
    temporary
        .write_all(content)
        .context(crate::common::i18n::text(
            "domain.repos.manager.writing.repository.configuration",
        ))?;
    temporary
        .as_file()
        .set_permissions(metadata.permissions())
        .context(crate::common::i18n::text(
            "domain.repos.manager.preserving.repository.configuration.permissions",
        ))?;
    temporary
        .as_file()
        .sync_all()
        .context(crate::common::i18n::text(
            "domain.repos.manager.syncing.repository.configuration",
        ))?;
    temporary
        .persist(path)
        .map_err(|e| e.error)
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.repos.replace_file_failed",
                &[("path", &path.display().to_string())],
            )
        })?;
    Ok(())
}

fn remove_managed_repo_file(path: &Path, name: &str) -> Result<()> {
    let content = fs::read_to_string(path).with_context(|| {
        crate::common::i18n::text_with(
            "domain.repos.read_file_failed",
            &[("path", &path.display().to_string())],
        )
    })?;
    let marker = format!("# {name} - Added by pkmgr");
    if !content.lines().any(|line| line.trim() == marker) {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.repos.unmanaged_file",
                &[("path", &path.display().to_string())]
            )
        );
    }
    fs::remove_file(path).with_context(|| {
        crate::common::i18n::text_with(
            "domain.repos.remove_file_failed",
            &[("path", &path.display().to_string())],
        )
    })
}

fn remove_managed_repo_section(content: &str, name: &str) -> Result<Option<String>> {
    let lines: Vec<&str> = content.lines().collect();
    let wanted = format!("[{name}]");
    let Some(start) = lines.iter().position(|line| line.trim() == wanted) else {
        return Ok(None);
    };
    if start == 0 || lines[start - 1].trim() != "# Added by pkmgr" {
        bail!(
            "{}",
            crate::common::i18n::text_with("domain.repos.unmanaged_section", &[("name", name)])
        );
    }
    let marker = start - 1;
    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, line)| {
            let line = line.trim();
            line.starts_with('[') && line.ends_with(']')
        })
        .map(|(i, _)| i)
        .unwrap_or(lines.len());
    let mut result = lines[..marker].join("\n");
    if marker > 0 {
        result.push('\n');
    }
    if end < lines.len() {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&lines[end..].join("\n"));
    }
    if content.ends_with('\n') && !result.is_empty() {
        result.push('\n');
    }
    Ok(Some(result))
}

fn parse_pacman_repos(content: &str) -> Vec<Repository> {
    let mut repos = Vec::new();
    let mut current: Option<Repository> = None;
    for line in content.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(repo) = current.take() {
                repos.push(repo);
            }
            let name = &line[1..line.len() - 1];
            current = if name == "options" {
                None
            } else {
                Some(Repository::new(
                    name.to_string(),
                    String::new(),
                    RepositoryType::Pacman,
                ))
            };
        } else if let (Some(repo), Some((key, value))) = (current.as_mut(), line.split_once('='))
            && key.trim() == "Server"
        {
            repo.url = value.trim().to_string();
        }
    }
    if let Some(repo) = current {
        repos.push(repo);
    }
    repos
}

fn parse_native_sources(pm: &str, content: &str) -> Vec<Repository> {
    content
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (name, url) = match pm {
                "brew" => (line.to_string(), String::new()),
                "choco" => {
                    let mut fields = line.split('|');
                    (
                        fields.next()?.to_string(),
                        fields.next().unwrap_or_default().to_string(),
                    )
                }
                "winget" => {
                    if line.starts_with("Name") || line.starts_with("----") {
                        return None;
                    }
                    let mut fields = line.split_whitespace();
                    (
                        fields.next()?.to_string(),
                        fields.next().unwrap_or_default().to_string(),
                    )
                }
                "scoop" => {
                    if line.starts_with("Name") || line.starts_with("----") {
                        return None;
                    }
                    let mut fields = line.split_whitespace();
                    (
                        fields.next()?.to_string(),
                        fields.next().unwrap_or_default().to_string(),
                    )
                }
                _ => return None,
            };
            let kind = match pm {
                "brew" => RepositoryType::Homebrew,
                "winget" => RepositoryType::Winget,
                "choco" => RepositoryType::Chocolatey,
                "scoop" => RepositoryType::Scoop,
                _ => return None,
            };
            Some(Repository::new(name, url, kind))
        })
        .collect()
}

fn homebrew_tap_name(url: &str) -> Result<String> {
    let path = if let Some((_, rest)) = url.split_once("://") {
        rest.split_once('/').map(|(_, path)| path).unwrap_or("")
    } else {
        url
    };
    let parts: Vec<&str> = path
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .split('/')
        .collect();
    if parts.len() < 2 {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.repos.manager.homebrew.tap.url.must.include.an.owner.and.repository"
            )
        );
    }
    let name = format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
    validate_native_source_name(&name, true)?;
    Ok(name)
}

async fn run_source_command(program: &str, args: &[&str]) -> Result<()> {
    let output = Command::new(program)
        .args(args)
        .output()
        .await
        .with_context(|| {
            crate::common::i18n::text_with("domain.repos.program_failed", &[("program", program)])
        })?;
    if !output.status.success() {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.repos.manager.program.failed",
                &[
                    ("program", program),
                    ("value0", String::from_utf8_lossy(&output.stderr).trim())
                ]
            )
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_names_reject_path_components_and_controls() {
        assert!(validate_repo_id("vendor-repo_2").is_ok());
        for invalid in ["", ".", "..", "../outside", "a/b", "a\n[evil]"] {
            assert!(validate_repo_id(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn managed_section_removal_preserves_neighbors() {
        let original = "[base]\nbaseurl=https://one\n\n# Added by pkmgr\n[target]\nbaseurl=https://two\n\n[other]\nbaseurl=https://three\n";
        let changed = remove_managed_repo_section(original, "target")
            .unwrap()
            .unwrap();
        assert!(changed.contains("[base]"));
        assert!(changed.contains("[other]"));
        assert!(!changed.contains("[target]"));
    }

    #[test]
    fn unmarked_sections_cannot_be_removed() {
        assert!(
            remove_managed_repo_section("[foreign]\nbaseurl=https://example\n", "foreign").is_err()
        );
        assert!(
            remove_managed_repo_section("[foreign]\n", "missing")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn pacman_parser_skips_options_and_reads_server() {
        let repos = parse_pacman_repos(
            "[options]\nArchitecture = auto\n[core]\nServer = https://mirror/$repo/os/$arch\n",
        );
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "core");
        assert_eq!(repos[0].url, "https://mirror/$repo/os/$arch");
    }

    #[test]
    fn native_source_parsers_extract_exact_names() {
        assert_eq!(
            parse_native_sources("brew", "user/tap\n")[0].name,
            "user/tap"
        );
        assert_eq!(
            parse_native_sources("choco", "internal|https://packages.example\n")[0].url,
            "https://packages.example"
        );
        assert_eq!(
            parse_native_sources(
                "winget",
                "Name Argument\n---- --------\ncustom https://packages.example\n"
            )[0]
            .name,
            "custom"
        );
        assert!(parse_native_sources("unknown", "repo|url").is_empty());
        assert_eq!(
            parse_native_sources("scoop", "bucket https://bucket.example\n")[0].url,
            "https://bucket.example"
        );
        assert!(parse_native_sources("winget", "Name\n----\n\n").is_empty());
    }

    #[test]
    fn repository_source_and_config_values_reject_path_traversal_and_controls() {
        for valid in ["vendor", "user/tap", "repo.v2", "repo_name"] {
            assert!(validate_native_source_name(valid, true).is_ok());
        }
        assert!(validate_native_source_name("user/tap", false).is_err());
        for invalid in [
            "",
            "/owner/repo",
            "owner/",
            "owner//repo",
            "owner/../repo",
            "bad name",
        ] {
            assert!(validate_native_source_name(invalid, true).is_err());
        }
        assert!(validate_config_value("url", "https://repo.example").is_ok());
        assert!(validate_config_value("url", " \n").is_err());
        assert!(validate_config_value("name", "repo\nname").is_err());
        assert!(validate_repo_id("repo.v2").is_ok());
    }

    #[test]
    fn homebrew_tap_parser_validates_owner_and_repository_components() {
        assert_eq!(
            homebrew_tap_name("https://github.com/owner/homebrew-tools.git").unwrap(),
            "owner/homebrew-tools"
        );
        assert_eq!(
            homebrew_tap_name("owner/homebrew-tools/").unwrap(),
            "owner/homebrew-tools"
        );
        assert!(homebrew_tap_name("https://github.com/owner").is_err());
        assert!(homebrew_tap_name("https://github.com/owner/../repo").is_err());
    }

    #[test]
    fn managed_repository_file_removal_requires_its_marker() {
        let dir = crate::test_support::tempdir();
        let managed = dir.path().join("managed.list");
        fs::write(
            &managed,
            "# vendor - Added by pkmgr\ndeb https://vendor.example stable main\n",
        )
        .expect("write managed repository");
        remove_managed_repo_file(&managed, "vendor").expect("remove managed repository");
        assert!(!managed.exists());

        let foreign = dir.path().join("foreign.list");
        fs::write(&foreign, "deb https://foreign.example stable main\n")
            .expect("write unmanaged repository");
        assert!(remove_managed_repo_file(&foreign, "foreign").is_err());
        assert!(foreign.exists());
    }

    fn manager(package_manager: Option<PackageManager>) -> RepositoryManager {
        RepositoryManager::new(
            Output::new("never".to_string(), false),
            PlatformInfo {
                platform: crate::core::platform::Platform::Linux,
                architecture: crate::core::platform::Architecture::X86_64,
                package_managers: package_manager.into_iter().collect(),
                distribution: Some("test".to_string()),
                version: None,
            },
        )
    }

    #[test]
    fn apt_parser_handles_comments_options_sources_and_components() {
        let manager = manager(Some(PackageManager::Apt));
        let repos = manager
            .parse_apt_sources(
                "# managed elsewhere\n\ninvalid source\ndeb [signed-by=/etc/apt/keyrings/vendor.gpg arch=amd64] https://packages.example/ubuntu noble main universe\ndeb-src https://download.docker.com/linux/ubuntu jammy stable\n",
            )
            .expect("parse APT sources");
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].url, "https://packages.example/ubuntu");
        assert_eq!(repos[0].suites, ["noble"]);
        assert_eq!(repos[0].components, ["main", "universe"]);
        assert_eq!(repos[1].name, "docker");
        assert_eq!(repos[1].components, ["stable"]);
    }

    #[test]
    fn yum_parser_reads_sections_and_skips_unrecognized_fields() {
        let manager = manager(Some(PackageManager::Dnf));
        let repos = manager
            .parse_yum_repo(
                "[base]
name=Base OS
baseurl=https://mirror.example/base
enabled=1
gpgkey=https://keys.example/base.asc
gpgcheck=1
[disabled]
name=Disabled Repo
mirrorlist=https://mirror.example/list
enabled=0
",
            )
            .expect("parse YUM config");
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].name, "base");
        assert_eq!(repos[0].url, "https://mirror.example/base");
        assert!(repos[0].enabled);
        assert_eq!(
            repos[0]
                .gpg_key
                .as_ref()
                .and_then(|key| key.key_url.as_deref()),
            Some("https://keys.example/base.asc")
        );
        assert!(!repos[1].enabled);
        assert_eq!(repos[1].url, "https://mirror.example/list");
    }

    #[test]
    fn yum_enabled_uses_shared_boolean_words_and_ignores_unknown_values() {
        let manager = manager(Some(PackageManager::Dnf));
        let repos = manager
            .parse_yum_repo(
                "[truthy]\nenabled=  YeS  \n[falsey]\nenabled=disabled\n[default]\nenabled=unknown\n[empty]\nenabled=   \n",
            )
            .expect("parse YUM enabled values");

        assert!(repos[0].enabled);
        assert!(!repos[1].enabled);
        assert!(repos[2].enabled);
        assert!(repos[3].enabled);
    }

    #[test]
    fn repository_manager_maps_supported_types_and_rejects_unsupported_listing() {
        for (package_manager, expected) in [
            (PackageManager::Apt, "APT"),
            (PackageManager::Dnf, "DNF"),
            (PackageManager::Yum, "YUM"),
            (PackageManager::Pacman, "Pacman"),
            (PackageManager::Homebrew, "Homebrew"),
            (PackageManager::Winget, "Winget"),
            (PackageManager::Chocolatey, "Chocolatey"),
            (PackageManager::Scoop, "Scoop"),
            (PackageManager::Zypper, "Zypper"),
        ] {
            let manager = manager(Some(package_manager));
            assert_eq!(manager.get_repo_type().to_string(), expected);
        }
        assert!(manager(None).list().is_err());
        assert!(manager(Some(PackageManager::Zypper)).list().is_err());
    }

    #[test]
    fn repository_name_guessing_supports_known_and_custom_urls() {
        let manager = manager(Some(PackageManager::Apt));
        assert_eq!(
            manager.guess_repo_name("https://download.docker.com/linux/ubuntu", "noble"),
            "docker"
        );
        assert_eq!(
            manager.guess_repo_name("https://repo.example/path", "stable"),
            "repo-example-stable"
        );
        assert_eq!(manager.guess_repo_name("file:///local/repo", ""), "repo");
        assert_eq!(manager.guess_repo_name("not-a-url", ""), "custom-repo");
    }

    #[test]
    fn file_helpers_do_not_overwrite_and_replace_atomically() {
        let dir = crate::test_support::tempdir();
        let path = dir.path().join("repo.conf");
        write_new_file(&path, b"first\n").unwrap();
        assert!(write_new_file(&path, b"overwrite\n").is_err());
        replace_file_atomically(&path, b"second\n").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "second\n");
    }
}
