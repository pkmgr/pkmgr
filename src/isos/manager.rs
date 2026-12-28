use super::{DistributionCategory, IsoDistribution, distributions, verification};
use crate::core::config::Config;
use crate::ui::output::Output;
use crate::utils::download::safe_http_client;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

pub struct IsoManager {
    output: Output,
    iso_dir: PathBuf,
}

impl IsoManager {
    pub fn new(config: Config, output: Output) -> Result<Self> {
        let iso_dir = config.get_iso_dir()?;
        Ok(Self { output, iso_dir })
    }

    /// List all supported distributions or specific distribution versions
    pub async fn list(&self, distro: Option<String>) -> Result<()> {
        let distributions = distributions::get_all_distributions();

        if let Some(distro_name) = distro {
            // Show specific distribution
            if let Some(distro) = distributions.iter().find(|d| d.name == distro_name) {
                self.display_distribution_details(distro);
            } else {
                self.output.error(&crate::common::i18n::text_with(
                    "domain.isos.manager.distribution.not.found",
                    &[("value0", &distro_name.to_string())],
                ));
                self.output.info(&crate::common::i18n::text(
                    "domain.isos.manager.use.pkmgr.iso.list.to.see.all.suppor",
                ));
            }
        } else {
            // Show all distributions
            self.display_all_distributions(&distributions);
        }

        Ok(())
    }

    /// List downloaded ISOs
    pub async fn list_downloaded(&self) -> Result<()> {
        self.output
            .print_header(&crate::common::i18n::text("messages.iso_downloaded"));

        // Directory structure as specified in CLAUDE.md
        let categories = vec![
            ("Linux Desktop", "linux/desktop"),
            ("Linux Server", "linux/server"),
            ("Linux Security", "linux/security"),
            ("Linux Utility", "linux/utility"),
            ("Linux Minimal", "linux/minimal"),
            ("Linux Specialty", "linux/specialty"),
            ("Windows", "windows"),
            ("BSD", "bsd"),
            ("Other OS", "other"),
        ];

        let mut found_any = false;

        // Check each category directory
        for (_category_name, category_path) in categories {
            let category_dir = self.iso_dir.join(category_path);
            if category_dir.exists()
                && let Ok(entries) = std::fs::read_dir(&category_dir)
            {
                let isos: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .filter(|e| {
                        e.path()
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .map(|ext| ext == "iso")
                            .unwrap_or(false)
                    })
                    .filter_map(|e| e.file_name().to_str().map(String::from))
                    .collect();

                if !isos.is_empty() {
                    found_any = true;
                    self.output
                        .print_section(&crate::common::i18n::text(&format!(
                            "messages.iso_category_{}",
                            category_path.replace('/', "_")
                        )));
                    for iso in isos {
                        // Get file size
                        let iso_path = category_dir.join(&iso);
                        let size_bytes = std::fs::metadata(&iso_path)
                            .map(|metadata| metadata.len())
                            .unwrap_or(0);

                        self.output.info(&crate::common::i18n::text_with(
                            "domain.isos.manager.iso_file_item",
                            &[
                                ("iso", &iso),
                                ("size", &self.output.format_size(size_bytes)),
                            ],
                        ));
                    }
                }
            }
        }

        if !found_any {
            self.output.info(&crate::common::i18n::text(
                "domain.isos.manager.no.isos.downloaded.yet",
            ));
            self.output.info(&crate::common::i18n::text(
                "domain.isos.manager.use.pkmgr.iso.install.distro.to.down",
            ));
        }

        Ok(())
    }

