use std::fs::OpenOptions;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use fs2::FileExt;

use crate::core::build_info;
use crate::core::config::Config;

pub struct InstanceLock {
    _file: File,
}

pub fn run_startup_reset() -> Result<InstanceLock> {
    let config_dir = Config::get_config_dir()?;
    fs::create_dir_all(&config_dir)
        .with_context(|| format!("create configuration directory {}", config_dir.display()))?;
    crate::core::config::set_private_dir(&config_dir)?;
    let lock_path = config_dir.join("instance.lock");
    match fs::symlink_metadata(&lock_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
        Ok(_) => bail!(
            "instance lock path is not a regular file: {}",
            lock_path.display()
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("inspect instance lock {}", lock_path.display()));
        }
    }
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("open instance lock {}", lock_path.display()))?;
    crate::core::config::set_private_file(&lock_path)?;
    FileExt::lock_shared(&lock_file)
        .with_context(|| format!("acquire shared instance lock {}", lock_path.display()))?;
    let instance_lock = InstanceLock { _file: lock_file };
    let config_file = config_dir.join("config.toml");
    let parsed = read_config(&config_file)?;
    let recorded = parsed
        .as_ref()
        .and_then(|value| value.get("spec_version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .or(read_spec_version(&config_file)?);
    let first_run = recorded.is_none() && !has_prior_application_data()?;
    let cutoff = build_info::reset_cutoff_in_force();
    if first_run || !version_is_stale(recorded.as_deref(), cutoff) {
        return Ok(instance_lock);
    }

    let prior = recorded.as_deref().unwrap_or("missing");
    if !build_info::reset_enabled() {
        eprintln!(
            "WARN: application spec version {prior} is older than {}; app_reset is not set",
            cutoff
        );
        return Ok(instance_lock);
    }

    FileExt::unlock(&instance_lock._file)
        .with_context(|| format!("release shared instance lock {}", lock_path.display()))?;
    match FileExt::try_lock_exclusive(&instance_lock._file) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::WouldBlock => {
            eprintln!("WARN: application reset skipped because another instance is running");
            FileExt::lock_shared(&instance_lock._file).with_context(|| {
                format!("reacquire shared instance lock {}", lock_path.display())
            })?;
            return Ok(instance_lock);
        }
        Err(error) => {
            return Err(error).with_context(|| {
                format!("acquire exclusive instance lock {}", lock_path.display())
            });
        }
    }

    let parsed = read_config(&config_file)?;
    let recorded = parsed
        .as_ref()
        .and_then(|value| value.get("spec_version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .or(read_spec_version(&config_file)?);
    let first_run = recorded.is_none() && !has_prior_application_data()?;
    if first_run || !version_is_stale(recorded.as_deref(), cutoff) {
        return Ok(instance_lock);
    }

    let defaults = Config::default();
    let data_dir = configured_directory(parsed.as_ref(), "data_dir", defaults.get_data_dir()?)?;
    let cache_dir = configured_directory(parsed.as_ref(), "cache_dir", defaults.get_cache_dir()?)?;
    let default_data_dir = normalize_absolute(&defaults.get_data_dir()?)?;
    let default_cache_dir = normalize_absolute(&defaults.get_cache_dir()?)?;
    let log_dir = crate::core::logging::platform_log_dir()?;
    let (roots, external_paths) = reset_targets(
        &config_dir,
        &data_dir,
        &cache_dir,
        &log_dir,
        &default_data_dir,
        &default_cache_dir,
    );
    let updater_backups = std::env::current_exe()
        .ok()
        .and_then(|executable| updater_backup_versions(&executable));
    clear_application_directories(&roots, Some(&config_file), Some(&lock_path))?;
    if !external_paths.is_empty() {
        eprintln!(
            "WARN: application reset left configured {} untouched",
            external_paths.join(" and ")
        );
    }
    if let Some(versions) = updater_backups {
        eprintln!(
            "WARN: keeping updater backup from version {} beside current version {}",
            versions.join(", "),
            build_info::VERSION
        );
    }
    let prior = recorded.as_deref().unwrap_or("missing");
    eprintln!(
        "WARN: application spec version {prior} is older than {}; application data was reset",
        cutoff
    );
    Ok(instance_lock)
}

pub fn has_prior_application_data() -> Result<bool> {
    let defaults = Config::default();
    let config_dir = Config::get_config_dir()?;
    for (path, ignored) in [
        (config_dir, Some("instance.lock")),
        (defaults.get_data_dir()?, None),
        (defaults.get_cache_dir()?, None),
        (crate::core::logging::platform_log_dir()?, None),
    ] {
        if directory_has_entries_except(&path, ignored)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
fn directory_has_entries(path: &Path) -> Result<bool> {
    directory_has_entries_except(path, None)
}

fn directory_has_entries_except(path: &Path, ignored_name: Option<&str>) -> Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).with_context(|| format!("inspect {}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Ok(true);
    }
    for entry in fs::read_dir(path).with_context(|| format!("list {}", path.display()))? {
        let entry = entry.with_context(|| format!("list {}", path.display()))?;
        if ignored_name.is_some_and(|name| entry.file_name() == name) {
            continue;
        }
        return Ok(true);
    }
    Ok(false)
}

fn reset_targets(
    config_dir: &Path,
    data_dir: &Path,
    cache_dir: &Path,
    log_dir: &Path,
    default_data_dir: &Path,
    default_cache_dir: &Path,
) -> (Vec<PathBuf>, Vec<String>) {
    let mut roots = vec![config_dir.to_path_buf()];
    let mut external_paths = Vec::new();
    for (path, default_root, kind) in [
        (data_dir, default_data_dir, "data"),
        (cache_dir, default_cache_dir, "cache"),
    ] {
        if path == default_root || path.starts_with(default_root) {
            roots.push(path.to_path_buf());
        } else {
            external_paths.push(format!("{kind} path {}", path.display()));
        }
    }
    roots.push(log_dir.to_path_buf());
    (roots, external_paths)
}

fn updater_backup_versions(executable: &Path) -> Option<Vec<String>> {
    let parent = executable.parent()?;
    let mut versions = fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| {
            name.strip_prefix(".pkmgr-")
                .and_then(|name| name.strip_suffix(".bak"))
                .filter(|version| !version.is_empty())
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    versions.sort();
    (!versions.is_empty()).then_some(versions)
}

fn read_config(path: &Path) -> Result<Option<toml::Value>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("inspect {}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Ok(None);
    }
    let content = fs::read_to_string(path)
        .with_context(|| format!("read configuration version from {}", path.display()))?;
    Ok(toml::from_str(&content).ok())
}

fn read_spec_version(path: &Path) -> Result<Option<String>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("inspect {}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Ok(None);
    }
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "spec_version" {
            continue;
        }
        let parsed = toml::from_str::<toml::Value>(&format!("spec_version = {value}"))
            .ok()
            .and_then(|value| {
                value
                    .get("spec_version")
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned)
            });
        return Ok(parsed);
    }
    Ok(None)
}

