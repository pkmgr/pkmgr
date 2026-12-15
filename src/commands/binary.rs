use crate::binary::{
    ChecksumKind, Release, ReleaseAsset, ReleaseClient, Repository, SearchSource, asset_checksum,
    asset_is_archive, choose_release, parse_checksum_manifest, safe_binary_name,
    safe_version_component, select_asset,
};
use crate::commands::Cli;
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::ui::output::Output;
use crate::utils::archive::Extractor;
use crate::utils::download::Downloader;
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use sha2::{Digest, Sha256, Sha512};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand, Clone)]
pub enum BinaryCommands {
    /// Search public release repositories
    Search {
        query: String,
        #[arg(long, value_name = "SOURCE")]
        source: Option<String>,
    },
    /// Install a release from a repository URL or owner/repository
    Install { repo: String },
    /// List installed binaries
    List,
    /// Update one or all installed binaries
    Update { name: Option<String> },
    /// Remove an installed binary
    Remove { name: String },
    /// Show release information for a repository
    Info { repo: String },
}

pub async fn execute(
    cmd: BinaryCommands,
    _cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    match cmd {
        BinaryCommands::Search { query, source } => {
            search_binaries(query, source.as_deref(), config, output).await
        }
        BinaryCommands::Install { repo } => install_binary(&repo, config, output, None).await,
        BinaryCommands::List => list_binaries(config, output).await,
        BinaryCommands::Update { name } => update_binaries(name.as_deref(), config, output).await,
        BinaryCommands::Remove { name } => remove_binary(&name, config, output).await,
        BinaryCommands::Info { repo } => show_binary_info(&repo, config, output).await,
    }
}

async fn search_binaries(
    query: String,
    source: Option<&str>,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let client = ReleaseClient::new()?;
    let source = select_search_source(source, config.binary_sources.prefer_github)?;
    let results = client.search(&query, &source).await?;
    if results.is_empty() {
        output.info("No matching repositories found.");
        return Ok(());
    }
    let rows = results
        .iter()
        .map(|result| {
            vec![
                result.repository.clone(),
                result.provider.clone(),
                output.format_count(result.stars),
                result.description.clone(),
                result.url.clone(),
            ]
        })
        .collect::<Vec<_>>();
    output.print_table(
        &["Repository", "Provider", "Stars", "Description", "URL"],
        &rows,
    );
    Ok(())
}

fn select_search_source(source: Option<&str>, prefer_github: bool) -> Result<SearchSource> {
    match source {
        Some(source) => SearchSource::parse(Some(source)),
        None if prefer_github => Ok(SearchSource::GitHub),
        None => Ok(SearchSource::AllPublic),
    }
}