    /// Download ISO (current version if no version specified)
    pub async fn install(
        &self,
        distro_name: String,
        version: Option<String>,
        requested_architecture: Option<&str>,
    ) -> Result<()> {
        self.output.print_header(&crate::common::i18n::text_with(
            "messages.iso_downloading",
            &[("distribution", &distro_name)],
        ));

        let distributions = distributions::get_all_distributions();

        let distro = distributions
            .iter()
            .find(|d| d.name == distro_name)
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "domain.isos.manager.distribution.not.found",
                    &[("value0", &distro_name)],
                ))
            })?;

        // Select version
        let iso_version = select_version(distro, version.as_deref())?;

        // Select the requested architecture or the host architecture, then its first available flavor.
        let arch = select_architecture(iso_version, requested_architecture)?;
        let flavor = iso_version
            .flavors
            .iter()
            .find(|flavor| {
                iso_version
                    .download_urls
                    .contains_key(&format!("{}-{flavor}", arch))
            })
            .or_else(|| {
                iso_version
                    .flavors
                    .first()
                    .filter(|_| iso_version.download_urls.contains_key(&arch.to_string()))
            })
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "messages.iso_download_url_missing",
                    &[("architecture", &arch.to_string())],
                ))
            })?;
        let key = format!("{}-{}", arch, flavor);
        let download_url = iso_version
            .download_urls
            .get(&key)
            .or_else(|| iso_version.download_urls.get(&arch.to_string()))
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "messages.iso_download_url_missing",
                    &[("architecture", &arch.to_string())],
                ))
            })?;

        // Determine download path based on category
        // Structure: linux/{desktop,server,security,utility,minimal,specialty}/{name}-{ver}-{arch}.iso
        //            windows/{name}-{ver}-{arch}.iso, bsd/{name}-{ver}-{arch}.iso, other/{name}-{ver}-{arch}.iso
        let category_path = match distro.category {
            DistributionCategory::Linux => {
                // Determine subcategory based on distribution properties
                if distro.name.contains("ubuntu")
                    || distro.name.contains("mint")
                    || distro.name.contains("fedora")
                    || distro.name.contains("manjaro")
                    || distro.name.contains("arch")
                    || distro.name.contains("opensuse")
                {
                    "linux/desktop"
                } else if distro.description.contains("minimal")
                    || distro.description.contains("lightweight")
                {
                    "linux/minimal"
                } else if distro.description.contains("source")
                    || distro.description.contains("declarative")
                {
                    "linux/specialty"
                } else {
                    "linux/desktop"
                }
            }
            DistributionCategory::Security => "linux/security",
            DistributionCategory::Server => "linux/server",
            DistributionCategory::BSD => "bsd",
            DistributionCategory::Utility => "linux/utility",
            DistributionCategory::Windows => "windows",
            DistributionCategory::Other => "other",
        };

        let download_dir = self.iso_dir.join(category_path);
        tokio::fs::create_dir_all(&download_dir).await?;

        let iso_filename = format!("{}-{}-{}.iso", distro_name, iso_version.version, arch);
        let iso_path = download_dir.join(&iso_filename);

        // Check if already downloaded
        if iso_path.exists() {
            let (checksum_path, signature_path) = sidecar_paths(&iso_path);
            let verifier = verification::IsoVerifier::new(self.output.clone());
            if verifier
                .verify_with_checksum_filename(
                    &iso_path,
                    checksum_path.as_deref(),
                    signature_path.as_deref(),
                    remote_filename(download_url),
                )
                .await?
            {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.iso.already.downloaded.and.verified",
                    &[("value0", &format!("{}", iso_path.display()))],
                ));
                return Ok(());
            }
            bail!(
                "An existing ISO at {} is not verified; preserve it and choose another download directory or remove it explicitly before replacing it",
                iso_path.display()
            );
        }

        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.version_and_codename",
            &[
                ("version", &iso_version.version),
                ("codename", iso_version.codename.as_deref().unwrap_or("")),
            ],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.flavor",
            &[("value0", &flavor.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.architecture",
            &[("value0", &format!("{}", arch))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.size",
            &[(
                "value0",
                &self
                    .output
                    .format_size(iso_version.size_mb.saturating_mul(1_000_000))
                    .to_string(),
            )],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.url",
            &[("value0", &download_url.to_string())],
        ));

        // Download the ISO
        self.output
            .download_start(&iso_filename, Some(iso_version.size_mb * 1_000_000));

        // Download with retry logic as specified
        let mut retry_count = 0;
        loop {
            match download_resumable(download_url, &iso_path, &self.output).await {
                Ok(_) => break,
                Err(e) => {
                    retry_count += 1;
                    if retry_count >= 3 {
                        if let Some(torrent_url) = torrent_url(download_url)
                            && try_configured_torrent(&torrent_url, &iso_path, &self.output).await?
                        {
                            break;
                        }
                        return Err(e);
                    }
                    self.output.warn(&crate::common::i18n::text_with(
                        "domain.isos.manager.download.failed.retrying.attempt.3",
                        &[("value0", &format!("{}", retry_count + 1))],
                    ));
                }
            }
        }

        let architecture_key = arch.to_string();
        let checksum_url = iso_version.checksum_urls.get(&architecture_key);
        let signature_url = iso_version.signature_urls.get(&architecture_key);
        let checksum_path = iso_path.with_extension("sha256");
        let signature_path = iso_path.with_extension("sig");

        if let Some(checksum_url) = checksum_url {
            self.output.progress(&crate::common::i18n::text(
                "domain.isos.manager.downloading.checksums",
            ));
            download_resumable(checksum_url, &checksum_path, &self.output).await?;
        }
        if let Some(signature_url) = signature_url {
            self.output.progress(&crate::common::i18n::text(
                "domain.isos.manager.downloading.signature",
            ));
            download_resumable(signature_url, &signature_path, &self.output).await?;
        }

        let verified = if checksum_url.is_some() || signature_url.is_some() {
            let verifier = verification::IsoVerifier::new(self.output.clone());
            let verified = verifier
                .verify_with_checksum_filename(
                    &iso_path,
                    checksum_url.map(|_| checksum_path.as_path()),
                    signature_url.map(|_| signature_path.as_path()),
                    remote_filename(download_url),
                )
                .await?;

            if !verified {
                if verification::handle_failed_verification(&iso_path, &self.output, retry_count)
                    .await?
                {
                    return Box::pin(self.install(
                        distro_name,
                        Some(iso_version.version.clone()),
                        Some(&architecture_key),
                    ))
                    .await;
                }
                bail!(
                    "{}",
                    crate::common::i18n::text("domain.isos.manager.iso.verification.failed")
                );
            }
            true
        } else {
            if !verification::handle_missing_checksums(&self.output).await? {
                tokio::fs::remove_file(&iso_path).await?;
                return Err(anyhow::anyhow!(crate::common::i18n::text(
                    "domain.isos.manager.cleanup.cancelled"
                )));
            }
            false
        };

        if verified {
            self.output.success(&crate::common::i18n::text_with(
                "domain.isos.manager.downloaded.and.verified",
                &[("value0", &iso_filename.to_string())],
            ));
        } else {
            self.output.warn(&crate::common::i18n::text_with(
                "domain.isos.manager.downloaded.without.published.verification.data.the",
                &[("value0", &iso_filename.to_string())],
            ));
        }
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.saved.to",
            &[("value0", &format!("{}", iso_path.display()))],
        ));

        Ok(())
    }

    /// Delete downloaded ISO file
    pub async fn remove(&self, iso_file: String) -> Result<()> {
        self.output.print_header(&crate::common::i18n::text_with(
            "messages.iso_removing",
            &[("file", &iso_file)],
        ));

        // Search for the ISO in all category directories
        let categories = [
            "linux/desktop",
            "linux/server",
            "linux/security",
            "linux/utility",
            "linux/minimal",
            "linux/specialty",
            "windows",
            "bsd",
            "other",
        ];

        for category in &categories {
            let category_dir = self.iso_dir.join(category);
            if !category_dir.exists() {
                continue;
            }

            // Use walkdir to search recursively
            use walkdir::WalkDir;
            for entry in WalkDir::new(&category_dir) {
                if let Ok(entry) = entry
                    && entry.file_name() == iso_file.as_str()
                {
                    let iso_path = entry.path();

                    self.output.info(&crate::common::i18n::text_with(
                        "domain.isos.manager.found.iso.at",
                        &[("value0", &format!("{}", iso_path.display()))],
                    ));

                    // Confirm deletion
                    let prompt = self.output.prompt();

                    if prompt.confirm(&crate::common::i18n::text(
                        "domain.isos.manager.delete.this.iso",
                    ))? {
                        tokio::fs::remove_file(iso_path).await?;
                        self.output.success(&crate::common::i18n::text(
                            "domain.isos.manager.iso.deleted.successfully",
                        ));

                        // Also remove associated checksum files if they exist
                        let checksum_path = iso_path.with_extension("sha256");
                        if checksum_path.exists() {
                            tokio::fs::remove_file(checksum_path).await?;
                        }

                        let sig_path = iso_path.with_extension("sig");
                        if sig_path.exists() {
                            tokio::fs::remove_file(sig_path).await?;
                        }
                    } else {
                        self.output.info(&crate::common::i18n::text(
                            "domain.isos.manager.deletion.cancelled",
                        ));
                    }

                    return Ok(());
                }
            }
        }

        self.output.error(&crate::common::i18n::text_with(
            "domain.isos.manager.iso.file.not.found",
            &[("value0", &iso_file.to_string())],
        ));
        self.output.info(&crate::common::i18n::text(
            "domain.isos.manager.use.pkmgr.iso.list.downloaded.to.see",
        ));

        Ok(())
    }

    /// Show distribution information
    pub async fn info(&self, distro_name: String) -> Result<()> {
        let distributions = distributions::get_all_distributions();

        let distro = distributions
            .iter()
            .find(|d| d.name == distro_name)
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "domain.isos.manager.distribution.not.found",
                    &[("value0", &distro_name)],
                ))
            })?;

        self.display_distribution_info(distro);

        Ok(())
    }

    /// Verify ISO checksums and signatures
    pub async fn verify(&self, iso_file: Option<String>) -> Result<()> {
        if let Some(file) = iso_file {
            self.output.print_header(&crate::common::i18n::text_with(
                "messages.iso_verifying",
                &[("file", &file)],
            ));

            // Find the ISO file
            let iso_path = self.find_iso_file(&file)?;
            self.verify_iso_path(&iso_path).await?;
        } else {
            self.output
                .print_header(&crate::common::i18n::text("messages.iso_verifying_all"));
            let iso_paths = discover_iso_files(&self.iso_dir)?;
            if iso_paths.is_empty() {
                self.output.info(&crate::common::i18n::text(
                    "domain.isos.manager.no.downloaded.iso.files.found",
                ));
                return Ok(());
            }

            let mut failures = Vec::new();
            for iso_path in &iso_paths {
                if let Err(error) = self.verify_iso_path(iso_path).await {
                    self.output.error(&crate::common::i18n::text_with(
                        "domain.isos.manager.error",
                        &[
                            ("value0", &format!("{}", iso_path.display())),
                            ("error", &format!("{}", error)),
                        ],
                    ));
                    failures.push(iso_path.display().to_string());
                }
            }

            if !failures.is_empty() {
                bail!(
                    "{}",
                    crate::common::i18n::plural(
                        "domain.isos.manager.verification.failed",
                        failures.len() as f64,
                        &[],
                    )
                );
            }
            self.output.success(&crate::common::i18n::plural(
                "domain.isos.manager.verified.iso.image.s",
                iso_paths.len() as f64,
                &[],
            ));
        }

        Ok(())
    }

    /// Remove old/duplicate ISO files
    pub async fn clean(&self) -> Result<()> {
        self.output
            .print_header(&crate::common::i18n::text("messages.iso_cleaning"));

        let duplicates =
            obsolete_iso_files(&self.iso_dir, &distributions::get_all_distributions())?;

        if duplicates.is_empty() {
            self.output.info(&crate::common::i18n::text(
                "domain.isos.manager.no.old.or.duplicate.isos.found",
            ));
        } else {
            self.output.info(&crate::common::i18n::plural(
                "domain.isos.manager.found.old.duplicate.isos",
                duplicates.len() as f64,
                &[],
            ));

            // Show list and confirm deletion
            for iso in &duplicates {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.duplicate_iso_item",
                    &[("path", &iso.display().to_string())],
                ));
            }

            let prompt = self.output.prompt();

            if prompt.confirm(&crate::common::i18n::text(
                "domain.isos.manager.delete.these.isos",
            ))? {
                for iso in duplicates {
                    self.output.info(&crate::common::i18n::text_with(
                        "domain.isos.manager.deleting",
                        &[("value0", &format!("{}", iso.display()))],
                    ));
                    tokio::fs::remove_file(&iso).await.with_context(|| {
                        crate::common::i18n::text_with(
                            "domain.isos.manager.remove_obsolete_iso",
                            &[("path", &iso.display().to_string())],
                        )
                    })?;
                    for sidecar in [sidecar_paths(&iso).0, sidecar_paths(&iso).1]
                        .into_iter()
                        .flatten()
                    {
                        if sidecar.exists() {
                            tokio::fs::remove_file(&sidecar).await.with_context(|| {
                                crate::common::i18n::text_with(
                                    "domain.isos.remove_verification_file",
                                    &[("path", &sidecar.display().to_string())],
                                )
                            })?;
                        }
                    }
                }
                self.output.success(&crate::common::i18n::text(
                    "domain.isos.manager.cleanup.complete",
                ));
            } else {
                self.output.info(&crate::common::i18n::text(
                    "domain.isos.manager.cleanup.cancelled",
                ));
            }
        }

        Ok(())
    }

    // Helper methods

    async fn verify_iso_path(&self, iso_path: &Path) -> Result<()> {
        let (checksum_path, signature_path) = sidecar_paths(iso_path);
        let distributions = distributions::get_all_distributions();
        let checksum_filename = published_iso_filename(iso_path, &distributions);
        let verifier = verification::IsoVerifier::new(self.output.clone());
        let verified = verifier
            .verify_with_checksum_filename(
                iso_path,
                checksum_path.as_deref(),
                signature_path.as_deref(),
                checksum_filename.as_deref(),
            )
            .await?;
        if !verified {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.isos.manager.iso.has.no.valid.published.checksum.or.signature"
                )
            );
        }
        self.output.success(&crate::common::i18n::text(
            "domain.isos.manager.iso.verification.successful",
        ));
        Ok(())
    }

    fn display_all_distributions(&self, distributions: &[IsoDistribution]) {
        self.output.print_header(&crate::common::i18n::text(
            "messages.iso_supported_distributions",
        ));

        // Group by category
        let mut by_category: std::collections::HashMap<String, Vec<&IsoDistribution>> =
            std::collections::HashMap::new();

        for distro in distributions {
            let category = format!("{}", distro.category);
            by_category.entry(category).or_default().push(distro);
        }

        // Display each category
        for (category, distros) in by_category {
            self.output.print_section(&category);

            for distro in distros {
                let current_version = distro
                    .versions
                    .iter()
                    .find(|v| v.is_current)
                    .map(|v| v.version.as_str())
                    .unwrap_or("N/A");

                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.distribution_item",
                    &[
                        ("name", &distro.name),
                        ("display_name", &distro.display_name),
                        ("current_version", current_version),
                    ],
                ));
            }
        }

        self.output.info("");
        self.output.info(&crate::common::i18n::text(
            "domain.isos.manager.use.pkmgr.iso.list.distro.for.versio",
        ));
        self.output.info(&crate::common::i18n::text(
            "domain.isos.manager.use.pkmgr.iso.install.distro.to.down",
        ));
    }

    fn display_distribution_details(&self, distro: &IsoDistribution) {
        self.output.print_header(&crate::common::i18n::text_with(
            "messages.iso_details",
            &[("distribution", &distro.display_name)],
        ));

        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.name",
            &[("value0", &distro.display_name.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.id",
            &[("value0", &distro.name.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.category",
            &[("value0", &format!("{}", distro.category))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.homepage",
            &[("value0", &distro.homepage.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.description",
            &[("value0", &distro.description.to_string())],
        ));

        self.output.print_section(&crate::common::i18n::text(
            "messages.iso_available_versions",
        ));

        let header_labels = [
            crate::common::i18n::text("messages.iso_version"),
            crate::common::i18n::text("messages.iso_codename"),
            crate::common::i18n::text("messages.iso_release_date"),
            crate::common::i18n::text("messages.iso_type"),
            crate::common::i18n::text("messages.iso_architectures"),
            crate::common::i18n::text("messages.iso_size"),
        ];
        let headers = header_labels.iter().map(String::as_str).collect::<Vec<_>>();
        let mut rows = Vec::new();

        for version in &distro.versions {
            let version_type = if version.is_lts {
                "LTS"
            } else if version.is_current {
                "Current"
            } else {
                "Legacy"
            };

            let archs = version
                .architectures
                .iter()
                .map(|a| format!("{}", a))
                .collect::<Vec<_>>()
                .join(", ");

            rows.push(vec![
                version.version.clone(),
                version
                    .codename
                    .clone()
                    .unwrap_or_else(|| "N/A".to_string()),
                version
                    .release_date
                    .clone()
                    .unwrap_or_else(|| "N/A".to_string()),
                version_type.to_string(),
                archs,
                self.output
                    .format_size(version.size_mb.saturating_mul(1_000_000)),
            ]);
        }

        self.output.print_table(&headers, &rows);

        if !distro.versions.is_empty() && !distro.versions[0].flavors.is_empty() {
            self.output
                .print_section(&crate::common::i18n::text("messages.iso_available_flavors"));
            for flavor in &distro.versions[0].flavors {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.flavor_item",
                    &[("flavor", flavor)],
                ));
            }
        }
    }

    fn display_distribution_info(&self, distro: &IsoDistribution) {
        self.output
            .print_header(&format!("ℹ️ {} Information", distro.display_name));

        self.output
            .print_section(&crate::common::i18n::text("messages.iso_overview"));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.name",
            &[("value0", &distro.display_name.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.id",
            &[("value0", &distro.name.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.category",
            &[("value0", &format!("{}", distro.category))],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.homepage",
            &[("value0", &distro.homepage.to_string())],
        ));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.description",
            &[("value0", &distro.description.to_string())],
        ));

        if let Some(current) = distro.versions.iter().find(|v| v.is_current) {
            self.output
                .print_section(&crate::common::i18n::text("messages.iso_current_version"));
            self.output.info(&crate::common::i18n::text_with(
                "domain.isos.manager.version_label",
                &[("version", &current.version)],
            ));
            if let Some(codename) = &current.codename {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.codename",
                    &[("value0", &codename.to_string())],
                ));
            }
            if let Some(date) = &current.release_date {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.isos.manager.released",
                    &[("value0", &date.to_string())],
                ));
            }
            self.output.info(&crate::common::i18n::text_with(
                "domain.isos.manager.size",
                &[(
                    "value0",
                    &self
                        .output
                        .format_size(current.size_mb.saturating_mul(1_000_000))
                        .to_string(),
                )],
            ));
        }

        self.output
            .print_section(&crate::common::i18n::text("messages.iso_download_command"));
        self.output.info(&crate::common::i18n::text_with(
            "domain.isos.manager.install_command",
            &[("distribution", &distro.name)],
        ));

        if distro.versions.len() > 1 {
            self.output.info("");
            self.output.info(&crate::common::i18n::text(
                "domain.isos.manager.specific.version",
            ));
            self.output.info(&crate::common::i18n::text_with(
                "domain.isos.manager.install_command_version",
                &[
                    ("distribution", &distro.name),
                    ("version", &distro.versions[1].version),
                ],
            ));
        }
    }

    fn find_iso_file(&self, filename: &str) -> Result<PathBuf> {
        use walkdir::WalkDir;

        for entry in WalkDir::new(&self.iso_dir) {
            if let Ok(entry) = entry
                && entry.file_name() == filename
            {
                return Ok(entry.path().to_path_buf());
            }
        }

        Err(anyhow::anyhow!(crate::common::i18n::text_with(
            "domain.isos.manager.iso.file.not.found",
            &[("value0", filename)],
        )))
    }
}

