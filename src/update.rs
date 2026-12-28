use crate::ui::{output::Output, progress::ProgressManager};
use crate::utils::download::{SafeHttpClient, safe_http_client};
use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UpdateBranch {
    Stable,
    Beta,
    Daily,
}

impl UpdateBranch {
    pub fn as_str(&self) -> &str {
        match self {
            UpdateBranch::Stable => "stable",
            UpdateBranch::Beta => "beta",
            UpdateBranch::Daily => "daily",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "stable" => Ok(UpdateBranch::Stable),
            "beta" => Ok(UpdateBranch::Beta),
            "daily" => Ok(UpdateBranch::Daily),
            _ => anyhow::bail!(
                "{}",
                crate::common::i18n::text_with("domain.update.invalid.branch", &[("branch", s)])
            ),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct UpdateConfig {
    branch: String,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            branch: "stable".to_string(),
        }
    }
}

pub struct UpdateManager {
    config_path: PathBuf,
    current_version: String,
    repo_owner: String,
    repo_name: String,
    output: Output,
}

fn parse_latest_version(branch: UpdateBranch, json: &serde_json::Value) -> Result<Option<String>> {
    match branch {
        UpdateBranch::Stable => {
            let tag = json["tag_name"]
                .as_str()
                .context(crate::common::i18n::text(
                    "domain.update.no.tag.name.in.response",
                ))?;
            Ok(Some(tag.trim_start_matches('v').to_string()))
        }
        UpdateBranch::Beta => {
            let releases = json.as_array().context(crate::common::i18n::text(
                "domain.update.expected.array.of.releases",
            ))?;
            for release in releases {
                if release["prerelease"].as_bool() == Some(true)
                    && let Some(tag) = release["tag_name"].as_str()
                    && tag.contains("-beta")
                {
                    return Ok(Some(tag.trim_start_matches('v').to_string()));
                }
            }
            Ok(None)
        }
        UpdateBranch::Daily => {
            let releases = json.as_array().context(crate::common::i18n::text(
                "domain.update.expected.array.of.releases",
            ))?;
            for release in releases {
                if release["prerelease"].as_bool() == Some(true)
                    && let Some(tag) = release["tag_name"].as_str()
                    && !tag.contains("-beta")
                    && tag.chars().all(|character| character.is_ascii_digit())
                {
                    return Ok(Some(tag.to_string()));
                }
            }
            Ok(None)
        }
    }
}

impl UpdateManager {
    pub fn new(current_version: String, output: Output) -> Result<Self> {
        let config_dir = crate::core::config::Config::get_config_dir()?;

        fs::create_dir_all(&config_dir)?;
        crate::core::config::set_private_dir(&config_dir)?;

        Ok(Self {
            config_path: config_dir.join("update.toml"),
            current_version,
            repo_owner: "pkmgr".to_string(),
            repo_name: "pkmgr".to_string(),
            output,
        })
    }

    pub fn get_branch(&self) -> Result<UpdateBranch> {
        if !self.config_path.exists() {
            return Ok(UpdateBranch::Stable);
        }

        let content = fs::read_to_string(&self.config_path)?;
        let config: UpdateConfig = toml::from_str(&content)?;
        UpdateBranch::parse(&config.branch)
    }

