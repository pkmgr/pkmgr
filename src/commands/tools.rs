use crate::binary::{
    ReleaseClient, Repository, asset_checksum, asset_is_archive, choose_release,
    safe_version_component, select_asset,
};
use crate::commands::Cli;
use crate::core::config::Config;
use crate::core::platform::{Architecture, Platform, PlatformInfo};
use crate::tools::{InstallScope, ManagedTool, ManagedToolStore, catalog, lookup, search};
use crate::ui::output::Output;
use crate::utils::archive::Extractor;
use crate::utils::download::Downloader;
use anyhow::{Context, Result, bail};
use clap::{Subcommand, ValueEnum};
use sha2::{Digest, Sha256, Sha512};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Subcommand)]
pub enum ToolsCommands {
    /// List the curated developer tool catalog or pkmgr-managed installs
    List {
        #[arg(long)]
        installed: bool,
    },
    /// Search the curated tool catalog
    Search { query: String },
    /// Show catalog details for a tool
    Info { name: String },
    /// Install one or more curated tools
    Install {
        #[arg(required = true)]
        names: Vec<String>,
        #[arg(long, value_enum, default_value = "user")]
        scope: ScopeArg,
    },
    /// Update one managed tool or all managed tools
    Update { name: Option<String> },
    /// Show configuration guidance for a curated tool
    Configure { name: String },
    /// Remove a pkmgr-managed curated tool
    Remove { name: String },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ScopeArg {
    User,
    System,
}

pub async fn execute(
    command: ToolsCommands,
    _cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    match command {
        ToolsCommands::List { installed: true } => list_installed(config, output),
        ToolsCommands::List { installed: false } => list_catalog(output),
        ToolsCommands::Search { query } => search_catalog(&query, output),
        ToolsCommands::Info { name } => show_info(&name, output),
        ToolsCommands::Install { names, scope } => {
            let scope = match scope {
                ScopeArg::User => InstallScope::User,
                ScopeArg::System => InstallScope::System,
            };
            let root = install_root(config, scope)?;
            for name in names {
                install_one(&name, scope, root.clone(), config, output).await?;
            }
            Ok(())
        }
        ToolsCommands::Update { name } => update_managed(name.as_deref(), config, output).await,
        ToolsCommands::Configure { name } => configure(&name, config, output),
        ToolsCommands::Remove { name } => remove_managed(&name, config, output),
    }
}

fn list_catalog(output: &Output) -> Result<()> {
    let rows = catalog()
        .iter()
        .map(|tool| {
            vec![
                tool.name.to_owned(),
                format!("{:?}", tool.category),
                tool.description.to_owned(),
                tool.repository.to_owned(),
            ]
        })
        .collect::<Vec<_>>();
    if output.format == crate::ui::output::OutputFormat::Json {
        output.print_json(&serde_json::to_value(catalog())?)?;
    } else {
        output.print_table(
            &["Tool", "Category", "Description", "Release source"],
            &rows,
        );
    }
    Ok(())
}

fn search_catalog(query: &str, output: &Output) -> Result<()> {
    let entries = search(query);
    if output.format == crate::ui::output::OutputFormat::Json {
        output.print_json(&serde_json::to_value(entries)?)?;
    } else if entries.is_empty() {
        output.info("No curated tools matched the search.");
    } else {
        let rows = entries
            .iter()
            .map(|tool| {
                vec![
                    tool.name.to_owned(),
                    format!("{:?}", tool.category),
                    tool.description.to_owned(),
                ]
            })
            .collect::<Vec<_>>();
        output.print_table(&["Tool", "Category", "Description"], &rows);
    }
    Ok(())
}

fn list_installed(config: &Config, output: &Output) -> Result<()> {
    let records = store(config)?.list()?;
    if output.format == crate::ui::output::OutputFormat::Json {
        output.print_json(&serde_json::to_value(records)?)?;
    } else if records.is_empty() {
        output.info("No curated tools are recorded as installed.");
    } else {
        let rows = records
            .iter()
            .map(|record| {
                vec![
                    record.name.clone(),
                    record.version.clone(),
                    record.repository.clone(),
                    format!("{:?}", record.scope),
                    record
                        .paths
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                ]
            })
            .collect::<Vec<_>>();
        output.print_table(
            &["Tool", "Version", "Source", "Scope", "Managed paths"],
            &rows,
        );
    }
    Ok(())
}

fn show_info(name: &str, output: &Output) -> Result<()> {
    let entry =
        lookup(name).with_context(|| format!("{name} is not in the curated tool catalog"))?;
    output.print_header(entry.name);
    output.info(entry.description);
    output.info(&format!("Release source: {}", entry.repository));
    output.info(&format!("Executable: {}", entry.executable));
    if let Some(instructions) = entry.configuration {
        output.info(&format!("Configuration: {instructions}"));
    }
    Ok(())
}

fn configure(name: &str, config: &Config, output: &Output) -> Result<()> {
    let entry =
        lookup(name).with_context(|| format!("{name} is not in the curated tool catalog"))?;
    let installed = store(config)?.get(entry.name)?;
    if installed.is_none() {
        bail!("{} is not recorded as installed by pkmgr", entry.name);
    }
    let config_root = tool_config_root(entry.name)?;
    match entry.name {
        "mise" => {
            write_default_file(
                &config_root,
                "config.toml",
                b"[settings]\nexperimental = false\n",
            )?;
            output.info(&format!("Mise configuration: {}", config_root.join("config.toml").display()));
            output.info("Activate it in a shell with `mise activate <shell>` and install runtimes with `mise use <tool>@<version>`.");
        }
        "continue" => {
            let contents = serde_json::to_vec_pretty(&serde_json::json!({
                "models": [], "customCommands": [], "contextProviders": [], "slashCommands": []
            }))?;
            write_default_file(&config_root, "config.json", &contents)?;
            output.info(&format!("Continue configuration: {}", config_root.join("config.json").display()));
            output.info("Edit this file to add models and context providers.");
        }
        "garage" => {
            let home = dirs::home_dir().context("Could not locate the current user's home directory")?;
            let data_dir = home.join(".local/share/garage");
            std::fs::create_dir_all(&data_dir)?;
            let contents = format!(
                "metadata_dir = {:?}\ndata_dir = {:?}\nreplication_mode = \"none\"\nrpc_bind_addr = \"127.0.0.1:3901\"\nrpc_public_addr = \"127.0.0.1:3901\"\nrpc_secret = {:?}\n\n[s3_api]\ns3_region = \"garage\"\napi_bind_addr = \"127.0.0.1:3900\"\nroot_domain = \".s3.garage.localhost\"\n\n[s3_web]\nbind_addr = \"127.0.0.1:3902\"\nroot_domain = \".web.garage.localhost\"\n\n[admin]\napi_bind_addr = \"127.0.0.1:3903\"\n",
                data_dir.join("meta").display().to_string(), data_dir.join("data").display().to_string(), uuid::Uuid::new_v4().to_string()
            );
            write_default_file(&config_root, "garage.toml", contents.as_bytes())?;
            output.info(&format!("Garage configuration: {}", config_root.join("garage.toml").display()));
            output.info("Review replication and bind settings before starting Garage.");
        }
        "localai" | "tabby" => {
            let home = dirs::home_dir().context("Could not locate the current user's home directory")?;
            let data_dir = home.join(".local/share").join(entry.name);
            std::fs::create_dir_all(&config_root)?;
            std::fs::create_dir_all(&data_dir)?;
            output.info(&format!("Configuration directory: {}", config_root.display()));
            output.info(&format!("Data and model directory: {}", data_dir.display()));
            if entry.name == "localai" {
                output.info("Start LocalAI with `local-ai run`; download models only from sources you trust.");
            } else {
                output.info("Start Tabby with `tabby serve --device cpu` or select a supported accelerator.");
            }
        }
        _ => match entry.configuration {
            Some(instructions) => output.info(instructions),
            None => output.info(&format!("{} has no pkmgr-managed configuration files. Use its documented command-line options or configuration files.", entry.name)),
        },
    }
    Ok(())
}

fn tool_config_root(name: &str) -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not locate the current user's home directory")?;
    Ok(match name {
        "continue" => home.join(".continue"),
        _ => home.join(".config").join(name),
    })
}

