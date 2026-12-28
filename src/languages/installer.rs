use crate::core::config::Config;
use crate::core::process::Command;
use crate::ui::output::Output;
use crate::utils::download::{Downloader, safe_http_client};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use tokio::fs;

pub struct LanguageInstaller {
    language: String,
    output: Output,
    base_dir: PathBuf,
    temp_dir: PathBuf,
}

impl LanguageInstaller {
    pub fn new(language: String, output: Output, config: &Config) -> Result<Self> {
        let base_dir = config.get_data_dir()?.join("languages").join(&language);
        let temp_dir = config.get_temp_dir()?;
        Ok(Self {
            language,
            output,
            base_dir,
            temp_dir,
        })
    }

    pub async fn install_version(&self, version: &str) -> Result<PathBuf> {
        validate_version(version)?;
        self.output.info(&crate::common::i18n::text_with(
            "domain.languages.installer.installing_runtime",
            &[("value0", &self.language.to_string()), ("value1", version)],
        ));

        let install_path = self.base_dir.join(version);
        if install_path.exists() {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.already_installed",
                    &[("language", &self.language), ("version", version)]
                )
            );
        }
        fs::create_dir_all(&install_path)
            .await
            .context(crate::common::i18n::text(
                "domain.languages.installer.failed.to.create.installation.directory",
            ))?;

        let result = match self.language.as_str() {
            "python" => self.install_python(version, &install_path).await,
            "node" => self.install_node(version, &install_path).await,
            "go" => self.install_go(version, &install_path).await,
            "rust" => self.install_rust(version, &install_path).await,
            "ruby" => self.install_ruby(version, &install_path).await,
            "php" | "java" | "dotnet" | "perl" | "lua" => {
                self.install_mise_runtime(version, &install_path).await
            }
            _ => Err(anyhow::anyhow!(crate::common::i18n::text_with(
                "domain.languages.unsupported_language",
                &[("language", &self.language)],
            ))),
        };
        if let Err(error) = result {
            if matches!(
                self.language.as_str(),
                "php" | "java" | "dotnet" | "perl" | "lua"
            ) {
                let target = format!("{}@{}", self.mise_plugin_name(), version);
                let _ = self.mise_command(&["uninstall", &target]).status().await;
            }
            fs::remove_dir_all(&install_path).await.with_context(|| {
                crate::common::i18n::text_with(
                    "domain.languages.installer.partial_directory_cleanup_failed",
                    &[("path", &install_path.display().to_string())],
                )
            })?;
            return Err(error);
        }

        self.output.success(&crate::common::i18n::text_with(
            "domain.languages.installer.installed.to",
            &[
                ("value0", &self.language.to_string()),
                ("value1", version),
                ("value2", &format!("{}", install_path.display())),
            ],
        ));

        Ok(install_path)
    }

    async fn install_python(&self, version: &str, install_path: &Path) -> Result<()> {
        ensure_unix_runtime(&self.language)?;
        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.installing.python.from.python.org",
        ));

        let _arch = self.detect_architecture();
        let download_url = format!(
            "https://www.python.org/ftp/python/{}/Python-{}.tgz",
            version, version
        );

        let filename = format!("Python-{version}.tgz");
        let archive_path = self.download_file(&download_url, &filename).await?;
        let bundle_path = match self
            .download_file(
                &format!("{download_url}.sigstore"),
                &format!("{filename}.sigstore"),
            )
            .await
        {
            Ok(path) => path,
            Err(error) => {
                fs::remove_file(&archive_path).await?;
                return Err(error).context(crate::common::i18n::text("domain.languages.installer.python.release.signature.metadata.is.required.refusing"));
            }
        };
        let verification = self
            .verify_sigstore_bundle(&archive_path, &bundle_path)
            .await;
        let bundle_cleanup = fs::remove_file(&bundle_path).await;
        if let Err(error) = verification {
            fs::remove_file(&archive_path).await?;
            bundle_cleanup.context(crate::common::i18n::text(
                "domain.languages.installer.removing.the.python.signature.bundle",
            ))?;
            return Err(error);
        }
        bundle_cleanup.context(crate::common::i18n::text(
            "domain.languages.installer.removing.the.python.signature.bundle",
        ))?;

        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.building.python.from.source",
        ));
        let build_dir = archive_path
            .parent()
            .unwrap()
            .join(format!("Python-{}", version));

        // Extract
        self.run_step(
            "Extracting Python source",
            "tar",
            &[
                "-xzf",
                archive_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.archive.path.is.not.valid.utf.8",
                ))?,
                "-C",
                archive_path
                    .parent()
                    .context(crate::common::i18n::text(
                        "domain.languages.installer.archive.has.no.parent.directory",
                    ))?
                    .to_str()
                    .context(crate::common::i18n::text(
                        "domain.languages.installer.archive.directory.is.not.valid.utf.8",
                    ))?,
            ],
            None,
        )
        .await?;

        // Configure and build
        let prefix = format!("--prefix={}", install_path.display());
        self.run_step(
            "Configuring Python",
            "./configure",
            &[&prefix],
            Some(&build_dir),
        )
        .await?;

        let jobs = num_cpus::get().to_string();
        self.run_step("Building Python", "make", &["-j", &jobs], Some(&build_dir))
            .await?;

        self.run_step("Installing Python", "make", &["install"], Some(&build_dir))
            .await?;

        Ok(())
    }

    async fn install_node(&self, version: &str, install_path: &Path) -> Result<()> {
        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.installing.node.js.from.nodejs.org",
        ));

        let arch = self.detect_architecture();
        let platform = runtime_platform()?;
        let archive_ext = if cfg!(target_os = "windows") {
            "zip"
        } else {
            "tar.xz"
        };

        let download_url = format!(
            "https://nodejs.org/dist/v{}/node-v{}-{}-{}.{}",
            version, version, platform, arch, archive_ext
        );

        let filename = format!("node-v{version}-{platform}-{arch}.{archive_ext}");
        let checksum_url = format!("https://nodejs.org/dist/v{version}/SHASUMS256.txt");
        let checksum_list = fetch_text(&checksum_url).await?;
        let checksum = checksum_for_filename(&checksum_list, &filename)?;
        let archive_path = self
            .download_verified(&download_url, &filename, &checksum)
            .await?;

        let extract_flag = if archive_ext == "zip" { "-xf" } else { "-xJf" };
        self.run_step(
            "Extracting Node.js",
            "tar",
            &[
                extract_flag,
                archive_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.archive.path.is.not.valid.utf.8",
                ))?,
                "-C",
                install_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.install.path.is.not.valid.utf.8",
                ))?,
                "--strip-components=1",
            ],
            None,
        )
        .await?;

        Ok(())
    }

    async fn install_go(&self, version: &str, install_path: &Path) -> Result<()> {
        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.installing.go.from.go.dev",
        ));

        let platform = go_platform()?;
        let arch = go_architecture()?;
        let archive_ext = if platform == "windows" {
            "zip"
        } else {
            "tar.gz"
        };
        let filename = format!("go{version}.{platform}-{arch}.{archive_ext}");
        let download_url = format!("https://go.dev/dl/{filename}");
        let metadata = fetch_text("https://go.dev/dl/?mode=json&include=all").await?;
        let checksum = go_checksum_for_filename(&metadata, &filename)?;
        let archive_path = self
            .download_verified(&download_url, &filename, &checksum)
            .await?;

        let extract_flag = if archive_ext == "zip" { "-xf" } else { "-xzf" };
        self.run_step(
            "Extracting Go",
            "tar",
            &[
                extract_flag,
                archive_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.archive.path.is.not.valid.utf.8",
                ))?,
                "-C",
                install_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.install.path.is.not.valid.utf.8",
                ))?,
                "--strip-components=1",
            ],
            None,
        )
        .await?;

        Ok(())
    }

    async fn install_rust(&self, version: &str, install_path: &Path) -> Result<()> {
        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.installing.rust.using.rustup",
        ));

        // Use rustup for Rust installation
        let rustup_home = install_path.join("rustup");
        fs::create_dir_all(&rustup_home).await?;
        fs::create_dir_all(install_path).await?;

        self.output
            .with_spinner(
                &crate::common::i18n::text("domain.languages.installer.installing.rust.toolchain"),
                async {
                    let output = Command::new("rustup")
                        .env("RUSTUP_HOME", &rustup_home)
                        .env("CARGO_HOME", install_path)
                        .args(["toolchain", "install", version])
                        .output()
                        .await
                        .context(crate::common::i18n::text(
                            "domain.languages.installer.failed.to.install.rust.toolchain",
                        ))?;
                    if !output.status.success() {
                        bail!(
                            "rustup failed: {}",
                            String::from_utf8_lossy(&output.stderr).trim()
                        );
                    }
                    Ok::<(), anyhow::Error>(())
                },
            )
            .await?;

        Ok(())
    }

    async fn install_ruby(&self, version: &str, install_path: &Path) -> Result<()> {
        ensure_unix_runtime(&self.language)?;
        if version.len() < 3 {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.languages.installer.ruby.versions.must.include.at.least.major.and.minor.num"
                )
            );
        }
        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.installing.ruby.from.ruby.lang.org",
        ));

        let series = version.split('.').take(2).collect::<Vec<_>>().join(".");
        let filename = format!("ruby-{version}.tar.gz");
        let metadata = fetch_text("https://www.ruby-lang.org/en/downloads/").await?;
        let checksum = ruby_checksum_for_version(&metadata, &filename)?;
        let download_url = format!("https://cache.ruby-lang.org/pub/ruby/{series}/{filename}");
        let archive_path = self
            .download_verified(&download_url, &filename, &checksum)
            .await?;

        self.output.info(&crate::common::i18n::text(
            "domain.languages.installer.building.ruby.from.source",
        ));
        let build_dir = archive_path
            .parent()
            .unwrap()
            .join(format!("ruby-{}", version));

        // Extract
        self.run_step(
            "Extracting Ruby source",
            "tar",
            &[
                "-xzf",
                archive_path.to_str().context(crate::common::i18n::text(
                    "domain.languages.installer.archive.path.is.not.valid.utf.8",
                ))?,
                "-C",
                archive_path
                    .parent()
                    .context(crate::common::i18n::text(
                        "domain.languages.installer.archive.has.no.parent.directory",
                    ))?
                    .to_str()
                    .context(crate::common::i18n::text(
                        "domain.languages.installer.archive.directory.is.not.valid.utf.8",
                    ))?,
            ],
            None,
        )
        .await?;

        // Configure and build
        let prefix = format!("--prefix={}", install_path.display());
        self.run_step(
            "Configuring Ruby",
            "./configure",
            &[&prefix],
            Some(&build_dir),
        )
        .await?;

        let jobs = num_cpus::get().to_string();
        self.run_step("Building Ruby", "make", &["-j", &jobs], Some(&build_dir))
            .await?;

        self.run_step("Installing Ruby", "make", &["install"], Some(&build_dir))
            .await?;

        Ok(())
    }

    async fn download_file(&self, url: &str, filename: &str) -> Result<PathBuf> {
        fs::create_dir_all(&self.temp_dir).await?;

        let file_path = self.temp_dir.join(filename);

        self.output.info(&crate::common::i18n::text_with(
            "domain.languages.installer.downloading.from",
            &[("value0", url)],
        ));

        let downloader = Downloader::new(self.output.clone())?;
        downloader.download_file(url, &file_path).await?;
        let content_len = fs::metadata(&file_path).await?.len();

        self.output.success(&crate::common::i18n::text_with(
            "domain.languages.installer.downloaded",
            &[
                ("value0", filename),
                ("value1", &self.output.format_size(content_len).to_string()),
            ],
        ));

        Ok(file_path)
    }

    async fn download_verified(
        &self,
        url: &str,
        filename: &str,
        checksum: &str,
    ) -> Result<PathBuf> {
        validate_sha256(checksum)?;
        fs::create_dir_all(&self.temp_dir).await?;
        let file_path = self.temp_dir.join(filename);
        let downloader = Downloader::new(self.output.clone())?;
        if let Err(error) = downloader
            .download_with_checksum(url, &file_path, Some(checksum))
            .await
        {
            if file_path.is_file() {
                fs::remove_file(&file_path)
                    .await
                    .context(crate::common::i18n::text("domain.languages.installer.removing.an.archive.that.failed.checksum.verification"))?;
            }
            return Err(error).context(crate::common::i18n::text(
                "domain.languages.installer.runtime.archive.integrity.verification.failed",
            ));
        }
        self.output.success(&crate::common::i18n::text_with(
            "domain.languages.installer.verified_runtime",
            &[
                ("value0", filename),
                (
                    "value1",
                    &self
                        .output
                        .format_size(fs::metadata(&file_path).await?.len())
                        .to_string(),
                ),
            ],
        ));
        Ok(file_path)
    }

    async fn verify_sigstore_bundle(&self, archive: &Path, bundle: &Path) -> Result<()> {
        self.output.step(&crate::common::i18n::text(
            "domain.languages.installer.verifying.python.release.sigstore.si",
        ));
        let mut command = Command::new("cosign");
        command.args([
            "verify-blob",
            "--bundle",
            bundle.to_str().context(crate::common::i18n::text(
                "domain.languages.installer.sigstore.bundle.path.is.not.valid.utf.8",
            ))?,
            "--certificate-identity-regexp",
            r"^[A-Za-z0-9._%+-]+@python\.org$",
            "--certificate-oidc-issuer",
            "https://accounts.google.com",
            archive.to_str().context(crate::common::i18n::text(
                "domain.languages.installer.archive.path.is.not.valid.utf.8",
            ))?,
        ]);
        command
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("FORCE_COLOR", "0");
        let result = command.output().await.context(
            "Python release verification requires cosign; the archive was not extracted",
        )?;
        if !result.status.success() {
            bail!(
                "Python release Sigstore verification failed: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            );
        }
        self.output.success(&crate::common::i18n::text(
            "domain.languages.installer.verified.python.release.signature",
        ));
        Ok(())
    }

    fn detect_architecture(&self) -> &'static str {
        if cfg!(target_arch = "x86_64") {
            "x64"
        } else if cfg!(target_arch = "aarch64") {
            "arm64"
        } else if cfg!(target_arch = "arm") {
            "armv7l"
        } else {
            "x64" // fallback
        }
    }

    pub async fn get_available_versions(&self) -> Result<Vec<String>> {
        match self.language.as_str() {
            "python" | "node" | "go" | "ruby" | "rust" | "php" | "java" | "dotnet" | "perl"
            | "lua" => {
                fs::create_dir_all(self.mise_config_dir()).await?;
                let output = self
                    .mise_command(&["ls-remote", self.mise_plugin_name()])
                    .output()
                    .await
                    .context(crate::common::i18n::text("domain.languages.installer.listing.runtime.versions.requires.the.mise.version.mana"))?;
                if !output.status.success() {
                    bail!(
                        "{}",
                        crate::common::i18n::text_with(
                            "domain.languages.mise_list_failed",
                            &[("language", &self.language)]
                        )
                    );
                }
                Ok(String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect())
            }
            _ => bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.unsupported_language",
                    &[("language", &self.language)]
                )
            ),
        }
    }

    async fn install_mise_runtime(&self, version: &str, record_dir: &Path) -> Result<()> {
        let plugin = self.mise_plugin_name();
        let target = format!("{plugin}@{version}");
        fs::create_dir_all(record_dir).await?;
        fs::create_dir_all(self.mise_config_dir()).await?;
        self.output
            .with_spinner(&crate::common::i18n::text_with("domain.languages.installer.installing.target.with.mise", &[("target", &target.to_string())]), async {
                let install = self
                    .mise_command(&["install", &target])
                    .output()
                    .await
                    .context(crate::common::i18n::text("domain.languages.installer.mise.is.required.to.install.this.language.runtime"))?;
                if !install.status.success() {
                    bail!("{}", crate::common::i18n::text_with("domain.languages.installer.mise.failed.to.install.target", &[("target", &target.to_string()), ("value0", String::from_utf8_lossy(&install.stderr).trim())]));
                }
                Ok::<(), anyhow::Error>(())
            })
            .await?;
        let where_output = self
            .mise_command(&["where", &target])
            .output()
            .await
            .context(crate::common::i18n::text(
                "domain.languages.installer.mise.could.not.locate.the.installed.runtime",
            ))?;
        if !where_output.status.success() {
            let _ = self.mise_command(&["uninstall", &target]).status().await;
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.runtime.not_found",
                    &[("target", &target)]
                )
            );
        }
        let install_path = PathBuf::from(String::from_utf8_lossy(&where_output.stdout).trim());
        let owned_root = self.mise_data_dir().join("installs").join(plugin);
        if !install_path.starts_with(&owned_root) || !self.runtime_binary_exists(&install_path) {
            let _ = self.mise_command(&["uninstall", &target]).status().await;
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.runtime.outside_managed_directory",
                    &[("target", &target)]
                )
            );
        }
        let install_path_text = install_path.to_string_lossy().into_owned();
        fs::write(record_dir.join(".pkmgr-runtime-path"), install_path_text).await?;
        Ok(())
    }

    pub async fn list_installed_versions(&self) -> Result<Vec<String>> {
        let mut versions = Vec::new();
        match fs::read_dir(&self.base_dir).await {
            Ok(mut entries) => {
                while let Some(entry) = entries.next_entry().await? {
                    let file_type = entry.file_type().await?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if file_type.is_dir()
                        && validate_version(&name).is_ok()
                        && self.version_executable_exists(&entry.path())
                    {
                        versions.push(name);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context(crate::common::i18n::text(
                    "domain.languages.installer.failed.to.read.installed.versions",
                ));
            }
        }
        versions.sort_by(|left, right| version_order(right, left));
        Ok(versions)
    }

    pub async fn use_version(&self, version: &str) -> Result<()> {
        validate_version(version)?;
        let path = self.base_dir.join(version);
        if !self.version_executable_exists(&path) {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.not_installed_by_pkmgr",
                    &[("language", &self.language), ("version", version)]
                )
            );
        }
        fs::create_dir_all(&self.base_dir).await?;
        let current = self.base_dir.join("current");
        fs::write(current, format!("{version}\n")).await?;
        self.output.success(&crate::common::i18n::text_with(
            "domain.languages.installer.using",
            &[("value0", &self.language.to_string()), ("value1", version)],
        ));
        Ok(())
    }

    pub async fn remove_version(&self, version: &str) -> Result<()> {
        validate_version(version)?;
        let path = self.base_dir.join(version);
        if !self.version_executable_exists(&path) {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.not_installed_by_pkmgr",
                    &[("language", &self.language), ("version", version)]
                )
            );
        }
        if fs::read_to_string(self.base_dir.join("current"))
            .await
            .is_ok_and(|current| current.trim() == version)
        {
            bail!(
                "Cannot remove the active {} version; select another version first",
                self.language
            );
        }
        if self.recorded_runtime_path(&path).is_some() {
            let target = format!("{}@{}", self.mise_plugin_name(), version);
            let result = self
                .mise_command(&["uninstall", &target])
                .output()
                .await
                .context(crate::common::i18n::text(
                    "domain.languages.installer.mise.is.required.to.remove.this.managed.runtime",
                ))?;
            if !result.status.success() {
                bail!(
                    "{}",
                    crate::common::i18n::text_with(
                        "domain.languages.installer.mise.failed.to.remove.target",
                        &[
                            ("target", &target.to_string()),
                            ("value0", String::from_utf8_lossy(&result.stderr).trim())
                        ]
                    )
                );
            }
        }
        fs::remove_dir_all(path).await?;
        self.output.success(&crate::common::i18n::text_with(
            "domain.languages.installer.removed",
            &[("value0", &self.language.to_string()), ("value1", version)],
        ));
        Ok(())
    }

    fn version_executable_exists(&self, path: &Path) -> bool {
        let Some(runtime_path) = self.recorded_runtime_path(path) else {
            return self.runtime_binary_exists(path);
        };
        runtime_path.starts_with(
            self.mise_data_dir()
                .join("installs")
                .join(self.mise_plugin_name()),
        ) && self.runtime_binary_exists(&runtime_path)
    }

    fn runtime_binary_exists(&self, path: &Path) -> bool {
        let binary = match self.language.as_str() {
            "python" => "python3",
            "node" => "node",
            "go" => "go",
            "rust" => "rustc",
            "ruby" => "ruby",
            "php" => "php",
            "java" => "java",
            "dotnet" => "dotnet",
            "perl" => "perl",
            "lua" => "lua",
            _ => return false,
        };
        path.join("bin").join(binary).is_file()
            || (self.language == "dotnet" && path.join(binary).is_file())
    }

    fn recorded_runtime_path(&self, version_dir: &Path) -> Option<PathBuf> {
        let record = version_dir.join(".pkmgr-runtime-path");
        std::fs::read_to_string(record)
            .ok()
            .map(|value| PathBuf::from(value.trim()))
    }

    fn mise_data_dir(&self) -> PathBuf {
        self.base_dir
            .parent()
            .unwrap_or(&self.base_dir)
            .join("mise-data")
    }

    fn mise_config_dir(&self) -> PathBuf {
        self.base_dir
            .parent()
            .unwrap_or(&self.base_dir)
            .join("mise-config")
    }

    fn mise_command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("mise");
        command
            .args(args)
            .env("MISE_DATA_DIR", self.mise_data_dir())
            .env("MISE_CONFIG_DIR", self.mise_config_dir())
            .current_dir(self.mise_config_dir());
        command
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("FORCE_COLOR", "0");
        command
    }

    fn mise_plugin_name(&self) -> &str {
        match self.language.as_str() {
            "python" => "python",
            "node" => "node",
            "go" => "go",
            "rust" => "rust",
            "ruby" => "ruby",
            "php" => "php",
            "java" => "java",
            "dotnet" => "dotnet",
            "perl" => "perl",
            "lua" => "lua",
            _ => &self.language,
        }
    }

    async fn run_step(
        &self,
        label: &str,
        program: &str,
        args: &[&str],
        current_dir: Option<&Path>,
    ) -> Result<()> {
        self.output
            .with_spinner(label, async {
                let mut command = Command::new(program);
                command.args(args);
                if let Some(directory) = current_dir {
                    command.current_dir(directory);
                }
                command
                    .env("NO_COLOR", "1")
                    .env("CLICOLOR", "0")
                    .env("FORCE_COLOR", "0");
                let output = command.output().await.with_context(|| {
                    crate::common::i18n::text_with(
                        "domain.languages.installer.command_failed",
                        &[("command", label)],
                    )
                })?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    bail!(
                        "{}",
                        crate::common::i18n::text_with(
                            "domain.languages.installer.label.failed",
                            &[("label", label), ("value0", stderr.trim())]
                        )
                    );
                }
                Ok::<(), anyhow::Error>(())
            })
            .await
    }
}