fn discover_iso_files(root: &Path) -> Result<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut paths = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry.with_context(|| {
            crate::common::i18n::text_with(
                "domain.isos.manager.walk_iso_directory",
                &[("path", &root.display().to_string())],
            )
        })?;
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("iso"))
        {
            paths.push(entry.into_path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn select_version<'a>(
    distro: &'a IsoDistribution,
    requested: Option<&str>,
) -> Result<&'a super::IsoVersion> {
    if let Some(version) = requested {
        return distro
            .versions
            .iter()
            .find(|entry| entry.version == version)
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "messages.iso_version_missing",
                    &[("version", version), ("distribution", &distro.name)],
                ))
            });
    }
    distro
        .versions
        .iter()
        .find(|entry| entry.is_current)
        .or_else(|| distro.versions.first())
        .ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text_with(
                "messages.iso_no_versions",
                &[("distribution", &distro.name)],
            ))
        })
}

fn select_architecture<'a>(
    version: &'a super::IsoVersion,
    requested: Option<&str>,
) -> Result<&'a super::Architecture> {
    let requested = requested.map(normalize_architecture);
    version
        .architectures
        .iter()
        .find(|architecture| {
            let name = architecture.to_string();
            requested.as_deref().unwrap_or(std::env::consts::ARCH) == name
        })
        .ok_or_else(|| {
            let available = version
                .architectures
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::anyhow!(crate::common::i18n::text_with(
                "messages.iso_architecture_unavailable",
                &[("available", &available)],
            ))
        })
}