fn write_default_file(directory: &Path, name: &str, contents: &[u8]) -> Result<()> {
    use std::fs::OpenOptions;
    use std::io::Write;
    std::fs::create_dir_all(directory)?;
    let path = directory.join(name);
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!(
                "Refusing to overwrite existing configuration file {}",
                path.display()
            );
        }
        Err(error) => return Err(error).with_context(|| format!("Creating {}", path.display())),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    if let Err(error) = file
        .write_all(contents)
        .with_context(|| format!("Writing {}", path.display()))
    {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(())
}

async fn install_one(
    name: &str,
    scope: InstallScope,
    install_root: PathBuf,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let entry =
        lookup(name).with_context(|| format!("{name} is not in the curated tool catalog"))?;
    let repository = Repository::parse(entry.repository)?;
    let releases = output
        .with_spinner(
            &format!("Fetching releases for {}", entry.name),
            ReleaseClient::new()?.releases(&repository),
        )
        .await?;
    let release = choose_release(&releases, None, config.binary_sources.include_prerelease)
        .context("No published release was found")?;
    let platform = PlatformInfo::detect();
    let asset = select_asset(
        &release.assets,
        platform_os(&platform),
        platform_arch(&platform),
    )
    .with_context(|| {
        format!(
            "No release asset matches {}/{}",
            platform_os(&platform),
            platform_arch(&platform)
        )
    })?;
    validate_release_download_url(&asset.url)?;
    let executable = executable_filename(entry.executable, &platform);
    let target = install_root.join(&executable);
    let managed_targets = std::iter::once(executable.as_str())
        .chain(entry.companions.iter().copied())
        .map(|name| install_root.join(executable_filename(name, &platform)))
        .collect::<Vec<_>>();
    let store = store(config)?;
    let prior = store.get(entry.name)?;
    if prior.as_ref().is_some_and(|record| record.scope != scope) {
        bail!(
            "{} is already installed in a different scope; remove it before changing scope",
            entry.name
        );
    }
    if prior.as_ref().is_some_and(|record| {
        record
            .paths
            .iter()
            .any(|path| !managed_targets.contains(path))
    }) {
        bail!(
            "Recorded paths for {} do not match its catalog executables",
            entry.name
        );
    }
    for path in &managed_targets {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                if prior
                    .as_ref()
                    .is_none_or(|record| !record.paths.contains(path))
                {
                    bail!("Refusing to replace untracked path {}", path.display());
                }
                if !metadata.file_type().is_file() {
                    bail!("Refusing to replace a managed path that is not a regular file");
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Could not inspect target install path"),
        }
    }
    tokio::fs::create_dir_all(&install_root).await?;
    let staging_dir = config.get_cache_dir()?.join("tools").join("staging");
    tokio::fs::create_dir_all(&staging_dir).await?;
    let version = safe_version_component(&release.tag)?;
    let operation_id = uuid::Uuid::new_v4();
    let archive = staging_dir.join(format!("{}-{version}-{operation_id}.download", entry.name));
    output.progress(&format!("Downloading {} {}", entry.name, release.tag));
    Downloader::new(output.clone())?
        .download_file(&asset.url, &archive)
        .await?;
    if let Some((kind, value)) = asset_checksum(release, asset) {
        let expected = if is_digest(&value, kind) {
            value
        } else {
            validate_release_download_url(&value)?;
            let checksum_file = staging_dir.join(format!("{}-{version}-checksum", entry.name));
            Downloader::new(output.clone())?
                .download_file(&value, &checksum_file)
                .await?;
            let text = tokio::fs::read_to_string(&checksum_file).await?;
            let _ = tokio::fs::remove_file(&checksum_file).await;
            crate::binary::parse_checksum_manifest(&text, &asset.name, kind)
                .context("Published checksum manifest does not contain the selected asset")?
        };
        verify_checksum(&archive, kind, &expected).await?;
    } else {
        output.warn("No published checksum was available for this asset.");
    }
    let mut staged_binaries = Vec::new();
    if asset_is_archive(&asset.name) {
        let extracted = tempfile::tempdir_in(&staging_dir)?;
        Extractor::new().extract(&archive, extracted.path()).await?;
        for (index, name) in std::iter::once(entry.executable)
            .chain(entry.companions.iter().copied())
            .enumerate()
        {
            let Some(source) = find_archive_executable(extracted.path(), name, &platform)? else {
                if index == 0 {
                    bail!("Release archive did not contain {}", entry.executable);
                }
                continue;
            };
            let stage = staging_dir.join(format!(
                "{}-{version}-{operation_id}-{index}.stage",
                entry.name
            ));
            tokio::fs::copy(source, &stage).await?;
            set_executable(&stage).await?;
            staged_binaries.push((
                install_root.join(executable_filename(name, &platform)),
                stage,
            ));
        }
    } else {
        let staged_binary =
            staging_dir.join(format!("{}-{version}-{operation_id}.stage", entry.name));
        tokio::fs::copy(&archive, &staged_binary).await?;
        set_executable(&staged_binary).await?;
        staged_binaries.push((target.clone(), staged_binary));
    }
    let new_paths = staged_binaries
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    let obsolete_paths = prior
        .as_ref()
        .map(|record| {
            record
                .paths
                .iter()
                .filter(|path| !new_paths.contains(path))
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut installed_paths = Vec::new();
    let mut backups = Vec::new();
    for (index, (install_path, stage)) in staged_binaries.into_iter().enumerate() {
        if std::fs::symlink_metadata(&install_path).is_ok() {
            let backup = install_root.join(format!(
                ".pkmgr-{}-{operation_id}-{index}.backup",
                entry.name
            ));
            if let Err(error) = tokio::fs::rename(&install_path, &backup).await {
                restore_install_backups(&backups).await;
                bail!("Could not safely stage the previous managed executable: {error}");
            }
            backups.push((install_path.clone(), backup));
        }
        let result = tokio::fs::rename(&stage, &install_path)
            .await
            .map_err(|_| std::io::Error::other("staged executable is on a different filesystem"));
        let result = if result.is_err() {
            match tokio::fs::copy(&stage, &install_path).await {
                Ok(_) => tokio::fs::remove_file(&stage).await,
                Err(error) => Err(error),
            }
        } else {
            Ok(())
        };
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&install_path).await;
            for installed in &installed_paths {
                let _ = tokio::fs::remove_file(installed).await;
            }
            restore_install_backups(&backups).await;
            return Err(error).context("Could not install staged tool");
        }
        installed_paths.push(install_path);
    }
    let mut recorded_paths = installed_paths.clone();
    recorded_paths.extend(obsolete_paths.iter().cloned());
    let record = ManagedTool {
        name: entry.name.to_owned(),
        repository: repository.web_url(),
        version: release.tag.clone(),
        scope,
        paths: recorded_paths,
        installed_at: jiff::Timestamp::now().to_string(),
    };
    if let Err(error) = store.record_install(record) {
        for installed in &installed_paths {
            let _ = tokio::fs::remove_file(installed).await;
        }
        restore_install_backups(&backups).await;
        return Err(error).context("Could not save managed tool record");
    }
    for (_, backup) in backups {
        if tokio::fs::try_exists(&backup).await? {
            tokio::fs::remove_file(backup)
                .await
                .context("Could not remove staged previous executable")?;
        }
    }
    if let Some(prior_record) = prior.as_ref() {
        for obsolete_path in &obsolete_paths {
            if let Err(error) = remove_recorded_file(obsolete_path, prior_record, config) {
                output.warn(&format!(
                    "Installed the update; stale managed companion remains recorded: {error}"
                ));
                return Ok(());
            }
        }
        if !obsolete_paths.is_empty() {
            store.forget_after_removal(entry.name, &obsolete_paths)?;
        }
    }
    let _ = tokio::fs::remove_file(&archive).await;
    output.success(&format!("Installed {} {}", entry.name, release.tag));
    output.info(&format!(
        "Installed to: {}",
        installed_paths
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    Ok(())
}

async fn restore_install_backups(backups: &[(PathBuf, PathBuf)]) {
    for (original, backup) in backups.iter().rev() {
        if tokio::fs::try_exists(backup).await.unwrap_or(false) {
            let _ = tokio::fs::rename(backup, original).await;
        }
    }
}

async fn update_managed(name: Option<&str>, config: &Config, output: &Output) -> Result<()> {
    let records = store(config)?.list()?;
    let selected = records
        .into_iter()
        .filter(|record| name.is_none_or(|value| record.name == value))
        .collect::<Vec<_>>();
    if selected.is_empty() {
        if let Some(name) = name {
            bail!("{name} is not recorded as installed by pkmgr");
        }
        output.info("No curated tools are recorded as installed.");
        return Ok(());
    }
    for record in selected {
        let root = install_root(config, record.scope)?;
        let entry = lookup(&record.name)
            .with_context(|| format!("{} is no longer in the curated catalog", record.name))?;
        let source = entry.source()?;
        let releases = ReleaseClient::new()?.releases(&source).await?;
        let latest = choose_release(&releases, None, config.binary_sources.include_prerelease)
            .context("No published release was found")?;
        if latest.tag.trim_start_matches('v') == record.version.trim_start_matches('v') {
            output.info(&format!(
                "{} is already up to date ({})",
                record.name, record.version
            ));
            continue;
        }
        install_one(&record.name, record.scope, root, config, output).await?;
    }
    Ok(())
}

fn remove_managed(name: &str, config: &Config, output: &Output) -> Result<()> {
    let entry =
        lookup(name).with_context(|| format!("{name} is not in the curated tool catalog"))?;
    let store = store(config)?;
    let record = store
        .get(entry.name)?
        .with_context(|| format!("{} is not recorded as installed by pkmgr", entry.name))?;
    if record.scope == InstallScope::System {
        install_root(config, InstallScope::System)?;
    }
    let platform = PlatformInfo::detect();
    let install_root = match record.scope {
        InstallScope::User => config.get_install_dir()?.join("bin"),
        InstallScope::System => PathBuf::from("/usr/local/bin"),
    };
    let expected_paths = std::iter::once(entry.executable)
        .chain(entry.companions.iter().copied())
        .map(|name| install_root.join(executable_filename(name, &platform)))
        .collect::<Vec<_>>();
    if record
        .paths
        .iter()
        .any(|path| !expected_paths.contains(path))
    {
        bail!("Refusing to remove paths that do not match the curated tool's managed executable");
    }
    let mut removed = Vec::new();
    for path in &record.paths {
        remove_recorded_file(path, &record, config)?;
        removed.push(path.clone());
    }
    store.forget_after_removal(entry.name, &removed)?;
    output.success(&format!("Removed {}", entry.name));
    Ok(())
}

fn remove_recorded_file(path: &Path, record: &ManagedTool, config: &Config) -> Result<()> {
    let expected_root = match record.scope {
        InstallScope::User => config.get_install_dir()?.join("bin"),
        InstallScope::System => PathBuf::from("/usr/local/bin"),
    };
    if path.parent() != Some(expected_root.as_path()) {
        bail!("Refusing to remove a managed path outside its recorded install scope");
    }
    let canonical_root = expected_root
        .canonicalize()
        .context("Could not resolve the managed install directory")?;
    let canonical_parent = path
        .parent()
        .context("Managed executable path has no parent")?
        .canonicalize()
        .context("Could not resolve the managed executable directory")?;
    if canonical_parent != canonical_root {
        bail!("Refusing to remove a managed path through a changed directory link");
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            std::fs::remove_file(path).context("Could not remove recorded managed file")
        }
        Ok(_) => bail!("Refusing to remove a managed path that is not a regular file"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Could not inspect recorded managed file"),
    }
}

fn install_root(config: &Config, scope: InstallScope) -> Result<PathBuf> {
    match scope {
        InstallScope::User => Ok(config.get_install_dir()?.join("bin")),
        InstallScope::System => {
            #[cfg(unix)]
            if unsafe { libc::geteuid() } != 0 {
                bail!(
                    "System-scope installation requires an explicitly privileged invocation; rerun with the required system privileges"
                );
            }
            #[cfg(windows)]
            {
                let program_files = std::env::var_os("ProgramFiles")
                    .filter(|value| !value.is_empty())
                    .context("ProgramFiles is unavailable for system-scope installation")?;
                Ok(PathBuf::from(program_files).join("pkmgr").join("bin"))
            }
            #[cfg(not(windows))]
            Ok(PathBuf::from("/usr/local/bin"))
        }
    }
}

fn store(config: &Config) -> Result<ManagedToolStore> {
    Ok(ManagedToolStore::new(config.get_data_dir()?))
}

fn executable_filename(name: &str, platform: &PlatformInfo) -> String {
    if matches!(&platform.platform, Platform::Windows)
        && !name.to_ascii_lowercase().ends_with(".exe")
    {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn platform_os(info: &PlatformInfo) -> &'static str {
    match &info.platform {
        Platform::Linux => "linux",
        Platform::MacOs => "macos",
        Platform::Windows => "windows",
        Platform::FreeBsd => "freebsd",
        Platform::OpenBsd => "openbsd",
        Platform::NetBsd => "netbsd",
    }
}

fn platform_arch(info: &PlatformInfo) -> &'static str {
    match &info.architecture {
        Architecture::X86_64 => "x86_64",
        Architecture::Aarch64 => "aarch64",
        Architecture::Armv7 => "armv7",
        Architecture::I686 => "i686",
        Architecture::Ppc64le => "ppc64le",
        Architecture::S390x => "s390x",
        Architecture::Riscv64 => "riscv64",
    }
}

fn find_archive_executable(
    root: &Path,
    name: &str,
    platform: &PlatformInfo,
) -> Result<Option<PathBuf>> {
    let mut accepted = vec![name.to_ascii_lowercase()];
    if matches!(&platform.platform, Platform::Windows) {
        accepted.push(format!("{}.exe", name.to_ascii_lowercase()));
    }
    for entry in walkdir::WalkDir::new(root) {
        let entry = entry?;
        if entry.file_type().is_file()
            && entry.file_name().to_str().is_some_and(|file_name| {
                accepted
                    .iter()
                    .any(|candidate| candidate == &file_name.to_ascii_lowercase())
            })
        {
            return Ok(Some(entry.into_path()));
        }
    }
    Ok(None)
}

fn is_digest(value: &str, kind: crate::binary::ChecksumKind) -> bool {
    let length = match kind {
        crate::binary::ChecksumKind::Sha256 => 64,
        crate::binary::ChecksumKind::Sha512 => 128,
    };
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_release_download_url(value: &str) -> Result<()> {
    let url = reqwest::Url::parse(value).context("Release contains an invalid download URL")?;
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let github_host = host == "github.com"
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com");
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !github_host
    {
        bail!("Curated release downloads must use credential-free HTTPS GitHub asset URLs");
    }
    Ok(())
}

async fn verify_checksum(
    path: &Path,
    kind: crate::binary::ChecksumKind,
    expected: &str,
) -> Result<()> {
    let bytes = tokio::fs::read(path)
        .await
        .context("Could not read downloaded release asset")?;
    let actual = match kind {
        crate::binary::ChecksumKind::Sha256 => format!("{:x}", Sha256::digest(&bytes)),
        crate::binary::ChecksumKind::Sha512 => format!("{:x}", Sha512::digest(&bytes)),
    };
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("Published checksum verification failed");
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn config(temp: &Path) -> Config {
        let mut config = Config::default();
        config.paths.data_dir = temp.join("data").display().to_string();
        config.paths.install_dir = temp.join("install").display().to_string();
        config
    }

    fn output() -> Output {
        Output::with_format(
            Output::with_ui_mode(
                "never".to_owned(),
                false,
                crate::core::ui_mode::DetectedUiMode::Cli,
            ),
            crate::ui::output::OutputFormat::Json,
        )
    }

    #[test]
    fn catalog_aliases_match_release_executables() {
        let platform = PlatformInfo {
            platform: Platform::Linux,
            architecture: Architecture::X86_64,
            package_managers: Vec::new(),
            distribution: None,
            version: None,
        };
        for (catalog_name, executable) in [("ripgrep", "rg"), ("bottom", "btm"), ("fd", "fd")] {
            let entry = lookup(catalog_name).expect("catalog entry");
            assert_eq!(entry.executable, executable);
            assert_eq!(executable_filename(entry.executable, &platform), executable);
        }
    }

    #[test]
    fn windows_executables_receive_the_platform_suffix() {
        let platform = PlatformInfo {
            platform: Platform::Windows,
            architecture: Architecture::X86_64,
            package_managers: Vec::new(),
            distribution: None,
            version: None,
        };
        assert_eq!(executable_filename("rg", &platform), "rg.exe");
        assert_eq!(executable_filename("tool.exe", &platform), "tool.exe");
    }

    #[test]
    fn catalog_queries_and_details_handle_found_and_missing_names() {
        let output = output();
        list_catalog(&output).unwrap();
        search_catalog("rip", &output).unwrap();
        search_catalog("no-catalog-match", &output).unwrap();
        show_info("ripgrep", &output).unwrap();
        assert!(show_info("unknown", &output).is_err());
    }

    #[test]
    fn managed_catalog_listing_serializes_empty_store() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        list_installed(&config, &output()).unwrap();
    }

    #[test]
    fn default_configuration_files_are_created_once_without_overwriting() {
        let temp = tempdir().unwrap();
        let path = temp.path().join("nested/config.toml");
        write_default_file(path.parent().unwrap(), "config.toml", b"[settings]\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[settings]\n");
        assert!(write_default_file(path.parent().unwrap(), "config.toml", b"changed").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[settings]\n");
    }

    #[test]
    fn release_url_and_digest_checks_enforce_provider_and_length() {
        assert!(
            validate_release_download_url(
                "https://github.com/org/tool/releases/download/v1/tool.tar.gz"
            )
            .is_ok()
        );
        for value in [
            "http://github.com/org/tool/file",
            "https://user@github.com/org/tool/file",
            "https://example.com/org/tool/file",
            "https://github.com/org/tool/file#fragment",
        ] {
            assert!(validate_release_download_url(value).is_err(), "{value}");
        }
        assert!(is_digest(
            &"a".repeat(64),
            crate::binary::ChecksumKind::Sha256
        ));
        assert!(is_digest(
            &"b".repeat(128),
            crate::binary::ChecksumKind::Sha512
        ));
        assert!(!is_digest("xyz", crate::binary::ChecksumKind::Sha256));
        assert!(!is_digest(
            &"g".repeat(64),
            crate::binary::ChecksumKind::Sha256
        ));
    }

    #[tokio::test]
    async fn checksum_verification_checks_both_algorithms() {
        let temp = tempdir().unwrap();
        let path = temp.path().join("release");
        tokio::fs::write(&path, b"verified bytes").await.unwrap();
        let sha256 = format!("{:x}", Sha256::digest(b"verified bytes"));
        let sha512 = format!("{:x}", Sha512::digest(b"verified bytes"));
        verify_checksum(&path, crate::binary::ChecksumKind::Sha256, &sha256)
            .await
            .unwrap();
        verify_checksum(&path, crate::binary::ChecksumKind::Sha512, &sha512)
            .await
            .unwrap();
        assert!(
            verify_checksum(&path, crate::binary::ChecksumKind::Sha256, &"0".repeat(64))
                .await
                .is_err()
        );
    }

    #[test]
    fn platform_labels_cover_every_supported_platform_and_architecture() {
        for (platform, expected) in [
            (Platform::Linux, "linux"),
            (Platform::MacOs, "macos"),
            (Platform::Windows, "windows"),
            (Platform::FreeBsd, "freebsd"),
            (Platform::OpenBsd, "openbsd"),
            (Platform::NetBsd, "netbsd"),
        ] {
            let info = PlatformInfo {
                platform,
                architecture: Architecture::X86_64,
                package_managers: Vec::new(),
                distribution: None,
                version: None,
            };
            assert_eq!(platform_os(&info), expected);
            assert_eq!(platform_arch(&info), "x86_64");
        }
        for (architecture, expected) in [
            (Architecture::X86_64, "x86_64"),
            (Architecture::Aarch64, "aarch64"),
            (Architecture::Armv7, "armv7"),
            (Architecture::I686, "i686"),
            (Architecture::Ppc64le, "ppc64le"),
            (Architecture::S390x, "s390x"),
            (Architecture::Riscv64, "riscv64"),
        ] {
            let info = PlatformInfo {
                platform: Platform::Linux,
                architecture,
                package_managers: Vec::new(),
                distribution: None,
                version: None,
            };
            assert_eq!(platform_arch(&info), expected);
        }
    }

    #[tokio::test]
    async fn archive_lookup_and_managed_removal_stay_within_install_root() {
        let temp = tempdir().unwrap();
        let archive = temp.path().join("archive");
        tokio::fs::create_dir_all(archive.join("nested"))
            .await
            .unwrap();
        tokio::fs::write(archive.join("nested/RG"), b"rg")
            .await
            .unwrap();
        let linux = PlatformInfo {
            platform: Platform::Linux,
            architecture: Architecture::X86_64,
            package_managers: Vec::new(),
            distribution: None,
            version: None,
        };
        assert_eq!(
            find_archive_executable(&archive, "rg", &linux).unwrap(),
            Some(archive.join("nested/RG"))
        );
        assert_eq!(
            find_archive_executable(&archive, "missing", &linux).unwrap(),
            None
        );

        let config = config(temp.path());
        let root = PathBuf::from(&config.paths.install_dir).join("bin");
        tokio::fs::create_dir_all(&root).await.unwrap();
        let managed = root.join("rg");
        tokio::fs::write(&managed, b"binary").await.unwrap();
        let record = ManagedTool {
            name: "ripgrep".into(),
            repository: "BurntSushi/ripgrep".into(),
            version: "14.1.0".into(),
            scope: InstallScope::User,
            paths: vec![managed.clone()],
            installed_at: "2026-12-14T00:00:00Z".into(),
        };
        remove_recorded_file(&managed, &record, &config).unwrap();
        assert!(!managed.exists());
        assert!(remove_recorded_file(&temp.path().join("outside"), &record, &config).is_err());
    }

    #[test]
    fn install_root_resolves_user_scope_and_gates_system_scope() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        assert_eq!(
            install_root(&config, InstallScope::User).unwrap(),
            PathBuf::from(&config.paths.install_dir).join("bin")
        );
        #[cfg(unix)]
        if unsafe { libc::geteuid() } == 0 {
            assert_eq!(
                install_root(&config, InstallScope::System).unwrap(),
                PathBuf::from("/usr/local/bin")
            );
        }
    }

    #[test]
    fn configuration_requires_a_managed_catalog_install() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        assert!(configure("mise", &config, &output()).is_err());

        let store = store(&config).unwrap();
        store
            .record_install(ManagedTool {
                name: "ripgrep".into(),
                repository: "BurntSushi/ripgrep".into(),
                version: "14.1.0".into(),
                scope: InstallScope::User,
                paths: vec![temp.path().join("install/bin/rg")],
                installed_at: "2026-12-14T00:00:00Z".into(),
            })
            .unwrap();
        configure("ripgrep", &config, &output()).unwrap();
    }

    #[tokio::test]
    async fn update_and_remove_report_unmanaged_catalog_entries() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        assert!(
            update_managed(Some("ripgrep"), &config, &output())
                .await
                .is_err()
        );
        assert!(remove_managed("ripgrep", &config, &output()).is_err());
        assert!(remove_managed("unknown", &config, &output()).is_err());
    }

    #[tokio::test]
    async fn removal_deletes_only_expected_catalog_paths_and_clears_tracking() {
        let temp = tempdir().unwrap();
        let config = config(temp.path());
        let platform = PlatformInfo::detect();
        let root = PathBuf::from(&config.paths.install_dir).join("bin");
        tokio::fs::create_dir_all(&root).await.unwrap();
        let path = root.join(executable_filename("rg", &platform));
        tokio::fs::write(&path, b"managed binary").await.unwrap();
        store(&config)
            .unwrap()
            .record_install(ManagedTool {
                name: "ripgrep".into(),
                repository: "BurntSushi/ripgrep".into(),
                version: "14.1.0".into(),
                scope: InstallScope::User,
                paths: vec![path.clone()],
                installed_at: "2026-12-14T00:00:00Z".into(),
            })
            .unwrap();
        remove_managed("ripgrep", &config, &output()).unwrap();
        assert!(!path.exists());
        assert!(store(&config).unwrap().get("ripgrep").unwrap().is_none());
    }

    #[test]
    fn windows_archive_lookup_accepts_executable_suffix_case_insensitively() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        std::fs::write(root.join("RG.EXE"), b"binary").unwrap();
        let windows = PlatformInfo {
            platform: Platform::Windows,
            architecture: Architecture::X86_64,
            package_managers: Vec::new(),
            distribution: None,
            version: None,
        };
        assert_eq!(
            find_archive_executable(root, "rg", &windows).unwrap(),
            Some(root.join("RG.EXE"))
        );
    }
}