    pub fn set_branch(&self, branch: UpdateBranch) -> Result<()> {
        let config = UpdateConfig {
            branch: branch.as_str().to_string(),
        };

        let content = toml::to_string_pretty(&config)?;
        fs::write(&self.config_path, content)?;
        crate::core::config::set_private_file(&self.config_path)?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.update.branch.set",
            &[("branch", branch.as_str())],
        ));
        Ok(())
    }

    pub async fn check_for_updates(&self) -> Result<Option<String>> {
        let branch = self.get_branch()?;

        self.output.progress(&crate::common::i18n::text_with(
            "domain.update.checking.branch",
            &[("branch", branch.as_str())],
        ));

        let latest_version = self.fetch_latest_version(branch).await?;

        if let Some(ref version) = latest_version {
            if version != &self.current_version {
                self.output.info(&crate::common::i18n::text_with(
                    "domain.update.version.available",
                    &[("current", &self.current_version), ("latest", version)],
                ));
                return Ok(Some(version.clone()));
            } else {
                self.output.success(&crate::common::i18n::text_with(
                    "domain.update.already.current",
                    &[("version", &self.current_version)],
                ));
            }
        } else {
            self.output.info(&crate::common::i18n::text(
                "domain.update.no.updates.available",
            ));
        }

        Ok(latest_version)
    }

    async fn fetch_latest_version(&self, branch: UpdateBranch) -> Result<Option<String>> {
        let url = match branch {
            UpdateBranch::Stable => {
                format!(
                    "https://api.github.com/repos/{}/{}/releases/latest",
                    self.repo_owner, self.repo_name
                )
            }
            UpdateBranch::Beta | UpdateBranch::Daily => {
                format!(
                    "https://api.github.com/repos/{}/{}/releases",
                    self.repo_owner, self.repo_name
                )
            }
        };

        let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(30))?;

        let response = client.get(&url).send().await?;

        if response.status() == 404 {
            return Ok(None);
        }

        let response = response.error_for_status()?;

        let json: serde_json::Value = response.json().await?;
        parse_latest_version(branch, &json)
    }

    pub async fn perform_update(&self) -> Result<()> {
        let branch = self.get_branch()?;

        self.output.progress(&crate::common::i18n::text_with(
            "domain.update.checking.branch",
            &[("branch", branch.as_str())],
        ));

        let latest_version = self.fetch_latest_version(branch).await?;

        match latest_version {
            Some(version) if version != self.current_version => {
                self.output.progress(&crate::common::i18n::text_with(
                    "domain.update.downloading.version",
                    &[("version", &version)],
                ));
                self.download_and_install(&version, branch).await?;
            }
            Some(_) => {
                self.output.success(&crate::common::i18n::text_with(
                    "domain.update.already.current",
                    &[("version", &self.current_version)],
                ));
            }
            None => {
                self.output.info(&crate::common::i18n::text(
                    "domain.update.no.updates.available",
                ));
            }
        }

        Ok(())
    }

    async fn download_and_install(&self, version: &str, branch: UpdateBranch) -> Result<()> {
        let tag = match branch {
            UpdateBranch::Stable => format!("v{}", version),
            _ => version.to_string(),
        };
        let binary_name = release_asset_name(
            &self.repo_name,
            std::env::consts::OS,
            std::env::consts::ARCH,
        )?;

        let download_url = format!(
            "https://github.com/{}/{}/releases/download/{}/{}",
            self.repo_owner, self.repo_name, tag, binary_name
        );
        let checksum_url = format!(
            "https://github.com/{}/{}/releases/download/{}/sha256.txt",
            self.repo_owner, self.repo_name, tag
        );

        let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(300))?;

        let expected_sha256 = fetch_asset_sha256(&client, &checksum_url, &binary_name).await?;
        let response = client.get(&download_url).send().await?.error_for_status()?;
        let total_size = response.content_length().unwrap_or(0);

        let current_exe = std::env::current_exe()?;
        let current_exe_parent = current_exe
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let staged_executable = create_update_stage(current_exe_parent)?;
        let mut staged_file = tokio::fs::File::from_std(staged_executable.reopen()?);
        let mut hasher = Sha256::new();
        let progress_manager = self.output.progress_manager();
        let show_progress_bar = self.output.progress_bar_enabled();
        let progress = show_progress_bar
            .then(|| progress_manager.create_download_bar(total_size, &binary_name));
        let started = std::time::Instant::now();
        let mut last_progress = started;
        let mut downloaded = 0_u64;
        if !show_progress_bar {
            self.output.progress(&crate::common::i18n::text_with(
                "domain.update.downloading.binary",
                &[("binary", &binary_name)],
            ));
        }

        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) => {
                    if let Some(progress) = &progress {
                        progress_manager.finish_with_error(
                            progress,
                            &crate::common::i18n::text("domain.update.download.failed"),
                        );
                    }
                    return Err(error)
                        .context(crate::common::i18n::text("domain.update.read.failed"));
                }
            };
            hasher.update(&chunk);
            if let Err(error) = staged_file.write_all(&chunk).await {
                if let Some(progress) = &progress {
                    progress_manager.finish_with_error(
                        progress,
                        &crate::common::i18n::text("domain.update.download.failed"),
                    );
                }
                return Err(error).context(crate::common::i18n::text("domain.update.write.failed"));
            }
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if let Some(progress) = &progress {
                progress_manager.update_download_bar(
                    progress,
                    &binary_name,
                    downloaded,
                    total_size,
                    downloaded,
                    started,
                );
            } else if last_progress.elapsed() >= std::time::Duration::from_secs(1)
                || (total_size > 0 && downloaded >= total_size)
            {
                self.output.progress(&ProgressManager::download_message(
                    &binary_name,
                    downloaded,
                    total_size,
                    downloaded,
                    started,
                ));
                last_progress = std::time::Instant::now();
            }
        }
        if let Err(error) = staged_file.flush().await {
            if let Some(progress) = &progress {
                progress_manager.finish_with_error(
                    progress,
                    &crate::common::i18n::text("domain.update.download.failed"),
                );
            }
            return Err(error).context(crate::common::i18n::text("domain.update.flush.failed"));
        }
        if let Err(error) = staged_file.sync_all().await {
            if let Some(progress) = &progress {
                progress_manager.finish_with_error(
                    progress,
                    &crate::common::i18n::text("domain.update.download.failed"),
                );
            }
            return Err(error).context(crate::common::i18n::text("domain.update.sync.failed"));
        }
        drop(staged_file);
        if let Err(error) = verify_sha256(
            &binary_name,
            &format!("{:x}", hasher.finalize()),
            &expected_sha256,
        ) {
            if let Some(progress) = &progress {
                progress_manager.finish_with_error(
                    progress,
                    &crate::common::i18n::text("domain.update.verification.failed"),
                );
            }
            return Err(error);
        }
        if let Some(progress) = &progress {
            progress_manager.finish_with_message(
                progress,
                &crate::common::i18n::text("domain.update.download.verified"),
            );
        } else {
            self.output.success(&crate::common::i18n::text(
                "domain.update.update.downloaded.and.verified",
            ));
        }

        self.output.progress(&crate::common::i18n::text(
            "domain.update.creating.update.backup",
        ));
        let backup_path = backup_path(&current_exe, &self.current_version)?;
        create_update_backup(&current_exe, current_exe_parent, &backup_path)?;

        self.output.progress(&crate::common::i18n::text(
            "domain.update.installing.new.version",
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&current_exe)?.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(staged_executable.path(), perms)?;
        }

        staged_executable
            .persist(&current_exe)
            .map_err(|error| error.error)
            .context(crate::common::i18n::text("domain.update.install.failed"))?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.update.complete",
            &[("version", version)],
        ));
        self.output.info(&crate::common::i18n::text(
            "domain.update.restart.pkmgr.to.use.the.new.version",
        ));

        Ok(())
    }
}