fn normalize_architecture(value: &str) -> String {
    match value.to_ascii_lowercase().as_str() {
        "amd64" | "x64" => "x86_64".to_owned(),
        "arm64" => "aarch64".to_owned(),
        "armv7l" => "armv7".to_owned(),
        other => other.to_owned(),
    }
}

async fn download_resumable(url: &str, destination: &Path, output: &Output) -> Result<()> {
    let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(300))?;
    let partial = destination.with_extension(format!(
        "{}.part",
        destination
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("download")
    ));
    if std::fs::symlink_metadata(&partial).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        bail!(
            "Refusing to write through partial-download symlink {}",
            partial.display()
        );
    }
    let _cleanup_on_interrupt =
        CleanupOnInterrupt::new(partial.clone(), crate::core::shutdown::is_requested);
    let offset = tokio::fs::metadata(&partial)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let mut request = client.get(url);
    if offset > 0 {
        request = request.header("range", format!("bytes={offset}-"));
    }
    let mut response = request.send().await?;
    if offset > 0 && response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        response = client.get(url).send().await?;
    }
    let status = response.status();
    let append = status == reqwest::StatusCode::PARTIAL_CONTENT;
    if !append {
        response.error_for_status_ref()?;
    }
    let content_range = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok());
    let expected_range_length =
        validate_download_response(status, offset, content_range, response.content_length())?;
    let expected_total = expected_range_length.map(|(_, total)| total);
    let expected_bytes = expected_range_length.map(|(length, _)| length);
    let progress_total = expected_total.unwrap_or(0);
    let progress_manager = output.progress_manager();
    let progress_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ISO image");
    let progress = progress_manager.create_download_bar(progress_total, progress_name);
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(&partial)
        .await?;
    use futures_util::StreamExt;
    let mut stream = response.bytes_stream();
    let mut position = if append { offset } else { 0 };
    let mut transferred = 0u64;
    let started = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        use tokio::io::AsyncWriteExt;
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        position += chunk.len() as u64;
        transferred += chunk.len() as u64;
        progress_manager.update_download_bar(
            &progress,
            progress_name,
            position,
            progress_total,
            transferred,
            started,
        );
    }
    use tokio::io::AsyncWriteExt;
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    if expected_bytes.is_some_and(|expected| transferred != expected) {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.resumed.iso.response.did.not.contain.the.complete.adver"
            )
        );
    }
    if let Some(expected_total) = expected_total
        && tokio::fs::metadata(&partial).await?.len() != expected_total
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.downloaded.iso.length.does.not.match.the.server.s.adver"
            )
        );
    }
    tokio::fs::rename(&partial, destination)
        .await
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.isos.manager.install_completed_download",
                &[("path", &destination.display().to_string())],
            )
        })?;
    progress.finish_with_message(crate::common::i18n::text("progress.download.complete"));
    Ok(())
}