async fn show_binary_info(repo: &str, config: &Config, output: &Output) -> Result<()> {
    let (repository, version) = parse_repository_version(repo)?;
    let client = ReleaseClient::new()?;
    let releases = client.releases(&repository).await?;
    let release = choose_release(
        &releases,
        version.as_deref(),
        config.binary_sources.include_prerelease,
    )
    .context("No matching published release was found")?;
    output.print_header("Release information");
    output.info(&format!("Repository: {}", repository.web_url()));
    output.info(&format!("Provider: {}", repository.provider.name()));
    output.info(&format!("Release: {} ({})", release.name, release.tag));
    output.info(&format!("Prerelease: {}", release.prerelease));
    let rows = release
        .assets
        .iter()
        .map(|asset| {
            vec![
                asset.name.clone(),
                output.format_size(asset.size),
                asset.url.clone(),
            ]
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        output.info("This release has no downloadable assets.");
    } else {
        output.print_table(&["Asset", "Size", "URL"], &rows);
    }
    Ok(())
}

async fn install_binary(
    repo_input: &str,
    config: &Config,
    output: &Output,
    forced_version: Option<&str>,
) -> Result<()> {
    let (repository, version) = parse_repository_version(repo_input)?;
    let version = forced_version.or(version.as_deref());
    let releases_client = ReleaseClient::new()?;
    let releases = output
        .with_spinner(
            &format!("Fetching releases from {}", repository.web_url()),
            releases_client.releases(&repository),
        )
        .await?;
    let release = choose_release(&releases, version, config.binary_sources.include_prerelease)
        .context("No matching published release was found")?;
    let platform = PlatformInfo::detect();
    let os = platform_os(&platform);
    let arch = platform_arch(&platform);
    let asset = select_asset(&release.assets, os, arch)
        .context(format!("No release asset matches {os}/{arch}"))?;
    let name = safe_binary_name(repository.path.rsplit('/').next().unwrap_or("binary"))?;
    install_release(&repository, release, asset, &name, config, output).await
}

async fn install_release(
    repository: &Repository,
    release: &Release,
    asset: &ReleaseAsset,
    name: &str,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let install_root = config.get_install_dir()?.join("bin");
    let install_path = install_root.join(launcher_name(name, asset_is_archive(&asset.name)));
    let data_root = config.get_data_dir()?.join("binaries");
    let staging_dir = data_root.join("staging");
    tokio::fs::create_dir_all(&install_root).await?;
    tokio::fs::create_dir_all(&staging_dir).await?;
    let release_component = safe_version_component(&release.tag)?;
    let archive_suffix = [".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar", ".zip"]
        .into_iter()
        .find(|suffix| asset.name.to_ascii_lowercase().ends_with(suffix))
        .unwrap_or("");
    let archive_path =
        staging_dir.join(format!("{name}-{release_component}-asset{archive_suffix}"));
    let published_checksum = asset_checksum(release, asset);
    let signature_published = release.assets.iter().any(|item| {
        let lower = item.name.to_ascii_lowercase();
        lower.ends_with(".sig") || lower.ends_with(".asc") || lower.ends_with(".minisig")
    });
    if published_checksum.is_none() && signature_published {
        bail!(
            "A signature is published, but no trusted verification key is configured; refusing installation without a verifiable checksum"
        );
    }
    let downloader = Downloader::new(output.clone())?;
    output.download_start(&asset.name, Some(asset.size));
    downloader.download_file(&asset.url, &archive_path).await?;

    if let Some((kind, value)) = published_checksum {
        let expected = if value.len()
            == match kind {
                ChecksumKind::Sha256 => 64,
                ChecksumKind::Sha512 => 128,
            }
            && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            value
        } else {
            let checksum_file = staging_dir.join(format!("{name}-checksum"));
            Downloader::new(output.clone())?
                .download_file(&value, &checksum_file)
                .await?;
            let text = tokio::fs::read_to_string(&checksum_file).await?;
            let _ = tokio::fs::remove_file(&checksum_file).await;
            parse_checksum_manifest(&text, &asset.name, kind)
                .context("Published checksum manifest does not contain the selected asset")?
        };
        verify_checksum(&archive_path, kind, &expected).await?;
    } else {
        output.warn("No published checksum or signature was available for this asset.");
    }

    let install_entry = tokio::fs::symlink_metadata(&install_path).await.ok();
    if install_entry.is_some() && !is_tracked(name, config).await? {
        bail!(
            "Refusing to replace untracked path {}",
            install_path.display()
        );
    }
    if install_entry
        .as_ref()
        .is_some_and(|metadata| !metadata.is_file())
    {
        bail!(
            "Refusing to replace a non-regular installed path {}",
            install_path.display()
        );
    }
    let old_launcher = if install_entry.is_some() {
        Some(
            tokio::fs::read(&install_path)
                .await
                .context("Could not preserve the existing managed launcher")?,
        )
    } else {
        None
    };
    let mut installed_paths = Vec::new();
    if asset_is_archive(&asset.name) {
        let bundle_component = format!("{}-{}", release_component, uuid::Uuid::new_v4().simple());
        let bundle_path = data_root
            .join("installed")
            .join(name)
            .join(&bundle_component);
        let extraction = tempfile::tempdir_in(&staging_dir)
            .context("Could not create archive staging directory")?;
        Extractor::new()
            .extract(&archive_path, extraction.path())
            .await
            .with_context(|| format!("Could not extract release archive {}", asset.name))?;
        let files = archive_files(extraction.path())?;
        let executable = find_archive_executable(&files, name)?;
        let managed_root_path = data_root.join("installed");
        tokio::fs::create_dir_all(&managed_root_path).await?;
        let managed_root = managed_root_path.canonicalize()?;
        let tool_root = managed_root_path.join(name);
        tokio::fs::create_dir_all(&tool_root).await?;
        if !tool_root.canonicalize()?.starts_with(&managed_root) {
            bail!("Managed tool path resolves outside the binary data directory");
        }
        if tokio::fs::symlink_metadata(&bundle_path).await.is_ok() {
            bail!("Generated managed release path already exists; refusing to overwrite it");
        }
        let staged_bundle = tempfile::tempdir_in(&tool_root)
            .context("Could not create staged managed release directory")?;
        for (source, relative) in &files {
            let destination = staged_bundle.path().join(relative);
            if let Some(parent) = destination.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::copy(source, &destination)
                .await
                .with_context(|| {
                    format!("Could not install archive file {}", relative.display())
                })?;
            set_executable_if_needed(&destination, source).await?;
        }
        tokio::fs::rename(staged_bundle.path(), &bundle_path)
            .await
            .context("Could not atomically install the complete release bundle")?;
        for (_, relative) in &files {
            installed_paths.push(bundle_path.join(relative));
        }
        let binary_relative = executable.strip_prefix(extraction.path())?;
        if let Err(error) = write_launcher(&install_path, &bundle_path, binary_relative) {
            if let Some(contents) = old_launcher.as_deref() {
                restore_launcher(&install_path, contents)?;
            } else if tokio::fs::try_exists(&install_path).await? {
                tokio::fs::remove_file(&install_path).await?;
            }
            for path in &installed_paths {
                let _ = tokio::fs::remove_file(path).await;
            }
            return Err(error);
        }
        installed_paths.push(install_path.clone());
    } else {
        let stage_binary = staging_dir.join(format!("{name}-{release_component}.stage"));
        tokio::fs::copy(&archive_path, &stage_binary).await?;
        set_executable(&stage_binary).await?;
        if tokio::fs::rename(&stage_binary, &install_path)
            .await
            .is_err()
        {
            tokio::fs::copy(&stage_binary, &install_path).await?;
            tokio::fs::remove_file(&stage_binary).await?;
        }
        installed_paths.push(install_path.clone());
    }
    if let Err(error) = save_binary_info(
        name,
        repository,
        release,
        asset,
        &install_path,
        &installed_paths,
        config,
    )
    .await
    {
        if asset_is_archive(&asset.name) {
            match old_launcher {
                Some(contents) => restore_launcher(&install_path, &contents)?,
                None => {
                    if tokio::fs::try_exists(&install_path).await? {
                        tokio::fs::remove_file(&install_path).await?;
                    }
                }
            }
            for path in installed_paths.iter().filter(|path| *path != &install_path) {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
        return Err(error);
    }
    let _ = tokio::fs::remove_file(&archive_path).await;
    output.success(&format!("Installed {name} {}", release.tag));
    output.info(&format!("Installed to: {}", install_path.display()));
    Ok(())
}

async fn verify_checksum(path: &Path, kind: ChecksumKind, expected: &str) -> Result<()> {
    let bytes = tokio::fs::read(path)
        .await
        .context("Could not read downloaded asset")?;
    let actual = match kind {
        ChecksumKind::Sha256 => format!("{:x}", Sha256::digest(&bytes)),
        ChecksumKind::Sha512 => format!("{:x}", Sha512::digest(&bytes)),
    };
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("Published checksum verification failed for downloaded asset");
    }
    Ok(())
}

fn archive_files(root: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let canonical_root = root.canonicalize()?;
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if entry.path() == root || entry.file_type().is_dir() {
            continue;
        }
        if entry.file_type().is_symlink() {
            bail!("Release archive contains a symbolic link; refusing unsafe extraction");
        }
        if !entry.file_type().is_file() {
            bail!("Release archive contains a special file");
        }
        let canonical = entry.path().canonicalize()?;
        if !canonical.starts_with(&canonical_root) {
            bail!("Release archive path escapes its staging directory");
        }
        files.push((
            entry.path().to_path_buf(),
            entry.path().strip_prefix(root)?.to_path_buf(),
        ));
    }
    files.sort_by(|left, right| left.1.cmp(&right.1));
    if files.is_empty() {
        bail!("Release archive contains no regular files");
    }
    Ok(files)
}