fn version_is_stale(recorded: Option<&str>, cutoff: &str) -> bool {
    recorded.is_none_or(|version| {
        version.len() != 12
            || !version.bytes().all(|byte| byte.is_ascii_digit())
            || version < cutoff
    })
}

fn configured_directory(
    parsed: Option<&toml::Value>,
    key: &str,
    fallback: PathBuf,
) -> Result<PathBuf> {
    let configured = parsed
        .and_then(|value| value.get("paths"))
        .and_then(|paths| paths.get(key))
        .and_then(toml::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(|value| shellexpand::tilde(value).into_owned())
        .map(PathBuf::from)
        .unwrap_or(fallback);
    normalize_absolute(&configured)
}

fn normalize_absolute(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

fn clear_application_directories(
    roots: &[PathBuf],
    config_file_to_remove_last: Option<&Path>,
    instance_lock: Option<&Path>,
) -> Result<()> {
    let roots = roots
        .iter()
        .map(|path| normalize_absolute(path))
        .collect::<Result<Vec<_>>>()?;
    let mut preserved = Vec::new();
    for root in &roots {
        let Ok(metadata) = fs::symlink_metadata(root) else {
            continue;
        };
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            continue;
        }
        for name in ["ssl", "tor", "i2p"] {
            let path = root.join(name);
            if fs::symlink_metadata(&path)
                .is_ok_and(|metadata| metadata.is_dir() || metadata.file_type().is_symlink())
            {
                preserved.push(path);
            }
        }
    }
    if let Some(log_dir) = roots.last() {
        let audit_log = log_dir.join("audit.log");
        if fs::symlink_metadata(log_dir)
            .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
            && fs::symlink_metadata(&audit_log).is_ok()
        {
            preserved.push(audit_log);
        }
    }
    if let Some(config_file) = config_file_to_remove_last {
        preserved.push(normalize_absolute(config_file)?);
    }
    if let Some(instance_lock) = instance_lock {
        preserved.push(normalize_absolute(instance_lock)?);
    }
    for root in &roots {
        clear_root(root, &preserved)?;
    }
    if let Some(config_file) = config_file_to_remove_last {
        match fs::symlink_metadata(config_file) {
            Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
                fs::remove_file(config_file).with_context(|| {
                    format!("remove configuration file {}", config_file.display())
                })?;
            }
            Ok(_) => bail!(
                "configuration path is not a regular file: {}",
                config_file.display()
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("inspect configuration file {}", config_file.display())
                });
            }
        }
    }
    Ok(())
}