fn release_asset_name(project_name: &str, os: &str, arch: &str) -> Result<String> {
    let platform = match os {
        "linux" => "linux",
        "windows" => "windows",
        "macos" => "darwin",
        "freebsd" => "freebsd",
        _ => anyhow::bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.update.self.updates.unavailable.os",
                &[("os", os)]
            )
        ),
    };
    let architecture = match (platform, arch) {
        ("linux" | "windows" | "darwin", "x86_64") => "amd64",
        ("linux" | "windows" | "darwin", "aarch64") => "arm64",
        ("freebsd", "x86_64") => "amd64",
        _ => anyhow::bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.update.self.updates.unavailable.architecture",
                &[("architecture", arch)]
            )
        ),
    };
    let extension = if platform == "windows" { ".exe" } else { "" };
    Ok(format!(
        "{project_name}-{platform}-{architecture}{extension}"
    ))
}

async fn fetch_asset_sha256(
    client: &SafeHttpClient,
    manifest_url: &str,
    asset_name: &str,
) -> Result<String> {
    const MAX_MANIFEST_BYTES: usize = 64 * 1024;

    let response = client
        .get(manifest_url)
        .send()
        .await?
        .error_for_status()
        .context(crate::common::i18n::text(
            "domain.update.failed.to.download.release.checksum.manifest",
        ))?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_MANIFEST_BYTES as u64)
    {
        anyhow::bail!(
            "{}",
            crate::common::i18n::text(
                "domain.update.release.checksum.manifest.exceeds.the.size.limit"
            )
        );
    }

    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context(crate::common::i18n::text(
            "domain.update.failed.to.read.release.checksum.manifest",
        ))?;
        if bytes.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            anyhow::bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.update.release.checksum.manifest.exceeds.the.size.limit"
                )
            );
        }
        bytes.extend_from_slice(&chunk);
    }
    let manifest = std::str::from_utf8(&bytes).context(crate::common::i18n::text(
        "domain.update.checksum.manifest.is.not.utf.8",
    ))?;
    parse_asset_sha256(manifest, asset_name)
}