fn find_archive_executable(files: &[(PathBuf, PathBuf)], name: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    let executable_name = format!("{name}.exe");
    #[cfg(not(windows))]
    let executable_name = name.to_owned();
    if let Some((path, _)) = files.iter().find(|(_, relative)| {
        relative.file_name().and_then(|part| part.to_str()) == Some(executable_name.as_str())
    }) {
        return Ok(path.clone());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let candidates = files
            .iter()
            .filter(|(path, _)| {
                std::fs::metadata(path)
                    .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
            })
            .collect::<Vec<_>>();
        if candidates.len() == 1 {
            return Ok(candidates[0].0.clone());
        }
    }
    bail!("Release archive does not contain an unambiguous executable named {name}")
}

async fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = tokio::fs::metadata(path).await?.permissions();
        permissions.set_mode(0o755);
        tokio::fs::set_permissions(path, permissions).await?;
    }
    Ok(())
}

async fn set_executable_if_needed(path: &Path, source: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(source)?.permissions().mode() & 0o111 != 0 {
            set_executable(path).await?;
        }
    }
    Ok(())
}

fn launcher_name(name: &str, _archive: bool) -> String {
    #[cfg(windows)]
    {
        if _archive {
            format!("{name}.cmd")
        } else {
            format!("{name}.exe")
        }
    }
    #[cfg(not(windows))]
    {
        name.to_owned()
    }
}