struct CleanupOnInterrupt<F: Fn() -> bool> {
    path: PathBuf,
    interrupted: F,
}

impl<F: Fn() -> bool> CleanupOnInterrupt<F> {
    fn new(path: PathBuf, interrupted: F) -> Self {
        Self { path, interrupted }
    }
}

impl<F> Drop for CleanupOnInterrupt<F>
where
    F: Fn() -> bool,
{
    fn drop(&mut self) {
        if (self.interrupted)() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn parse_content_range(value: &str) -> Result<(u64, u64, u64)> {
    let (unit, range) = value.split_once(' ').context(crate::common::i18n::text(
        "domain.isos.manager.malformed.content.range.header",
    ))?;
    if unit != "bytes" {
        bail!(
            "{}",
            crate::common::i18n::text("domain.isos.manager.content.range.must.use.byte.offsets")
        );
    }
    let (bounds, total) = range.split_once('/').context(crate::common::i18n::text(
        "domain.isos.manager.malformed.content.range.bounds",
    ))?;
    let (start, end) = bounds.split_once('-').context(crate::common::i18n::text(
        "domain.isos.manager.malformed.content.range.byte.range",
    ))?;
    let start = start.parse::<u64>().context(crate::common::i18n::text(
        "domain.isos.manager.malformed.content.range.start.offset",
    ))?;
    let end = end.parse::<u64>().context(crate::common::i18n::text(
        "domain.isos.manager.malformed.content.range.end.offset",
    ))?;
    let total = total.parse::<u64>().context(crate::common::i18n::text(
        "domain.isos.manager.content.range.must.advertise.the.total.size",
    ))?;
    if start > end || end >= total {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.content.range.bounds.are.outside.the.advertised.total.s"
            )
        );
    }
    Ok((start, end, total))
}