fn parse_asset_sha256(manifest: &str, asset_name: &str) -> Result<String> {
    let mut matching = None;
    for line in manifest.lines() {
        let Some((hash, name)) = line.split_once("  ") else {
            continue;
        };
        if name != asset_name {
            continue;
        }
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            anyhow::bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.update.invalid.checksum.entry",
                    &[("asset", asset_name)]
                )
            );
        }
        if matching.is_some() {
            anyhow::bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.update.duplicate.checksum.entry",
                    &[("asset", asset_name)]
                )
            );
        }
        matching = Some(hash.to_ascii_lowercase());
    }
    matching.with_context(|| {
        crate::common::i18n::text_with(
            "domain.update.checksum.entry.missing",
            &[("asset", asset_name)],
        )
    })
}

fn verify_sha256(asset_name: &str, actual: &str, expected: &str) -> Result<()> {
    if !actual.eq_ignore_ascii_case(expected) {
        anyhow::bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.update.checksum.mismatch",
                &[("asset", asset_name)]
            )
        );
    }
    Ok(())
}

fn create_update_stage(parent: &Path) -> Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".pkmgr-update-")
        .tempfile_in(parent)
        .context(crate::common::i18n::text(
            "domain.update.failed.to.create.update.staging.file",
        ))
}

fn backup_path(current_exe: &Path, version: &str) -> Result<PathBuf> {
    let file_name = current_exe
        .file_name()
        .context(crate::common::i18n::text(
            "domain.update.current.executable.path.has.no.file.name",
        ))?
        .to_string_lossy();
    let parent = current_exe
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(parent.join(format!(".{file_name}-{version}.bak")))
}