async fn fetch_text(url: &str) -> Result<String> {
    safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(30))?
        .get(url)
        .send()
        .await
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.languages.installer.fetch_release_metadata",
                &[("url", url)],
            )
        })?
        .error_for_status()
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.languages.installer.release_metadata_request_failed",
                &[("url", url)],
            )
        })?
        .text()
        .await
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.languages.installer.read_release_metadata",
                &[("url", url)],
            )
        })
}

fn checksum_for_filename(list: &str, filename: &str) -> Result<String> {
    for line in list.lines() {
        let mut fields = line.split_whitespace();
        let Some(checksum) = fields.next() else {
            continue;
        };
        let Some(asset) = fields.next() else { continue };
        if asset.trim_start_matches('*') == filename {
            validate_sha256(checksum)?;
            return Ok(checksum.to_ascii_lowercase());
        }
    }
    bail!(
        "{}",
        crate::common::i18n::text_with(
            "domain.languages.release.checksum_missing",
            &[("filename", filename)]
        )
    )
}

fn go_checksum_for_filename(metadata: &str, filename: &str) -> Result<String> {
    let releases: serde_json::Value = serde_json::from_str(metadata).context(
        crate::common::i18n::text("domain.languages.installer.parsing.go.release.metadata"),
    )?;
    for release in releases.as_array().context(crate::common::i18n::text(
        "domain.languages.installer.go.release.metadata.must.be.an.array",
    ))? {
        let Some(files) = release["files"].as_array() else {
            continue;
        };
        for file in files {
            if file["filename"].as_str() == Some(filename) {
                let checksum = file["sha256"].as_str().context(crate::common::i18n::text(
                    "domain.languages.installer.go.release.metadata.omitted.sha.256",
                ))?;
                validate_sha256(checksum)?;
                return Ok(checksum.to_ascii_lowercase());
            }
        }
    }
    bail!(
        "{}",
        crate::common::i18n::text_with(
            "domain.languages.go.release.checksum_missing",
            &[("filename", filename)]
        )
    )
}