fn validate_download_response(
    status: reqwest::StatusCode,
    requested_offset: u64,
    content_range: Option<&str>,
    content_length: Option<u64>,
) -> Result<Option<(u64, u64)>> {
    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        if requested_offset == 0 {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.isos.manager.server.returned.a.partial.iso.response.without.a.reques"
                )
            );
        }
        let value = content_range.context(crate::common::i18n::text(
            "domain.isos.manager.resumed.iso.response.has.no.valid.content.range.header",
        ))?;
        let (start, end, total) = parse_content_range(value)?;
        if start != requested_offset {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.isos.manager.server.resumed.the.iso.download.at.an.unexpected.byte.o"
                )
            );
        }
        let range_length = end - start + 1;
        if content_length.is_some_and(|length| length != range_length) {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.isos.manager.resumed.iso.response.length.does.not.match.its.content"
                )
            );
        }
        return Ok(Some((range_length, total)));
    }
    if status != reqwest::StatusCode::OK {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.server.returned.an.unexpected.status.for.the.iso.downlo"
            )
        );
    }
    Ok(content_length.map(|total| (total, total)))
}

fn torrent_url(download_url: &str) -> Option<String> {
    let mut parsed = reqwest::Url::parse(download_url).ok()?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return None;
    }
    let path = parsed.path().to_owned();
    let stem = path.strip_suffix(".iso")?;
    parsed.set_path(&format!("{stem}.torrent"));
    Some(parsed.into())
}

async fn try_configured_torrent(
    torrent_url: &str,
    destination: &Path,
    output: &Output,
) -> Result<bool> {
    let Ok(client_path) = std::env::var("PKMGR_TORRENT_CLIENT") else {
        return Ok(false);
    };
    if client_path.trim().is_empty() {
        return Ok(false);
    }
    let url = reqwest::Url::parse(torrent_url)?;
    if url.scheme() != "https" && url.scheme() != "http" {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.torrent.metadata.url.must.use.http.or.https"
            )
        );
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let filename = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text(
                "messages.iso_invalid_destination_filename"
            ))
        })?;
    output.progress(&crate::common::i18n::text(
        "domain.isos.manager.trying.configured.torrent.source",
    ));
    let spinner = output
        .progress_manager()
        .create_spinner("Downloading ISO through torrent");
    let status = tokio::process::Command::new(client_path)
        .arg("--dir")
        .arg(parent)
        .arg("--out")
        .arg(filename)
        .arg("--continue=true")
        .arg(torrent_url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .context(crate::common::i18n::text(
            "domain.isos.manager.running.configured.torrent.client",
        ))?;
    spinner.finish_and_clear();
    if !status.success() {
        return Ok(false);
    }
    let metadata = tokio::fs::symlink_metadata(destination).await?;
    if !metadata.file_type().is_file() || metadata.len() == 0 {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.isos.manager.torrent.client.did.not.produce.a.regular.non.empty.iso"
            )
        );
    }
    Ok(true)
}