fn write_launcher(path: &Path, bundle: &Path, executable: &Path) -> Result<()> {
    let parent = path.parent().context("Launcher path has no parent")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        let bundle = shell_quote(&bundle.to_string_lossy());
        let executable = shell_quote(&executable.to_string_lossy());
        write!(
            staged,
            "#!/bin/sh\ncd {bundle} || exit 1\nexec {executable} \"$@\"\n"
        )?;
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(windows)]
    {
        let bundle = bundle
            .to_string_lossy()
            .replace('/', "\\")
            .replace('%', "%%");
        let executable = executable.to_string_lossy().replace('/', "\\");
        write!(
            staged,
            "@echo off\r\npushd \"{bundle}\" || exit /b 1\r\n\"%CD%\\{executable}\" %*\r\nset result=%ERRORLEVEL%\r\npopd\r\nexit /b %result%\r\n"
        )?;
    }
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn restore_launcher(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path.parent().context("Launcher path has no parent")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

async fn managed_path_is_safe(path: &Path, name: &str, config: &Config) -> Result<bool> {
    let binary_root = config.get_install_dir()?.join("bin");
    let binary_data_root = config.get_data_dir()?.join("binaries");
    let installed_root = binary_data_root.join("installed");
    let tool_root = installed_root.join(name);
    let exists = match tokio::fs::symlink_metadata(path).await {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    if path.starts_with(&binary_root) {
        let (Ok(root), Ok(canonical_parent)) = (binary_root.canonicalize(), parent.canonicalize())
        else {
            return Ok(!exists);
        };
        return Ok(canonical_parent.starts_with(&root));
    }
    if path.starts_with(&tool_root) {
        let (Ok(data_root), Ok(installed), Ok(tool), Ok(canonical_parent)) = (
            binary_data_root.canonicalize(),
            installed_root.canonicalize(),
            tool_root.canonicalize(),
            parent.canonicalize(),
        ) else {
            return Ok(!exists);
        };
        return Ok(installed.starts_with(&data_root)
            && tool.starts_with(&installed)
            && canonical_parent.starts_with(&tool));
    }
    Ok(false)
}

async fn list_binaries(config: &Config, output: &Output) -> Result<()> {
    let entries = read_installed(config).await?;
    if entries.is_empty() {
        output.info("No binaries installed yet.");
        return Ok(());
    }
    let rows = entries
        .iter()
        .map(|(name, info)| {
            vec![
                name.clone(),
                info["version"].as_str().unwrap_or("unknown").to_owned(),
                info["repository"].as_str().unwrap_or("unknown").to_owned(),
                render_installed_date(info["installed_date"].as_str(), output.format),
            ]
        })
        .collect::<Vec<_>>();
    output.print_table(&["Binary", "Version", "Repository", "Installed"], &rows);
    Ok(())
}

fn render_installed_date(value: Option<&str>, format: crate::ui::output::OutputFormat) -> String {
    let Some(value) = value else {
        return "unknown".to_owned();
    };
    if format != crate::ui::output::OutputFormat::Table {
        return value.to_owned();
    }
    value
        .parse::<jiff::Timestamp>()
        .map(|timestamp| crate::format::datetime(&timestamp))
        .unwrap_or_else(|_| "Unknown".to_owned())
}

async fn update_binaries(name: Option<&str>, config: &Config, output: &Output) -> Result<()> {
    let entries = read_installed(config).await?;
    let selected = entries
        .into_iter()
        .filter(|(entry_name, _)| name.is_none_or(|wanted| wanted == entry_name))
        .collect::<Vec<_>>();
    if selected.is_empty() {
        if let Some(name) = name {
            bail!("Binary {name} is not tracked as installed");
        }
        output.info("No tracked binaries are installed.");
        return Ok(());
    }
    for (binary_name, info) in selected {
        let repository_text = info["repository"]
            .as_str()
            .context("Tracked binary has no repository")?;
        let (repository, _) = parse_repository_version(repository_text)?;
        let releases = ReleaseClient::new()?.releases(&repository).await?;
        let latest = choose_release(&releases, None, config.binary_sources.include_prerelease)
            .context("No published release was found")?;
        let current = info["version"].as_str().unwrap_or("");
        if latest.tag.trim_start_matches('v') == current.trim_start_matches('v') {
            output.info(&format!("{binary_name} is already up to date ({current})."));
            continue;
        }
        install_release_for_update(&repository, latest, &binary_name, config, output).await?;
    }
    Ok(())
}

async fn install_release_for_update(
    repository: &Repository,
    release: &Release,
    name: &str,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let platform = PlatformInfo::detect();
    let os = platform_os(&platform);
    let arch = platform_arch(&platform);
    let asset =
        select_asset(&release.assets, os, arch).context("No compatible update asset found")?;
    install_release(repository, release, asset, name, config, output).await
}

async fn remove_binary(name: &str, config: &Config, output: &Output) -> Result<()> {
    let name = safe_binary_name(name)?;
    let mut entries = read_installed(config).await?;
    let Some(info) = entries.remove(&name) else {
        bail!("Binary {name} is not tracked; refusing to remove an untracked path");
    };
    let mut paths = info
        .get("installed_paths")
        .and_then(toml::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(toml::Value::as_str)
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if paths.is_empty() {
        paths.push(
            info.get("installed_path")
                .and_then(toml::Value::as_str)
                .map(PathBuf::from)
                .unwrap_or(config.get_install_dir()?.join("bin").join(&name)),
        );
    }
    for path in &paths {
        if !managed_path_is_safe(path, &name, config).await? {
            bail!("Tracked path for {name} is outside its managed install directories");
        }
    }
    for path in paths {
        match tokio::fs::symlink_metadata(&path).await {
            Ok(_) => tokio::fs::remove_file(&path)
                .await
                .context("Could not remove tracked binary file")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    save_installed(config, |table| {
        table.remove(&name);
        Ok(())
    })
    .await?;
    output.success(&format!("Removed {name}"));
    Ok(())
}

type InstalledTable = toml::map::Map<String, toml::Value>;

async fn read_installed(config: &Config) -> Result<InstalledTable> {
    let file = config
        .get_data_dir()?
        .join("binaries")
        .join("installed.toml");
    if !tokio::fs::try_exists(&file).await? {
        return Ok(InstalledTable::new());
    }
    let value: toml::Value = toml::from_str(&tokio::fs::read_to_string(file).await?)?;
    value
        .as_table()
        .cloned()
        .context("Installed binary state must be a TOML table")
}

async fn is_tracked(name: &str, config: &Config) -> Result<bool> {
    Ok(read_installed(config).await?.contains_key(name))
}

async fn save_binary_info(
    name: &str,
    repository: &Repository,
    release: &Release,
    asset: &ReleaseAsset,
    path: &Path,
    paths: &[PathBuf],
    config: &Config,
) -> Result<()> {
    let previous = read_installed(config).await?.get(name).cloned();
    save_installed(config, |table| {
        let mut info = toml::map::Map::new();
        info.insert(
            "repository".into(),
            toml::Value::String(repository.web_url()),
        );
        info.insert(
            "provider".into(),
            toml::Value::String(repository.provider.name().to_owned()),
        );
        info.insert("version".into(), toml::Value::String(release.tag.clone()));
        info.insert("asset".into(), toml::Value::String(asset.name.clone()));
        info.insert(
            "download_url".into(),
            toml::Value::String(asset.url.clone()),
        );
        info.insert(
            "installed_path".into(),
            toml::Value::String(path.to_string_lossy().into_owned()),
        );
        info.insert(
            "installed_paths".into(),
            toml::Value::Array(
                paths
                    .iter()
                    .map(|path| toml::Value::String(path.to_string_lossy().into_owned()))
                    .collect(),
            ),
        );
        info.insert(
            "installed_date".into(),
            toml::Value::String(jiff::Timestamp::now().to_string()),
        );
        table.insert(name.to_owned(), toml::Value::Table(info));
        Ok(())
    })
    .await?;
    if let Some(previous) = previous {
        let old_paths = previous
            .get("installed_paths")
            .and_then(toml::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .map(PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                previous
                    .get("installed_path")
                    .and_then(toml::Value::as_str)
                    .map(PathBuf::from)
                    .into_iter()
                    .collect()
            });
        for old_path in old_paths {
            if paths.contains(&old_path) {
                continue;
            }
            if managed_path_is_safe(&old_path, name, config)
                .await
                .unwrap_or(false)
                && tokio::fs::symlink_metadata(&old_path).await.is_ok()
            {
                let _ = tokio::fs::remove_file(&old_path).await;
            }
        }
    }
    Ok(())
}

async fn save_installed(
    config: &Config,
    update: impl FnOnce(&mut InstalledTable) -> Result<()>,
) -> Result<()> {
    let dir = config.get_data_dir()?.join("binaries");
    tokio::fs::create_dir_all(&dir).await?;
    let file = dir.join("installed.toml");
    let mut table = read_installed(config).await?;
    update(&mut table)?;
    let value = toml::Value::Table(table);
    let content = toml::to_string_pretty(&value)?;
    let mut stage = tempfile::NamedTempFile::new_in(&dir)?;
    stage.write_all(content.as_bytes())?;
    stage.as_file().sync_all()?;
    stage
        .persist(&file)
        .map_err(|error| error.error)
        .map(|_| ())
        .context("Could not atomically update binary tracking state")
}

fn parse_repository_version(input: &str) -> Result<(Repository, Option<String>)> {
    if let Some((repo, version)) = input.rsplit_once('@')
        && !repo.contains('@')
        && !version.is_empty()
    {
        return Ok((Repository::parse(repo)?, Some(version.to_owned())));
    }
    Ok((Repository::parse(input)?, None))
}

fn platform_os(info: &PlatformInfo) -> &'static str {
    match &info.platform {
        crate::core::platform::Platform::Linux => "linux",
        crate::core::platform::Platform::MacOs => "macos",
        crate::core::platform::Platform::Windows => "windows",
        crate::core::platform::Platform::FreeBsd => "freebsd",
        crate::core::platform::Platform::OpenBsd => "openbsd",
        crate::core::platform::Platform::NetBsd => "netbsd",
    }
}

fn platform_arch(info: &PlatformInfo) -> &'static str {
    match &info.architecture {
        crate::core::platform::Architecture::X86_64 => "x86_64",
        crate::core::platform::Architecture::Aarch64 => "aarch64",
        crate::core::platform::Architecture::Armv7 => "armv7",
        crate::core::platform::Architecture::I686 => "i686",
        crate::core::platform::Architecture::Ppc64le => "ppc64le",
        crate::core::platform::Architecture::S390x => "s390x",
        crate::core::platform::Architecture::Riscv64 => "riscv64",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use tempfile::tempdir;

    fn config(temp: &Path) -> Config {
        let mut config = Config::default();
        config.paths.data_dir = temp.join("data").display().to_string();
        config.paths.install_dir = temp.join("install").display().to_string();
        config
    }

    #[test]
    fn repository_version_suffix_is_parsed_without_changing_repository() {
        let (repository, version) = parse_repository_version("gitlab:group/tool@v2.1").unwrap();
        assert_eq!(repository.path, "group/tool");
        assert_eq!(version.as_deref(), Some("v2.1"));
    }

    #[test]
    fn search_command_accepts_a_configured_gitea_source() {
        let cli = Cli::try_parse_from([
            "pkmgr",
            "binary",
            "search",
            "tool",
            "--source",
            "gitea=https://git.example.org",
        ])
        .expect("search source parses");
        assert!(matches!(
            cli.command,
            Some(crate::commands::Commands::Binary(BinaryCommands::Search {
                query,
                source: Some(source),
            })) if query == "tool" && source == "gitea=https://git.example.org"
        ));
        assert_eq!(
            select_search_source(Some("gitea=https://git.example.org"), true)
                .expect("Gitea source parses"),
            SearchSource::Gitea("https://git.example.org".to_owned())
        );
        assert_eq!(
            select_search_source(None, true).expect("default source"),
            SearchSource::GitHub
        );
        assert_eq!(
            select_search_source(None, false).expect("all sources"),
            SearchSource::AllPublic
        );
    }

    #[test]
    fn installed_dates_are_localized_only_for_pretty_output() {
        let raw = "2026-01-05T14:03:07Z";
        assert_eq!(
            render_installed_date(Some(raw), crate::ui::output::OutputFormat::Plain),
            raw
        );
        let timestamp = raw.parse::<jiff::Timestamp>().expect("timestamp parses");
        assert_eq!(
            render_installed_date(Some(raw), crate::ui::output::OutputFormat::Table),
            crate::format::datetime(&timestamp)
        );
        assert_eq!(
            render_installed_date(Some("legacy date"), crate::ui::output::OutputFormat::Table),
            "Unknown"
        );
    }

    #[tokio::test]
    async fn checksum_verification_accepts_matching_hashes_and_rejects_mismatches() {
        let temp = tempdir().unwrap();
        let path = temp.path().join("asset");
        tokio::fs::write(&path, b"release asset").await.unwrap();
        let sha256 = format!("{:x}", Sha256::digest(b"release asset"));
        let sha512 = format!("{:x}", Sha512::digest(b"release asset"));
        verify_checksum(&path, ChecksumKind::Sha256, &sha256)
            .await
            .unwrap();
        verify_checksum(&path, ChecksumKind::Sha512, &sha512)
            .await
            .unwrap();
        assert!(
            verify_checksum(&path, ChecksumKind::Sha256, &"0".repeat(64))
                .await
                .is_err()
        );
    }

    #[test]
    fn archive_listing_is_sorted_and_rejects_links_and_empty_archives() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("archive");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("z"), b"z").unwrap();
        std::fs::write(root.join("nested/a"), b"a").unwrap();
        let files = archive_files(&root).unwrap();
        assert_eq!(files[0].1, PathBuf::from("nested/a"));
        assert_eq!(files[1].1, PathBuf::from("z"));
        assert_eq!(
            find_archive_executable(&files, "a").unwrap(),
            root.join("nested/a")
        );

        let empty = temp.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(archive_files(&empty).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(root.join("z"), root.join("linked")).unwrap();
            assert!(archive_files(&root).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn archive_executable_fallback_requires_one_executable_candidate() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        std::fs::write(&first, b"one").unwrap();
        std::fs::write(&second, b"two").unwrap();
        std::fs::set_permissions(&first, std::fs::Permissions::from_mode(0o755)).unwrap();
        let entries = vec![
            (first.clone(), PathBuf::from("first")),
            (second.clone(), PathBuf::from("second")),
        ];
        assert_eq!(find_archive_executable(&entries, "tool").unwrap(), first);
        std::fs::set_permissions(&second, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(find_archive_executable(&entries, "tool").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn launcher_quoting_and_atomic_restore_preserve_arguments() {
        let temp = tempdir().unwrap();
        let launcher = temp.path().join("bin/tool");
        let bundle = temp.path().join("bundle's files");
        let executable = bundle.join("tool");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&bundle).unwrap();
        write_launcher(&launcher, &bundle, &executable).unwrap();
        let script = std::fs::read_to_string(&launcher).unwrap();
        assert!(script.contains("bundle'\\''s files"));
        assert!(script.ends_with("\"$@\"\n"));
        restore_launcher(&launcher, b"#!/bin/sh\nexit 0\n").unwrap();
        assert_eq!(std::fs::read(&launcher).unwrap(), b"#!/bin/sh\nexit 0\n");
        assert_eq!(launcher_name("tool", true), "tool");
    }

    #[tokio::test]
    async fn managed_path_checks_limit_removal_to_existing_roots() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let bin = PathBuf::from(&config.paths.install_dir).join("bin");
        let tool = PathBuf::from(&config.paths.data_dir).join("binaries/installed/demo/v1");
        tokio::fs::create_dir_all(&bin).await.unwrap();
        tokio::fs::create_dir_all(&tool).await.unwrap();
        let binary = bin.join("demo");
        let managed = tool.join("demo");
        tokio::fs::write(&binary, b"bin").await.unwrap();
        tokio::fs::write(&managed, b"managed").await.unwrap();
        assert!(
            managed_path_is_safe(&binary, "demo", &config)
                .await
                .unwrap()
        );
        assert!(
            managed_path_is_safe(&managed, "demo", &config)
                .await
                .unwrap()
        );
        assert!(
            !managed_path_is_safe(&temp.path().join("outside"), "demo", &config)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn installed_state_round_trips_through_the_data_directory() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        assert!(read_installed(&config).await.unwrap().is_empty());
        save_installed(&config, |table| {
            table.insert("demo".into(), toml::Value::String("v1".into()));
            Ok(())
        })
        .await
        .unwrap();
        assert!(is_tracked("demo", &config).await.unwrap());
        assert_eq!(
            read_installed(&config).await.unwrap()["demo"].as_str(),
            Some("v1")
        );
        assert!(!is_tracked("missing", &config).await.unwrap());
    }

    fn binary_output() -> Output {
        Output::with_ui_mode(
            "never".to_owned(),
            false,
            crate::core::ui_mode::DetectedUiMode::Cli,
        )
    }

    #[tokio::test]
    async fn list_and_update_handle_empty_and_populated_tracking_state() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let output = binary_output();
        list_binaries(&config, &output).await.unwrap();
        update_binaries(None, &config, &output).await.unwrap();
        assert!(
            update_binaries(Some("unknown"), &config, &output)
                .await
                .is_err()
        );

        save_installed(&config, |table| {
            table.insert(
                "demo".to_owned(),
                toml::Value::try_from(serde_json::json!({
                    "version": "v1",
                    "repository": "owner/demo",
                    "installed_date": "today"
                }))
                .unwrap(),
            );
            Ok(())
        })
        .await
        .unwrap();
        list_binaries(&config, &output).await.unwrap();
    }

    #[tokio::test]
    async fn removal_requires_a_record_and_removes_only_a_safe_tracked_file() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let output = binary_output();
        assert!(remove_binary("untracked", &config, &output).await.is_err());

        let root = PathBuf::from(&config.paths.install_dir).join("bin");
        tokio::fs::create_dir_all(&root).await.unwrap();
        let path = root.join("demo");
        tokio::fs::write(&path, b"binary").await.unwrap();
        save_installed(&config, |table| {
            table.insert(
                "demo".to_owned(),
                toml::Value::try_from(serde_json::json!({
                    "installed_path": path.display().to_string()
                }))
                .unwrap(),
            );
            Ok(())
        })
        .await
        .unwrap();
        remove_binary("demo", &config, &output).await.unwrap();
        assert!(!path.exists());
        assert!(!is_tracked("demo", &config).await.unwrap());
    }

    #[tokio::test]
    async fn saved_release_metadata_replaces_stale_safe_paths() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let root = PathBuf::from(&config.paths.install_dir).join("bin");
        tokio::fs::create_dir_all(&root).await.unwrap();
        let previous_path = root.join("demo-v1");
        let next_path = root.join("demo");
        tokio::fs::write(&previous_path, b"old release")
            .await
            .unwrap();
        let repository = Repository::parse("owner/demo").unwrap();
        let asset = ReleaseAsset {
            name: "demo-linux-x86_64".into(),
            url: "https://github.com/owner/demo/releases/download/v2/demo".into(),
            size: 12,
            digest: None,
        };
        let release = Release {
            tag: "v1".into(),
            name: "First".into(),
            prerelease: false,
            draft: false,
            published_at: "2026-12-14T00:00:00Z".into(),
            assets: vec![asset.clone()],
        };
        save_binary_info(
            "demo",
            &repository,
            &release,
            &asset,
            &previous_path,
            std::slice::from_ref(&previous_path),
            &config,
        )
        .await
        .unwrap();

        let updated = Release {
            tag: "v2".into(),
            name: "Second".into(),
            ..release
        };
        save_binary_info(
            "demo",
            &repository,
            &updated,
            &asset,
            &next_path,
            std::slice::from_ref(&next_path),
            &config,
        )
        .await
        .unwrap();
        assert!(!previous_path.exists());
        let record = read_installed(&config).await.unwrap();
        assert_eq!(record["demo"]["version"].as_str(), Some("v2"));
        assert_eq!(
            record["demo"]["installed_paths"][0].as_str(),
            Some(next_path.to_str().unwrap())
        );
    }

    #[tokio::test]
    async fn binary_removal_rejects_a_tracked_path_outside_managed_roots() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let outside = temp.path().join("outside/demo");
        tokio::fs::create_dir_all(outside.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&outside, b"do not remove").await.unwrap();
        save_installed(&config, |table| {
            table.insert(
                "demo".to_owned(),
                toml::Value::try_from(serde_json::json!({
                    "installed_paths": [outside.display().to_string()]
                }))
                .unwrap(),
            );
            Ok(())
        })
        .await
        .unwrap();
        assert!(
            remove_binary("demo", &config, &binary_output())
                .await
                .is_err()
        );
        assert!(outside.exists());
        assert!(is_tracked("demo", &config).await.unwrap());
    }

    #[test]
    fn quoted_shell_values_escape_single_quotes() {
        assert_eq!(
            shell_quote("space and 'quote'"),
            "'space and '\\''quote'\\'''"
        );
    }
}