fn create_update_backup(current_exe: &Path, parent: &Path, backup_path: &Path) -> Result<()> {
    if backup_path.exists() {
        let metadata = fs::metadata(backup_path).with_context(|| {
            crate::common::i18n::text_with(
                "domain.update.inspect_backup_failed",
                &[("path", &backup_path.display().to_string())],
            )
        })?;
        if metadata.is_file() && metadata.len() > 0 {
            return Ok(());
        }
        anyhow::bail!(
            "{}",
            crate::common::i18n::text_with(
                "domain.update.invalid_backup",
                &[("path", &backup_path.display().to_string())]
            )
        );
    }

    let mut staged_backup = create_update_stage(parent)?;
    let mut source = fs::File::open(current_exe).context(crate::common::i18n::text(
        "domain.update.failed.to.open.current.executable",
    ))?;
    std::io::copy(&mut source, &mut staged_backup).context(crate::common::i18n::text(
        "domain.update.failed.to.copy.current.executable.into.backup",
    ))?;
    staged_backup
        .as_file()
        .sync_all()
        .context(crate::common::i18n::text(
            "domain.update.failed.to.sync.update.backup",
        ))?;
    staged_backup
        .persist(backup_path)
        .map_err(|error| error.error)
        .with_context(|| {
            crate::common::i18n::text_with(
                "domain.update.install_backup_failed",
                &[("path", &backup_path.display().to_string())],
            )
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager(config_path: PathBuf) -> UpdateManager {
        UpdateManager {
            config_path,
            current_version: "1.0.0".to_string(),
            repo_owner: "example".to_string(),
            repo_name: "pkmgr".to_string(),
            output: Output::new("never".into(), false),
        }
    }

    #[test]
    fn update_branch_config_uses_the_stable_application_config_directory() {
        let expected = crate::core::config::Config::get_config_dir()
            .expect("stable config directory")
            .join("update.toml");
        let manager = UpdateManager::new("1.0.0".to_owned(), Output::new("never".into(), false))
            .expect("update manager");

        assert_eq!(manager.config_path, expected);
    }

    #[test]
    fn update_branches_parse_case_insensitively_and_reject_unknown_values() {
        for (value, branch, canonical) in [
            ("stable", UpdateBranch::Stable, "stable"),
            ("BETA", UpdateBranch::Beta, "beta"),
            ("Daily", UpdateBranch::Daily, "daily"),
        ] {
            assert_eq!(UpdateBranch::parse(value).expect("valid branch"), branch);
            assert_eq!(branch.as_str(), canonical);
        }
        assert!(UpdateBranch::parse("nightly").is_err());
    }

    #[test]
    fn update_branch_storage_defaults_saves_and_reports_malformed_config() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("update.toml");
        let manager = manager(path.clone());
        assert_eq!(
            manager.get_branch().expect("default branch"),
            UpdateBranch::Stable
        );
        manager
            .set_branch(UpdateBranch::Beta)
            .expect("save beta branch");
        assert_eq!(
            manager.get_branch().expect("read branch"),
            UpdateBranch::Beta
        );
        fs::write(&path, "branch = [").expect("write malformed config");
        assert!(manager.get_branch().is_err());
    }

    #[test]
    fn release_metadata_parser_selects_each_branch_and_handles_invalid_shapes() {
        let stable = serde_json::json!({"tag_name":"v2.3.4"});
        assert_eq!(
            parse_latest_version(UpdateBranch::Stable, &stable).unwrap(),
            Some("2.3.4".to_string())
        );
        assert!(parse_latest_version(UpdateBranch::Stable, &serde_json::json!({})).is_err());

        let releases = serde_json::json!([
            {"prerelease":false,"tag_name":"v3.0.0"},
            {"prerelease":true,"tag_name":"v2.4.0-beta.1"},
            {"prerelease":true,"tag_name":"20261213"}
        ]);
        assert_eq!(
            parse_latest_version(UpdateBranch::Beta, &releases).unwrap(),
            Some("2.4.0-beta.1".to_string())
        );
        assert_eq!(
            parse_latest_version(UpdateBranch::Daily, &releases).unwrap(),
            Some("20261213".to_string())
        );
        assert_eq!(
            parse_latest_version(UpdateBranch::Beta, &serde_json::json!([])).unwrap(),
            None
        );
        assert!(parse_latest_version(UpdateBranch::Beta, &stable).is_err());
        assert_eq!(
            parse_latest_version(
                UpdateBranch::Daily,
                &serde_json::json!([
                    {"prerelease":true,"tag_name":"v20261213"},
                    {"prerelease":true,"tag_name":"2026-12-13"}
                ])
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn dropping_an_incomplete_update_stage_removes_it() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let staged = create_update_stage(temp.path()).expect("create update stage");
        let staged_path = staged.path().to_path_buf();
        assert!(staged_path.exists());

        drop(staged);

        assert!(!staged_path.exists());
    }

    #[test]
    fn update_backup_path_includes_current_version_and_stays_next_to_binary() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let executable = temp.path().join("pkmgr");

        let backup = backup_path(&executable, "1.2.3").expect("backup path");

        assert_eq!(backup, temp.path().join(".pkmgr-1.2.3.bak"));
    }

    #[test]
    fn release_asset_names_match_the_published_platform_matrix() {
        for (os, arch, expected) in [
            ("linux", "x86_64", "pkmgr-linux-amd64"),
            ("linux", "aarch64", "pkmgr-linux-arm64"),
            ("windows", "x86_64", "pkmgr-windows-amd64.exe"),
            ("windows", "aarch64", "pkmgr-windows-arm64.exe"),
            ("macos", "x86_64", "pkmgr-darwin-amd64"),
            ("macos", "aarch64", "pkmgr-darwin-arm64"),
            ("freebsd", "x86_64", "pkmgr-freebsd-amd64"),
        ] {
            assert_eq!(
                release_asset_name("pkmgr", os, arch).expect("supported artifact"),
                expected
            );
        }
    }

    #[test]
    fn release_asset_names_reject_unpublished_targets() {
        assert!(release_asset_name("pkmgr", "freebsd", "aarch64").is_err());
        assert!(release_asset_name("pkmgr", "linux", "x86").is_err());
    }

    #[test]
    fn checksum_parser_selects_only_the_exact_asset_name() {
        let checksum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let manifest =
            format!("{checksum}  pkmgr-linux-amd64-extra\n{checksum}  pkmgr-linux-amd64\n");

        assert_eq!(
            parse_asset_sha256(&manifest, "pkmgr-linux-amd64").expect("exact asset checksum"),
            checksum
        );
    }

    #[test]
    fn checksum_parser_rejects_missing_malformed_and_duplicate_entries() {
        assert!(parse_asset_sha256("", "pkmgr-linux-amd64").is_err());
        assert!(
            parse_asset_sha256("not-a-hash  pkmgr-linux-amd64\n", "pkmgr-linux-amd64").is_err()
        );
        let checksum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let duplicate = format!("{checksum}  pkmgr-linux-amd64\n{checksum}  pkmgr-linux-amd64\n");
        assert!(parse_asset_sha256(&duplicate, "pkmgr-linux-amd64").is_err());
    }

    #[test]
    fn downloaded_asset_checksum_mismatch_is_rejected() {
        let actual = format!("{:x}", Sha256::digest(b"downloaded executable"));
        let expected = "0000000000000000000000000000000000000000000000000000000000000000";

        assert!(verify_sha256("pkmgr-linux-amd64", &actual, expected).is_err());
    }
}