pub(crate) fn sidecar_paths(iso_path: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let adjacent_path = |extension: &str| {
        let replaced = iso_path.with_extension(extension);
        if replaced.is_file() {
            Some(replaced)
        } else {
            let filename = iso_path.file_name()?.to_str()?;
            let appended = iso_path.with_file_name(format!("{filename}.{extension}"));
            appended.is_file().then_some(appended)
        }
    };
    (adjacent_path("sha256"), adjacent_path("sig"))
}

fn remote_filename(url: &str) -> Option<&str> {
    let filename = url.rsplit('/').next()?.split('?').next()?;
    (!filename.is_empty() && filename != "." && filename != "..").then_some(filename)
}

fn published_iso_filename(iso_path: &Path, distributions: &[IsoDistribution]) -> Option<String> {
    let filename = iso_path.file_name()?.to_str()?;
    for distribution in distributions {
        for version in &distribution.versions {
            for architecture in &version.architectures {
                let expected = format!(
                    "{}-{}-{}.iso",
                    distribution.name, version.version, architecture
                );
                if filename != expected {
                    continue;
                }
                for flavor in &version.flavors {
                    let key = format!("{}-{}", architecture, flavor);
                    if let Some(url) = version.download_urls.get(&key) {
                        return remote_filename(url).map(str::to_string);
                    }
                }
                return version
                    .download_urls
                    .values()
                    .next()
                    .and_then(|url| remote_filename(url))
                    .map(str::to_string);
            }
        }
    }
    None
}