fn ruby_checksum_for_version(page: &str, filename: &str) -> Result<String> {
    let Some(asset_start) = page.find(filename) else {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.languages.installer.ruby.s.official.downloads.page.does.not.publish.checksu"
            )
        )
    };
    let excerpt = &page[asset_start..page.len().min(asset_start.saturating_add(700))];
    let Some(checksum_start) = excerpt.find("sha256:").map(|index| index + "sha256:".len()) else {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.languages.installer.ruby.s.official.downloads.page.does.not.publish.a.sha.2"
            )
        )
    };
    let checksum = excerpt[checksum_start..]
        .chars()
        .skip_while(|character| !character.is_ascii_hexdigit())
        .take_while(|character| character.is_ascii_hexdigit())
        .collect::<String>();
    validate_sha256(&checksum)?;
    Ok(checksum.to_ascii_lowercase())
}

fn validate_sha256(checksum: &str) -> Result<()> {
    if checksum.len() != 64
        || !checksum
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.languages.installer.release.metadata.contained.an.invalid.sha.256.checksum"
            )
        )
    }
    Ok(())
}

fn go_platform() -> Result<&'static str> {
    match std::env::consts::OS {
        "linux" => Ok("linux"),
        "macos" => Ok("darwin"),
        "windows" => Ok("windows"),
        other => bail!(
            "{}",
            crate::common::i18n::text_with("domain.languages.go.unsupported_os", &[("os", other)])
        ),
    }
}