fn clear_root(root: &Path, preserved: &[PathBuf]) -> Result<()> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("inspect {}", root.display())),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        clear_directory(root, preserved)
    } else if metadata.is_file() || metadata.file_type().is_symlink() {
        fs::remove_file(root).with_context(|| format!("remove {}", root.display()))
    } else {
        bail!(
            "cannot reset unsupported application path {}",
            root.display()
        )
    }
}

fn clear_directory(directory: &Path, preserved: &[PathBuf]) -> Result<()> {
    for entry in fs::read_dir(directory).with_context(|| format!("read {}", directory.display()))? {
        let entry = entry?;
        let path = entry.path();
        if preserved.iter().any(|keep| keep == &path) {
            continue;
        }
        let metadata =
            fs::symlink_metadata(&path).with_context(|| format!("inspect {}", path.display()))?;
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            if preserved.iter().any(|keep| keep.starts_with(&path)) {
                clear_directory(&path, preserved)?;
            } else {
                fs::remove_dir_all(&path).with_context(|| format!("remove {}", path.display()))?;
            }
        } else {
            fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        clear_application_directories, directory_has_entries, read_spec_version, reset_targets,
        updater_backup_versions, version_is_stale,
    };
    use fs2::FileExt;
    use std::fs;
    use std::fs::OpenOptions;
    use std::io::ErrorKind;
    use tempfile::tempdir;

    #[test]
    fn reset_cutoff_is_inclusive_and_missing_or_invalid_versions_are_stale() {
        assert!(version_is_stale(None, "202612310758"));
        assert!(version_is_stale(Some("202612310757"), "202612310758"));
        assert!(!version_is_stale(Some("202612310758"), "202612310758"));
        assert!(!version_is_stale(Some("202612310759"), "202612310758"));
        assert!(version_is_stale(Some("not-a-version"), "202612310758"));
    }

    #[test]
    fn first_run_detection_requires_no_preexisting_application_data() {
        let temp = tempdir().expect("temporary directory");
        let root = temp.path().join("app-data");
        assert!(!directory_has_entries(&root).expect("inspect missing app data"));
        fs::create_dir_all(&root).expect("create app data directory");
        assert!(!directory_has_entries(&root).expect("inspect empty app data"));
        fs::write(root.join("managed-records.json"), "{}\n").expect("write prior application data");
        assert!(directory_has_entries(&root).expect("inspect stored app data"));
    }

    #[test]
    fn instance_lock_does_not_count_as_prior_application_data() {
        let temp = tempdir().expect("temporary directory");
        let config = temp.path().join("config");
        fs::create_dir_all(&config).expect("create configuration directory");
        fs::write(config.join("instance.lock"), b"").expect("create instance lock");

        assert!(
            !super::directory_has_entries_except(&config, Some("instance.lock"))
                .expect("inspect config directory without lock file")
        );
        fs::write(config.join("user-data"), b"stored").expect("create prior application data");
        assert!(
            super::directory_has_entries_except(&config, Some("instance.lock"))
                .expect("inspect config directory with prior data")
        );
    }

    #[test]
    fn shared_instance_locks_block_exclusive_reset_until_released() {
        let temp = tempdir().expect("temporary directory");
        let path = temp.path().join("instance.lock");
        let first = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open first instance lock");
        let second = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open second instance lock");
        FileExt::lock_shared(&first).expect("lock first instance shared");
        FileExt::lock_shared(&second).expect("lock second instance shared");
        assert_eq!(
            FileExt::try_lock_exclusive(&second)
                .expect_err("another shared instance prevents reset")
                .kind(),
            ErrorKind::WouldBlock
        );
        FileExt::unlock(&first).expect("release first instance lock");
        FileExt::unlock(&second).expect("release second instance lock");
        FileExt::try_lock_exclusive(&second).expect("exclusive reset lock is available");
    }

    #[test]
    fn reset_reads_spec_version_before_malformed_config_content() {
        let temp = tempdir().expect("temporary directory");
        let config = temp.path().join("config.toml");
        let version = crate::core::build_info::PKMGR_SPEC_VERSION;
        fs::write(
            &config,
            format!("spec_version = {version:?}\ndefaults = [\n"),
        )
        .expect("write malformed config with a valid spec version");
        assert_eq!(
            read_spec_version(&config).expect("read spec version"),
            Some(version.to_owned())
        );
    }

    #[cfg(unix)]
    #[test]
    fn reset_does_not_read_spec_version_through_a_symlink() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().expect("temporary directory");
        let target = temp.path().join("external.toml");
        let config = temp.path().join("config.toml");
        fs::write(
            &target,
            format!(
                "spec_version = {:?}\n",
                crate::core::build_info::PKMGR_SPEC_VERSION
            ),
        )
        .expect("write external configuration");
        symlink(&target, &config).expect("link configuration path");

        assert_eq!(read_spec_version(&config).expect("read spec version"), None);
    }

    #[test]
    fn reset_leaves_external_configured_paths_out_of_the_delete_roots() {
        let temp = tempdir().expect("temporary directory");
        let config = temp.path().join("config");
        let data = temp.path().join("external/data");
        let cache = temp.path().join("app/cache");
        let logs = temp.path().join("logs");
        let default_data = temp.path().join("app/data");
        let default_cache = temp.path().join("app/cache");

        let (roots, external) =
            reset_targets(&config, &data, &cache, &logs, &default_data, &default_cache);

        assert!(!roots.contains(&data));
        assert!(roots.contains(&cache));
        assert_eq!(external, [format!("data path {}", data.display())]);
    }

    #[test]
    fn reset_reports_updater_backup_versions_without_following_them() {
        let temp = tempdir().expect("temporary directory");
        let executable = temp.path().join("pkmgr");
        fs::write(temp.path().join(".pkmgr-1.2.3.bak"), b"previous").unwrap();
        fs::write(temp.path().join(".pkmgr-1.2.4.bak"), b"previous").unwrap();
        fs::write(temp.path().join(".pkmgr-not-a-backup"), b"ignore").unwrap();

        assert_eq!(
            updater_backup_versions(&executable),
            Some(vec!["1.2.3".to_owned(), "1.2.4".to_owned()])
        );
    }

    #[test]
    fn reset_clears_app_directories_preserves_protocol_dirs_and_audit_log() {
        let temp = tempdir().expect("temporary directory");
        let config = temp.path().join("config");
        let data = temp.path().join("data");
        let cache = temp.path().join("cache");
        let logs = temp.path().join("logs");
        for root in [&config, &data, &cache, &logs] {
            fs::create_dir_all(root).expect("create application directory");
            fs::write(root.join("remove.me"), b"old state").expect("create old state");
            for name in ["ssl", "tor", "i2p"] {
                fs::create_dir_all(root.join(name)).expect("create preserved protocol directory");
                fs::write(root.join(name).join("key"), b"keep").expect("write preserved file");
            }
        }
        fs::write(config.join("config.toml"), "spec_version = \"old\"\n")
            .expect("write config file to remove last");
        fs::write(config.join("instance.lock"), b"lock").expect("write instance lock");
        fs::write(logs.join("audit.log"), b"keep audit").expect("write audit log");
        fs::write(data.join("nested"), b"remove nested state").expect("write nested state");

        clear_application_directories(
            &[config.clone(), data.clone(), cache.clone(), logs.clone()],
            Some(&config.join("config.toml")),
            Some(&config.join("instance.lock")),
        )
        .expect("clear application state");

        for root in [&config, &data, &cache] {
            assert!(!root.join("remove.me").exists());
            for name in ["ssl", "tor", "i2p"] {
                assert_eq!(fs::read(root.join(name).join("key")).unwrap(), b"keep");
            }
        }
        assert!(!data.join("nested").exists());
        assert!(!config.join("config.toml").exists());
        assert_eq!(fs::read(config.join("instance.lock")).unwrap(), b"lock");
        assert!(!logs.join("remove.me").exists());
        assert_eq!(fs::read(logs.join("audit.log")).unwrap(), b"keep audit");
        for name in ["ssl", "tor", "i2p"] {
            assert_eq!(fs::read(logs.join(name).join("key")).unwrap(), b"keep");
        }
    }

    #[cfg(unix)]
    #[test]
    fn reset_removes_symlinks_without_touching_their_targets() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().expect("temporary directory");
        let root = temp.path().join("data");
        let target = temp.path().join("target");
        fs::create_dir_all(&root).expect("create application directory");
        fs::create_dir_all(&target).expect("create external target");
        fs::write(target.join("keep"), b"keep").expect("write target file");
        symlink(&target, root.join("external")).expect("create directory symlink");

        clear_application_directories(std::slice::from_ref(&root), None, None)
            .expect("clear state");

        assert!(!root.join("external").exists());
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn reset_removes_a_symlink_root_without_inspecting_its_target() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().expect("temporary directory");
        let target = temp.path().join("target");
        let root = temp.path().join("data-link");
        fs::create_dir_all(&target).expect("create target directory");
        fs::create_dir_all(target.join("ssl")).expect("create protocol data");
        fs::write(target.join("keep"), b"keep").expect("write target file");
        symlink(&target, &root).expect("create root symlink");

        clear_application_directories(std::slice::from_ref(&root), None, None)
            .expect("clear state");

        assert!(!root.exists());
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"keep");
        assert!(target.join("ssl").is_dir());
    }
}