fn obsolete_iso_files(root: &Path, distributions: &[IsoDistribution]) -> Result<Vec<PathBuf>> {
    let mut obsolete = Vec::new();
    for path in discover_iso_files(root)? {
        let Some(filename) = path.file_name().and_then(|filename| filename.to_str()) else {
            continue;
        };
        for distribution in distributions {
            let Some(version_suffix) = filename
                .strip_prefix(&format!("{}-", distribution.name))
                .and_then(|name| name.strip_suffix(".iso"))
            else {
                continue;
            };
            let Some((version, architecture)) = version_suffix.rsplit_once('-') else {
                continue;
            };
            let known_version = distribution.versions.iter().find(|entry| {
                entry.version == version
                    && entry
                        .architectures
                        .iter()
                        .any(|arch| arch.to_string() == architecture)
            });
            if known_version.is_some_and(|entry| !entry.is_current) {
                obsolete.push(path.clone());
            }
            break;
        }
    }
    Ok(obsolete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso::IsoVersion;
    use std::collections::HashMap;

    fn distribution() -> IsoDistribution {
        let version = |version: &str, is_current| IsoVersion {
            version: version.to_string(),
            codename: None,
            release_date: None,
            is_lts: false,
            is_current,
            architectures: vec![super::super::Architecture::X86_64],
            flavors: vec!["desktop".to_string()],
            download_urls: HashMap::new(),
            checksum_urls: HashMap::new(),
            signature_urls: HashMap::new(),
            size_mb: 1,
        };
        IsoDistribution {
            name: "example-os".to_string(),
            display_name: "Example OS".to_string(),
            category: DistributionCategory::Linux,
            versions: vec![version("2.0", true), version("1.0", false)],
            homepage: "https://example.invalid".to_string(),
            description: "Test distribution".to_string(),
        }
    }

    #[test]
    fn interrupted_download_removes_partial_file_but_failed_retry_keeps_it() {
        let directory = tempfile::tempdir().expect("create temporary test directory");
        for (name, interrupted, remains) in [
            ("interrupted.part", true, false),
            ("retry.part", false, true),
        ] {
            let path = directory.path().join(name);
            std::fs::write(&path, b"partial").expect("write partial download");
            let cleanup = CleanupOnInterrupt::new(path.clone(), move || interrupted);
            drop(cleanup);
            assert_eq!(path.exists(), remains, "unexpected cleanup for {name}");
        }
    }

    #[test]
    fn resume_response_requires_a_complete_range_from_the_requested_offset() {
        assert_eq!(
            validate_download_response(
                reqwest::StatusCode::PARTIAL_CONTENT,
                10,
                Some("bytes 10-12/20"),
                Some(3),
            )
            .expect("valid resume range"),
            Some((3, 20))
        );
        assert_eq!(
            validate_download_response(reqwest::StatusCode::OK, 10, None, Some(20))
                .expect("full response restarts the download"),
            Some((20, 20))
        );
        for (offset, range, length) in [
            (0, Some("bytes 0-2/3"), Some(3)),
            (10, Some("bytes 9-12/20"), Some(4)),
            (10, Some("bytes 10-20/20"), Some(11)),
            (10, Some("bytes 10-12/20"), Some(2)),
            (10, Some("bytes 10-12/*"), Some(3)),
            (10, None, Some(3)),
        ] {
            assert!(
                validate_download_response(
                    reqwest::StatusCode::PARTIAL_CONTENT,
                    offset,
                    range,
                    length,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn discovers_sorted_iso_files_and_ignores_other_files() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let category = temp.path().join("linux/desktop");
        std::fs::create_dir_all(&category).expect("create category");
        std::fs::write(category.join("z.iso"), b"z").expect("write ISO");
        std::fs::write(category.join("a.ISO"), b"a").expect("write uppercase ISO");
        std::fs::write(category.join("notes.txt"), b"not an ISO").expect("write text file");

        let files = discover_iso_files(temp.path()).expect("discover ISOs");
        assert_eq!(files.len(), 2);
        assert!(files[0].ends_with("a.ISO"));
        assert!(files[1].ends_with("z.iso"));
        assert!(
            discover_iso_files(&temp.path().join("missing"))
                .expect("missing root is empty")
                .is_empty()
        );
    }

    #[test]
    fn cleanup_selects_only_known_noncurrent_versions() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let category = temp.path().join("linux/desktop");
        std::fs::create_dir_all(&category).expect("create category");
        let obsolete = category.join("example-os-1.0-x86_64.iso");
        std::fs::write(&obsolete, b"old image").expect("write old ISO");
        std::fs::write(category.join("example-os-2.0-x86_64.iso"), b"current")
            .expect("write current ISO");
        std::fs::write(category.join("other-os-1.0-x86_64.iso"), b"unknown")
            .expect("write unknown ISO");

        assert_eq!(
            obsolete_iso_files(temp.path(), &[distribution()]).expect("find obsolete ISOs"),
            vec![obsolete]
        );
    }

    #[test]
    fn sidecar_paths_find_replaced_and_appended_names() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let iso_path = temp.path().join("image.iso");
        std::fs::write(&iso_path, b"image").expect("write ISO");
        let checksum_path = temp.path().join("image.sha256");
        let signature_path = temp.path().join("image.iso.sig");
        std::fs::write(&checksum_path, b"checksum").expect("write checksum");
        std::fs::write(&signature_path, b"signature").expect("write signature");

        let sidecars = sidecar_paths(&iso_path);
        assert_eq!(sidecars.0, Some(checksum_path));
        assert_eq!(sidecars.1, Some(signature_path));
    }

    #[test]
    fn remote_filename_rejects_empty_and_directory_names() {
        assert_eq!(
            remote_filename("https://example.test/releases/image.iso?x=1"),
            Some("image.iso")
        );
        assert_eq!(remote_filename("https://example.test/releases/"), None);
        assert_eq!(remote_filename("https://example.test/releases/.."), None);
    }

    #[test]
    fn version_selection_uses_current_by_default_and_exact_requested_pin() {
        let distro = distribution();
        assert_eq!(select_version(&distro, None).unwrap().version, "2.0");
        assert_eq!(select_version(&distro, Some("1.0")).unwrap().version, "1.0");
        assert!(select_version(&distro, Some("3.0")).is_err());
    }

    #[test]
    fn architecture_selection_normalizes_aliases_and_rejects_unavailable_targets() {
        let distro = distribution();
        let version = &distro.versions[0];
        assert_eq!(
            select_architecture(version, Some("amd64"))
                .unwrap()
                .to_string(),
            "x86_64"
        );
        assert_eq!(
            select_architecture(version, Some("arm64"))
                .unwrap_err()
                .to_string(),
            "Requested architecture is unavailable; supported: x86_64"
        );
    }

    #[test]
    fn torrent_fallback_uses_only_http_iso_sibling_urls() {
        assert_eq!(
            torrent_url("https://mirror.example/releases/live.iso?token=ok"),
            Some("https://mirror.example/releases/live.torrent?token=ok".to_owned())
        );
        assert_eq!(torrent_url("https://mirror.example/live.img"), None);
        assert_eq!(torrent_url("file:///tmp/live.iso"), None);
    }

    #[test]
    fn maps_local_iso_names_to_published_checksum_names() {
        let mut distro = distribution();
        distro.versions[0].download_urls.insert(
            "x86_64-desktop".to_string(),
            "https://example.test/releases/example-live.iso".to_string(),
        );

        assert_eq!(
            published_iso_filename(Path::new("example-os-2.0-x86_64.iso"), &[distro.clone()]),
            Some("example-live.iso".to_string())
        );
        assert_eq!(
            published_iso_filename(Path::new("unmanaged.iso"), &[distro]),
            None
        );
    }

    #[test]
    fn distribution_display_paths_cover_version_metadata_and_empty_fallbacks() {
        let output = Output::new("never".to_string(), false);
        let manager = IsoManager::new(Config::default(), output)
            .expect("create ISO manager without touching the ISO directory");
        let mut distro = distribution();
        distro.versions[0].codename = Some("stable".to_string());
        distro.versions[0].release_date = Some("2025-01-01".to_string());
        distro.versions[0].is_lts = true;
        distro.versions[0]
            .architectures
            .push(super::super::Architecture::Aarch64);
        distro.versions[0].flavors = vec!["desktop".to_string(), "server".to_string()];
        distro.versions[1].codename = Some("legacy".to_string());
        distro.versions[1].release_date = Some("2020-01-01".to_string());

        manager.display_all_distributions(std::slice::from_ref(&distro));
        manager.display_distribution_details(&distro);
        manager.display_distribution_info(&distro);

        let mut without_current = distro.clone();
        without_current.versions.iter_mut().for_each(|version| {
            version.is_current = false;
            version.is_lts = false;
            version.codename = None;
            version.release_date = None;
            version.flavors.clear();
        });
        manager.display_all_distributions(&[without_current.clone()]);
        manager.display_distribution_details(&without_current);
        manager.display_distribution_info(&without_current);
    }
}