fn go_architecture() -> Result<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("amd64"),
        "aarch64" => Ok("arm64"),
        "arm" => Ok("armv6l"),
        other => bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.languages.go.unsupported_architecture",
                &[("architecture", other)]
            )
        ),
    }
}

fn validate_version(version: &str) -> Result<()> {
    if version.is_empty()
        || version.len() > 64
        || !version.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '+' | '-')
        })
        || !version
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
    {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.languages.invalid_version",
                &[("version", version)]
            )
        );
    }
    Ok(())
}

fn ensure_unix_runtime(language: &str) -> Result<()> {
    if cfg!(target_os = "windows") {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.languages.source_archives_unsupported",
                &[("language", language)]
            )
        );
    }
    Ok(())
}

fn runtime_platform() -> Result<&'static str> {
    match std::env::consts::OS {
        "linux" => Ok("linux"),
        "macos" => Ok("darwin"),
        "windows" => Ok("win"),
        other => bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.languages.downloads_unsupported_os",
                &[("os", other)]
            )
        ),
    }
}

fn version_order(left: &str, right: &str) -> std::cmp::Ordering {
    let left = left
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect::<Vec<_>>();
    let right = right
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect::<Vec<_>>();
    left.cmp(&right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn installer(language: &str, root: &Path) -> LanguageInstaller {
        let mut config = Config::default();
        config.paths.data_dir = root.join("data").display().to_string();
        config.paths.temp_dir = root.join("temp").display().to_string();
        LanguageInstaller::new(
            language.to_owned(),
            Output::with_ui_mode(
                "never".to_owned(),
                false,
                crate::core::ui_mode::DetectedUiMode::Cli,
            ),
            &config,
        )
        .unwrap()
    }

    #[test]
    fn version_validation_rejects_paths_and_shell_metacharacters() {
        assert!(validate_version("3.12.2").is_ok());
        assert!(validate_version("20.10.0-rc.1").is_ok());
        assert!(validate_version("../bin").is_err());
        assert!(validate_version("3.12;touch").is_err());
    }

    #[test]
    fn installed_version_order_is_numeric() {
        assert!(version_order("3.12.0", "3.9.0").is_gt());
        assert!(version_order("1.2.0", "1.2").is_gt());
    }

    #[test]
    fn upstream_checksum_metadata_matches_exact_asset_names() {
        let node = checksum_for_filename(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  node.tar.xz\n",
            "node.tar.xz",
        )
        .unwrap();
        assert_eq!(
            node,
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        let go = r#"[{"files":[{"filename":"go.tar.gz","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]}]"#;
        assert_eq!(
            go_checksum_for_filename(go, "go.tar.gz").unwrap(),
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        );
    }

    #[test]
    fn missing_or_malformed_upstream_verification_data_fails_closed() {
        assert!(
            checksum_for_filename(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa other.tar.xz",
                "node.tar.xz"
            )
            .is_err()
        );
        assert!(validate_sha256("not-a-sha256").is_err());
        assert!(
            ruby_checksum_for_version("<a href=\"ruby-other.tar.gz\">x</a>", "ruby-3.2.0.tar.gz")
                .is_err()
        );
    }

    #[test]
    fn runtime_paths_and_mise_plugins_are_checked_against_managed_roots() {
        let temp = tempdir().unwrap();
        let php_installer = installer("php", temp.path());
        let version_dir = temp.path().join("php/8.3");
        let runtime = php_installer.mise_data_dir().join("installs/php/8.3/bin");
        std::fs::create_dir_all(&runtime).unwrap();
        let binary = runtime.join("php");
        std::fs::write(&binary, b"php").unwrap();
        std::fs::create_dir_all(&version_dir).unwrap();
        std::fs::write(
            version_dir.join(".pkmgr-runtime-path"),
            runtime.parent().unwrap().to_string_lossy().as_bytes(),
        )
        .unwrap();
        assert_eq!(
            php_installer.recorded_runtime_path(&version_dir),
            Some(runtime.parent().unwrap().to_path_buf())
        );
        assert!(php_installer.version_executable_exists(&version_dir));

        let outside = temp.path().join("outside");
        std::fs::create_dir_all(outside.join("bin")).unwrap();
        std::fs::write(outside.join("bin/php"), b"php").unwrap();
        std::fs::write(
            version_dir.join(".pkmgr-runtime-path"),
            outside.to_string_lossy().as_bytes(),
        )
        .unwrap();
        assert!(!php_installer.version_executable_exists(&version_dir));
        assert_eq!(
            php_installer.mise_config_dir(),
            temp.path().join("data/languages/mise-config")
        );

        for (language, expected) in [
            ("python", "python"),
            ("node", "node"),
            ("go", "go"),
            ("rust", "rust"),
            ("ruby", "ruby"),
            ("php", "php"),
            ("java", "java"),
            ("dotnet", "dotnet"),
            ("perl", "perl"),
            ("lua", "lua"),
            ("custom", "custom"),
        ] {
            assert_eq!(
                installer(language, temp.path()).mise_plugin_name(),
                expected
            );
        }
    }

    #[tokio::test]
    async fn install_rejects_unsupported_runtime_and_cleans_partial_directory() {
        let temp = tempdir().unwrap();
        let installer = installer("unsupported", temp.path());
        assert!(installer.install_version("1.2.3").await.is_err());
        assert!(!installer.base_dir.join("1.2.3").exists());
        assert!(installer.install_version("../escape").await.is_err());
        let existing = installer.base_dir.join("2.0.0");
        std::fs::create_dir_all(&existing).unwrap();
        assert!(installer.install_version("2.0.0").await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_step_reports_success_failure_and_missing_commands() {
        let temp = tempdir().unwrap();
        let installer = installer("python", temp.path());
        installer
            .run_step("print", "sh", &["-c", "printf ok"], Some(temp.path()))
            .await
            .unwrap();
        assert!(
            installer
                .run_step("failure", "sh", &["-c", "printf error >&2; exit 2"], None)
                .await
                .unwrap_err()
                .to_string()
                .contains("error")
        );
        assert!(
            installer
                .run_step("missing", "pkmgr-command-that-does-not-exist", &[], None)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn installed_versions_are_sorted_selected_and_removed_safely() {
        let temp = tempdir().unwrap();
        let installer = installer("node", temp.path());
        assert!(
            installer
                .list_installed_versions()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(installer.use_version("20.1.0").await.is_err());

        for version in ["20.1.0", "18.9.0"] {
            let executable = installer.base_dir.join(version).join("bin/node");
            std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
            std::fs::write(executable, b"node").unwrap();
        }
        let invalid = installer.base_dir.join("not a version/bin/node");
        std::fs::create_dir_all(invalid.parent().unwrap()).unwrap();
        std::fs::write(invalid, b"node").unwrap();

        assert_eq!(
            installer.list_installed_versions().await.unwrap(),
            ["20.1.0", "18.9.0"]
        );
        installer.use_version("18.9.0").await.unwrap();
        assert_eq!(
            std::fs::read_to_string(installer.base_dir.join("current")).unwrap(),
            "18.9.0\n"
        );
        assert!(installer.remove_version("18.9.0").await.is_err());
        installer.use_version("20.1.0").await.unwrap();
        installer.remove_version("18.9.0").await.unwrap();
        assert!(!installer.base_dir.join("18.9.0").exists());
        assert!(installer.remove_version("../escape").await.is_err());
    }

    #[test]
    fn runtime_binary_checks_cover_supported_names_and_dotnet_layout() {
        let temp = tempdir().unwrap();
        for (language, binary) in [
            ("python", "python3"),
            ("node", "node"),
            ("go", "go"),
            ("rust", "rustc"),
            ("ruby", "ruby"),
            ("php", "php"),
            ("java", "java"),
            ("dotnet", "dotnet"),
            ("perl", "perl"),
            ("lua", "lua"),
            ("unknown", "unknown"),
        ] {
            let installer = installer(language, temp.path());
            let runtime = temp.path().join(language);
            let executable = if language == "dotnet" {
                runtime.join(binary)
            } else {
                runtime.join("bin").join(binary)
            };
            std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
            std::fs::write(&executable, b"runtime").unwrap();
            assert_eq!(
                installer.runtime_binary_exists(&runtime),
                language != "unknown"
            );
        }
    }

    #[tokio::test]
    async fn unsupported_language_has_no_remote_version_catalog() {
        let temp = tempdir().unwrap();
        let installer = installer("unsupported", temp.path());
        assert!(installer.get_available_versions().await.is_err());
    }
}
