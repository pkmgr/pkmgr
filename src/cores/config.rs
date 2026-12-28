use crate::common::i18n::{text, text_with};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs as std_fs;
use std::io;
use std::path::PathBuf;
use tokio::fs;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub pkmgr: PkmgrConfig,
    pub defaults: Defaults,
    #[serde(default)]
    pub log: LogConfig,
    pub paths: Paths,
    pub network: Network,
    pub security: Security,
    pub repositories: HashMap<String, String>,
    pub aliases: HashMap<String, String>,
    pub language_defaults: LanguageDefaults,
    pub binary_sources: BinarySources,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct LogConfig {
    pub level: String,
    pub rotate: String,
    pub keep: String,
    pub app: LogTarget,
    pub error: ErrorLogTarget,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: "warn".to_owned(),
            rotate: "weekly,50MB".to_owned(),
            keep: "none".to_owned(),
            app: LogTarget::new("app.log"),
            error: ErrorLogTarget::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct LogTarget {
    pub file: String,
    #[serde(rename = "type")]
    pub format: String,
    pub rotate: Option<String>,
    pub compress: bool,
}

impl LogTarget {
    fn new(file: &str) -> Self {
        Self {
            file: file.to_owned(),
            format: "text".to_owned(),
            rotate: None,
            compress: false,
        }
    }
}

impl Default for LogTarget {
    fn default() -> Self {
        Self::new("app.log")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct ErrorLogTarget {
    pub file: String,
    #[serde(rename = "type")]
    pub format: String,
    pub rotate: Option<String>,
    pub compress: bool,
}

impl Default for ErrorLogTarget {
    fn default() -> Self {
        Self {
            file: "error.log".to_owned(),
            format: "text".to_owned(),
            rotate: None,
            compress: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PkmgrConfig {
    pub version: String,
    pub last_update_check: Option<String>,
    pub install_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Defaults {
    pub install_location: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_ui_mode")]
    pub ui_mode: String,
    pub prefer_binary: bool,
    pub allow_prerelease: bool,
    pub parallel_downloads: u32,
    pub parallel_operations: u32,
    pub color_output: String,
    pub emoji_enabled: bool,
    pub progress_style: String,
    pub verbosity: String,
    pub pager: String,
    pub auto_cleanup: bool,
    pub auto_update_check: bool,
    pub confirm_major_updates: bool,
    pub keep_downloads: bool,
    pub use_cache: bool,
    pub auto_fix: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Paths {
    pub cache_dir: String,
    pub data_dir: String,
    pub config_dir: String,
    pub install_dir: String,
    pub iso_dir: String,
    pub temp_dir: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Network {
    pub timeout: u32,
    pub retry_count: u32,
    pub retry_delay: u32,
    pub bandwidth_limit: u64,
    pub proxy: String,
    pub parallel_downloads: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Security {
    pub verify_signatures: bool,
    pub verify_checksums: bool,
    pub allow_untrusted: bool,
    pub keyserver: String,
    pub key_refresh_days: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LanguageDefaults {
    pub php: String,
    pub python: String,
    pub node: String,
    pub ruby: String,
    pub go: String,
    pub rust: String,
    pub java: String,
    pub dotnet: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BinarySources {
    pub prefer_github: bool,
    pub include_prerelease: bool,
    pub asset_preference: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        let config_dir = stable_user_dir("config").unwrap_or_else(|_| {
            PathBuf::from("~/.config")
                .join(crate::core::build_info::INTERNAL_ORG)
                .join(crate::core::build_info::INTERNAL_NAME)
        });
        let data_dir = stable_user_dir("data").unwrap_or_else(|_| {
            PathBuf::from("~/.local/share")
                .join(crate::core::build_info::INTERNAL_ORG)
                .join(crate::core::build_info::INTERNAL_NAME)
        });
        let cache_dir = stable_user_dir("cache").unwrap_or_else(|_| {
            PathBuf::from("~/.cache")
                .join(crate::core::build_info::INTERNAL_ORG)
                .join(crate::core::build_info::INTERNAL_NAME)
        });
        let temp_dir = cache_dir.join("tmp");
        Self {
            pkmgr: PkmgrConfig {
                version: crate::core::build_info::VERSION.to_owned(),
                last_update_check: None,
                install_id: uuid::Uuid::new_v4().to_string(),
            },
            defaults: Defaults {
                install_location: "auto".to_string(),
                theme: default_theme(),
                ui_mode: default_ui_mode(),
                prefer_binary: true,
                allow_prerelease: false,
                parallel_downloads: 4,
                parallel_operations: 2,
                color_output: "auto".to_string(),
                emoji_enabled: true,
                progress_style: "bar".to_string(),
                verbosity: "normal".to_string(),
                pager: "auto".to_string(),
                auto_cleanup: true,
                auto_update_check: true,
                confirm_major_updates: true,
                keep_downloads: false,
                use_cache: true,
                auto_fix: true,
            },
            log: LogConfig::default(),
            paths: Paths {
                cache_dir: cache_dir.display().to_string(),
                data_dir: data_dir.display().to_string(),
                config_dir: config_dir.display().to_string(),
                install_dir: "~/.local".to_string(),
                iso_dir: "~/Downloads/ISOs".to_string(),
                temp_dir: temp_dir.display().to_string(),
            },
            network: Network {
                timeout: 30,
                retry_count: 3,
                retry_delay: 5,
                bandwidth_limit: 0,
                proxy: String::new(),
                parallel_downloads: 4,
            },
            security: Security {
                verify_signatures: true,
                verify_checksums: true,
                allow_untrusted: false,
                keyserver: "hkps://keys.openpgp.org".to_string(),
                key_refresh_days: 30,
            },
            repositories: HashMap::new(),
            aliases: crate::core::assets::default_aliases(),
            language_defaults: LanguageDefaults {
                php: "7.4".to_string(),
                python: "3".to_string(),
                node: "20".to_string(),
                ruby: "3.2".to_string(),
                go: "1.21".to_string(),
                rust: "1.75".to_string(),
                java: "11".to_string(),
                dotnet: "8.0".to_string(),
            },
            binary_sources: BinarySources {
                prefer_github: true,
                include_prerelease: false,
                asset_preference: vec![
                    "static".to_string(),
                    "appimage".to_string(),
                    "archive".to_string(),
                ],
            },
        }
    }
}

fn default_theme() -> String {
    "dark".to_owned()
}

fn default_ui_mode() -> String {
    "auto".to_owned()
}

pub(crate) fn merge_missing_config_values(stored: &mut toml::Value, defaults: toml::Value) {
    if let (toml::Value::Table(stored), toml::Value::Table(defaults)) = (stored, defaults) {
        for (key, default_value) in defaults {
            match stored.get_mut(&key) {
                Some(stored_value) => merge_missing_config_values(stored_value, default_value),
                None => {
                    stored.insert(key, default_value);
                }
            }
        }
    }
}

impl Config {
    pub async fn load() -> Result<Self> {
        migrate_legacy_user_data()?;
        let config_dir = Self::get_config_dir()?;
        let config_file = config_dir.join("config.toml");

        if config_file.exists() {
            let content = fs::read_to_string(&config_file)
                .await
                .context(text("errors.config.read_file"))?;

            let mut stored = toml::from_str::<toml::Value>(&content)
                .context(text("errors.config.parse_file"))?;
            let defaults = toml::Value::try_from(Self::default())
                .context(text("errors.config.serialize_defaults"))?;
            merge_missing_config_values(&mut stored, defaults);
            let mut config: Config = stored
                .try_into()
                .context(text("errors.config.deserialize_merged"))?;
            if config.normalize_legacy_paths() {
                config.save().await?;
            }
            config.apply_environment_overrides()?;
            Ok(config)
        } else {
            // Create default config and save it
            let mut config = Self::default();
            config.save().await?;
            config.apply_environment_overrides()?;
            Ok(config)
        }
    }

    fn apply_environment_overrides(&mut self) -> Result<()> {
        let mut value = toml::Value::try_from(self.clone())
            .context(text("errors.config.prepare_environment_overrides"))?;
        let mut overrides = std::env::vars()
            .filter(|(name, _)| name.starts_with("PKMGR_CONFIG__"))
            .collect::<Vec<_>>();
        for (name, key) in [
            ("PKMGR_UI_MODE", "PKMGR_CONFIG__DEFAULTS__UI_MODE"),
            ("PKMGR_COLOR", "PKMGR_CONFIG__DEFAULTS__COLOR_OUTPUT"),
        ] {
            if !overrides
                .iter()
                .any(|(override_name, _)| override_name == key)
                && let Ok(override_value) = std::env::var(name)
            {
                overrides.push((key.to_owned(), override_value));
            }
        }
        overrides.sort_by(|left, right| left.0.cmp(&right.0));
        apply_environment_overrides(&mut value, overrides.into_iter())?;
        *self = value
            .try_into()
            .context(text("errors.config.apply_environment_overrides"))?;
        Ok(())
    }

    pub async fn save(&self) -> Result<()> {
        let config_dir = Self::get_config_dir()?;
        fs::create_dir_all(&config_dir).await?;
        set_private_dir(&config_dir)?;

        let config_file = config_dir.join("config.toml");
        let content = toml::to_string_pretty(self).context(text("errors.config.serialize"))?;

        fs::write(&config_file, content).await?;
        set_private_file(&config_file)?;
        log::info!(
            target: crate::core::logging::event_ids::CONFIG_SAVED,
            "Configuration saved"
        );
        Ok(())
    }

    pub async fn save_theme_setting(&self, theme: &str) -> Result<()> {
        if !matches!(theme, "dark" | "light" | "auto") {
            anyhow::bail!(text("errors.config.invalid_theme"));
        }
        let config_dir = Self::get_config_dir()?;
        let config_file = config_dir.join("config.toml");
        let content = fs::read_to_string(&config_file)
            .await
            .context(text("errors.config.read_before_theme_save"))?;
        let content = set_theme_in_config(&content, theme)?;
        fs::write(&config_file, content)
            .await
            .context(text("errors.config.save_theme"))?;
        set_private_file(&config_file)?;
        log::info!(
            target: crate::core::logging::event_ids::CONFIG_SAVED,
            "Configuration saved"
        );
        Ok(())
    }

    pub fn get_config_dir() -> Result<PathBuf> {
        stable_user_dir("config")
    }

    pub fn default_data_dir() -> Result<PathBuf> {
        stable_user_dir("data")
    }

    pub fn get_cache_dir(&self) -> Result<PathBuf> {
        let path = shellexpand::tilde(&self.paths.cache_dir).to_string();
        Ok(PathBuf::from(path))
    }

    pub fn get_data_dir(&self) -> Result<PathBuf> {
        let path = shellexpand::tilde(&self.paths.data_dir).to_string();
        Ok(PathBuf::from(path))
    }

    pub fn get_temp_dir(&self) -> Result<PathBuf> {
        let path = shellexpand::tilde(&self.paths.temp_dir).to_string();
        Ok(PathBuf::from(path))
    }

    pub fn get_install_dir(&self) -> Result<PathBuf> {
        let path = shellexpand::tilde(&self.paths.install_dir).to_string();
        Ok(PathBuf::from(path))
    }

    pub fn get_iso_dir(&self) -> Result<PathBuf> {
        let path = shellexpand::tilde(&self.paths.iso_dir).to_string();
        Ok(PathBuf::from(path))
    }

    pub fn resolve_alias(&self, command: &str) -> String {
        self.aliases
            .get(command)
            .cloned()
            .unwrap_or_else(|| command.to_string())
    }

    fn normalize_legacy_paths(&mut self) -> bool {
        let defaults = Self::default();
        let mut changed = false;
        for (current, old, new) in [
            (
                &mut self.paths.config_dir,
                "~/.config/pkmgr",
                &defaults.paths.config_dir,
            ),
            (
                &mut self.paths.data_dir,
                "~/.local/share/pkmgr",
                &defaults.paths.data_dir,
            ),
            (
                &mut self.paths.cache_dir,
                "~/.cache/pkmgr",
                &defaults.paths.cache_dir,
            ),
            (
                &mut self.paths.temp_dir,
                "/tmp/pkmgr",
                &defaults.paths.temp_dir,
            ),
        ] {
            if current == old {
                current.clone_from(new);
                changed = true;
            }
        }
        changed
    }
}

fn stable_user_dir(kind: &str) -> Result<PathBuf> {
    let mut path = match kind {
        "config" => dirs::config_dir(),
        "data" => dirs::data_local_dir(),
        "cache" => dirs::cache_dir(),
        _ => None,
    }
    .context(text("errors.config.user_directory"))?;
    path.push(crate::core::build_info::INTERNAL_ORG);
    path.push(crate::core::build_info::INTERNAL_NAME);

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    path.push(kind);

    Ok(path)
}

fn migrate_legacy_user_data() -> Result<()> {
    let Some(home) = dirs::home_dir() else {
        return Ok(());
    };
    let data_dir = stable_user_dir("data")?;
    let marker = data_dir.join(".legacy-migration-v1");
    if marker.exists() {
        return Ok(());
    }
    let legacy_config = home.join(".config/pkmgr");
    let legacy_data = home.join(".local/share/pkmgr");
    copy_legacy_tree(&legacy_config, &stable_user_dir("config")?)?;
    copy_legacy_tree(&legacy_data, &data_dir)?;
    std_fs::create_dir_all(&data_dir)?;
    std_fs::write(&marker, b"migrated\n")?;
    set_private_dir(&data_dir)?;
    set_private_file(&marker)?;
    Ok(())
}

fn copy_legacy_tree(source: &std::path::Path, target: &std::path::Path) -> io::Result<()> {
    let source_type = match std_fs::symlink_metadata(source) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !source_type.is_dir() {
        return Ok(());
    }
    std_fs::create_dir_all(target)?;
    set_private_dir(target).map_err(io::Error::other)?;

    for entry in std_fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        if from == target || from.starts_with(target) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let to = target.join(entry.file_name());
        if file_type.is_dir() {
            copy_legacy_tree(&from, &to)?;
        } else if file_type.is_file() && !to.exists() {
            std_fs::copy(&from, &to)?;
            set_private_file(&to).map_err(io::Error::other)?;
        }
    }
    Ok(())
}

pub(crate) fn set_private_dir(path: &std::path::Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std_fs::set_permissions(path, std_fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn set_theme_in_config(content: &str, theme: &str) -> Result<String> {
    let mut config: toml::Value =
        toml::from_str(content).context(text("errors.config.parse_file"))?;
    let defaults = config
        .get_mut("defaults")
        .and_then(toml::Value::as_table_mut)
        .context(text("errors.config.missing_defaults"))?;
    defaults.insert("theme".to_owned(), toml::Value::String(theme.to_owned()));
    toml::to_string_pretty(&config).context(text("errors.config.serialize_updated"))
}

pub(crate) fn set_private_file(path: &std::path::Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std_fs::set_permissions(path, std_fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn apply_environment_overrides(
    config: &mut toml::Value,
    overrides: impl Iterator<Item = (String, String)>,
) -> Result<()> {
    for (name, raw_value) in overrides {
        let path = name
            .strip_prefix("PKMGR_CONFIG__")
            .with_context(|| {
                text_with(
                    "errors.config.invalid_environment_variable",
                    &[("name", &name)],
                )
            })?
            .split("__")
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>();
        let (key, parents) = path.split_last().with_context(|| {
            text_with(
                "errors.config.invalid_environment_variable",
                &[("name", &name)],
            )
        })?;
        let mut parent = &mut *config;
        for segment in parents {
            parent = parent
                .as_table_mut()
                .and_then(|table| table.get_mut(segment))
                .with_context(|| text_with("errors.config.unknown_key", &[("name", &name)]))?;
        }
        let target = parent
            .as_table_mut()
            .and_then(|table| table.get_mut(key))
            .with_context(|| text_with("errors.config.unknown_key", &[("name", &name)]))?;
        let converted = match target {
            toml::Value::String(_) => toml::Value::String(raw_value),
            toml::Value::Boolean(_) if raw_value.trim().is_empty() => continue,
            toml::Value::Boolean(_) => match crate::core::boolean::parse(&raw_value) {
                Some(value) => toml::Value::Boolean(value),
                None => {
                    log::warn!(
                        target: crate::core::logging::event_ids::CONFIG_BOOLEAN_INVALID,
                        "Ignoring unrecognized boolean value for {name}"
                    );
                    continue;
                }
            },
            toml::Value::Integer(_) => {
                toml::Value::Integer(raw_value.parse().with_context(|| {
                    text_with("errors.config.invalid_integer", &[("name", &name)])
                })?)
            }
            toml::Value::Float(_) => {
                toml::Value::Float(raw_value.parse().with_context(|| {
                    text_with("errors.config.invalid_number", &[("name", &name)])
                })?)
            }
            toml::Value::Array(_) => toml::Value::Array(
                raw_value
                    .split(',')
                    .map(|item| toml::Value::String(item.trim().to_owned()))
                    .collect(),
            ),
            _ => anyhow::bail!(text_with(
                "errors.config.unsupported_value",
                &[("name", &name)],
            )),
        };
        target.clone_from(&converted);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_include_aliases_security_and_language_versions() {
        let config = Config::default();

        assert_eq!(config.resolve_alias("i"), "install");
        assert_eq!(config.resolve_alias("rm"), "remove");
        assert_eq!(config.resolve_alias("unknown"), "unknown");
        assert!(config.security.verify_signatures);
        assert!(config.security.verify_checksums);
        assert!(!config.security.allow_untrusted);
        assert_eq!(config.log.app.file, "app.log");
        assert_eq!(config.log.error.file, "error.log");
        assert_eq!(config.log.rotate, "weekly,50MB");
        assert_eq!(config.language_defaults.python, "3");
        assert_eq!(config.language_defaults.node, "20");
    }

    #[test]
    fn environment_overrides_update_typed_nested_configuration_values() {
        let mut value = toml::Value::try_from(Config::default()).expect("config serializes");
        apply_environment_overrides(
            &mut value,
            [
                (
                    "PKMGR_CONFIG__DEFAULTS__ALLOW_PRERELEASE".to_owned(),
                    "yes".to_owned(),
                ),
                ("PKMGR_CONFIG__NETWORK__TIMEOUT".to_owned(), "60".to_owned()),
                (
                    "PKMGR_CONFIG__BINARY_SOURCES__ASSET_PREFERENCE".to_owned(),
                    "archive,static".to_owned(),
                ),
            ]
            .into_iter(),
        )
        .expect("environment values apply");
        let config: Config = value.try_into().expect("overridden config parses");

        assert!(config.defaults.allow_prerelease);
        assert_eq!(config.network.timeout, 60);
        assert_eq!(
            config.binary_sources.asset_preference,
            ["archive", "static"]
        );
    }

    #[test]
    fn environment_boolean_overrides_accept_shared_words_and_ignore_unknown_values() {
        let mut value = toml::Value::try_from(Config::default()).expect("config serializes");
        apply_environment_overrides(
            &mut value,
            [
                (
                    "PKMGR_CONFIG__DEFAULTS__ALLOW_PRERELEASE".to_owned(),
                    "  OKAY  ".to_owned(),
                ),
                (
                    "PKMGR_CONFIG__DEFAULTS__AUTO_UPDATE_CHECK".to_owned(),
                    "maybe".to_owned(),
                ),
            ]
            .into_iter(),
        )
        .expect("unknown boolean uses the default");
        let config: Config = value.try_into().expect("overridden config parses");

        assert!(config.defaults.allow_prerelease);
        assert!(config.defaults.auto_update_check);
    }

    #[test]
    fn environment_overrides_reject_invalid_typed_values() {
        let mut value = toml::Value::try_from(Config::default()).expect("config serializes");
        let error = apply_environment_overrides(
            &mut value,
            [(
                "PKMGR_CONFIG__NETWORK__TIMEOUT".to_owned(),
                "slow".to_owned(),
            )]
            .into_iter(),
        )
        .expect_err("invalid integer is rejected");

        assert!(error.to_string().contains("PKMGR_CONFIG__NETWORK__TIMEOUT"));
    }

    #[test]
    fn config_serialization_round_trips_defaults() {
        let config = Config::default();
        let serialized = toml::to_string(&config).expect("config serializes");
        let parsed: Config = toml::from_str(&serialized).expect("config parses");

        assert_eq!(parsed.pkmgr.install_id, config.pkmgr.install_id);
        assert_eq!(parsed.defaults.theme, config.defaults.theme);
        assert_eq!(parsed.defaults.ui_mode, config.defaults.ui_mode);
        assert_eq!(parsed.paths.cache_dir, config.paths.cache_dir);
        assert_eq!(parsed.binary_sources.asset_preference.len(), 3);
    }

    #[test]
    fn theme_setting_updates_only_the_theme_value() {
        let mut config = Config::default();
        config.defaults.theme = "dark".to_owned();
        config.defaults.ui_mode = "tui".to_owned();
        let serialized = toml::to_string(&config).expect("config serializes");

        let updated = set_theme_in_config(&serialized, "light").expect("theme updates");
        let parsed: Config = toml::from_str(&updated).expect("updated config parses");

        assert_eq!(parsed.defaults.theme, "light");
        assert_eq!(parsed.defaults.ui_mode, "tui");
    }

    #[test]
    fn existing_config_without_ui_mode_defaults_to_auto() {
        let config = Config::default();
        let serialized = toml::to_string(&config).expect("config serializes");
        let serialized = serialized.replace("ui_mode = \"auto\"\n", "");
        let parsed: Config = toml::from_str(&serialized).expect("legacy config parses");

        assert_eq!(parsed.defaults.ui_mode, "auto");
    }

    #[test]
    fn existing_config_without_logging_defaults_to_standard_logs() {
        let config = Config::default();
        let mut value = toml::Value::try_from(config).expect("config serializes");
        value
            .as_table_mut()
            .expect("config is a table")
            .remove("log");
        let parsed: Config = toml::from_str(&toml::to_string(&value).expect("TOML serializes"))
            .expect("legacy config parses");

        assert_eq!(parsed.log.app.file, "app.log");
        assert_eq!(parsed.log.error.file, "error.log");
        assert_eq!(parsed.log.level, "warn");
    }

    #[test]
    fn removed_required_values_are_filled_from_defaults() {
        let defaults = Config::default();
        let mut stored = toml::Value::try_from(defaults.clone()).expect("config serializes");
        let root = stored.as_table_mut().expect("config is a table");
        root.remove("security");
        root.get_mut("defaults")
            .and_then(toml::Value::as_table_mut)
            .expect("defaults is a table")
            .remove("theme");

        let default_value = toml::Value::try_from(defaults).expect("default config serializes");
        merge_missing_config_values(&mut stored, default_value);
        let parsed: Config = stored.try_into().expect("merged config deserializes");

        assert!(parsed.security.verify_checksums);
        assert_eq!(parsed.defaults.theme, "dark");
    }

    #[test]
    fn partial_log_targets_keep_their_distinct_default_names() {
        let mut value = toml::Value::try_from(Config::default()).expect("config serializes");
        let log = value
            .as_table_mut()
            .expect("config is a table")
            .get_mut("log")
            .and_then(toml::Value::as_table_mut)
            .expect("log is a table");
        log.get_mut("app")
            .and_then(toml::Value::as_table_mut)
            .expect("app log is a table")
            .remove("file");
        log.get_mut("error")
            .and_then(toml::Value::as_table_mut)
            .expect("error log is a table")
            .remove("file");
        let parsed: Config = toml::from_str(&toml::to_string(&value).expect("TOML serializes"))
            .expect("partial targets parse");

        assert_eq!(parsed.log.app.file, "app.log");
        assert_eq!(parsed.log.error.file, "error.log");
    }

    #[test]
    fn legacy_paths_are_replaced_once() {
        let mut config = Config::default();
        config.paths.config_dir = "~/.config/pkmgr".to_owned();
        config.paths.data_dir = "~/.local/share/pkmgr".to_owned();
        config.paths.cache_dir = "~/.cache/pkmgr".to_owned();
        config.paths.temp_dir = "/tmp/pkmgr".to_owned();

        assert!(config.normalize_legacy_paths());
        assert_ne!(config.paths.config_dir, "~/.config/pkmgr");
        assert_ne!(config.paths.data_dir, "~/.local/share/pkmgr");
        assert_ne!(config.paths.cache_dir, "~/.cache/pkmgr");
        assert_ne!(config.paths.temp_dir, "/tmp/pkmgr");
        assert!(!config.normalize_legacy_paths());
    }

    #[test]
    fn path_accessors_expand_only_the_configured_path() {
        let mut config = Config::default();
        config.paths.cache_dir = "relative/cache".to_owned();
        config.paths.data_dir = "relative/data".to_owned();
        config.paths.temp_dir = "relative/tmp".to_owned();
        config.paths.install_dir = "relative/install".to_owned();
        config.paths.iso_dir = "relative/isos".to_owned();

        assert_eq!(
            config.get_cache_dir().unwrap(),
            PathBuf::from("relative/cache")
        );
        assert_eq!(
            config.get_data_dir().unwrap(),
            PathBuf::from("relative/data")
        );
        assert_eq!(
            config.get_temp_dir().unwrap(),
            PathBuf::from("relative/tmp")
        );
        assert_eq!(
            config.get_install_dir().unwrap(),
            PathBuf::from("relative/install")
        );
        assert_eq!(
            config.get_iso_dir().unwrap(),
            PathBuf::from("relative/isos")
        );
    }

    #[test]
    fn legacy_copy_ignores_missing_source_and_non_directory_source() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let missing = temp.path().join("missing");
        let file = temp.path().join("file");
        let missing_target = temp.path().join("missing-target");
        let file_target = temp.path().join("file-target");
        std_fs::write(&file, "not a directory").expect("source file");

        copy_legacy_tree(&missing, &missing_target).expect("missing source is harmless");
        copy_legacy_tree(&file, &file_target).expect("non-directory source is ignored");

        assert!(!missing_target.exists());
        assert!(!file_target.exists());
    }

    #[test]
    fn legacy_copy_recurses_and_preserves_existing_files() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let source = temp.path().join("legacy");
        let target = temp.path().join("current");
        std_fs::create_dir_all(source.join("nested")).expect("source directory");
        std_fs::create_dir_all(&target).expect("target directory");
        std_fs::write(source.join("nested/config.toml"), "legacy").expect("legacy file");
        std_fs::write(source.join("preserve.toml"), "old").expect("legacy file");
        std_fs::write(target.join("preserve.toml"), "current").expect("current file");

        copy_legacy_tree(&source, &target).expect("copy legacy tree");

        assert_eq!(
            std_fs::read_to_string(target.join("nested/config.toml")).unwrap(),
            "legacy"
        );
        assert_eq!(
            std_fs::read_to_string(target.join("preserve.toml")).unwrap(),
            "current"
        );
    }

    #[cfg(unix)]
    #[test]
    fn legacy_copy_skips_symlinks() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().expect("temporary directory");
        let source = temp.path().join("legacy");
        let target = temp.path().join("current");
        std_fs::create_dir_all(&source).expect("source directory");
        std_fs::write(temp.path().join("outside"), "outside").expect("outside file");
        symlink(temp.path().join("outside"), source.join("link")).expect("source symlink");

        copy_legacy_tree(&source, &target).expect("copy legacy tree");

        assert!(!target.join("link").exists());
    }

    #[cfg(unix)]
    #[test]
    fn private_permissions_are_applied_to_temp_paths() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temporary directory");
        let directory = temp.path().join("private");
        let file = directory.join("config.toml");
        std_fs::create_dir(&directory).expect("private directory");
        std_fs::write(&file, "config").expect("private file");

        set_private_dir(&directory).expect("restrict directory permissions");
        set_private_file(&file).expect("restrict file permissions");

        assert_eq!(
            std_fs::metadata(directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std_fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
