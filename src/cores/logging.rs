use crate::common::i18n::{text, text_with};
use crate::core::config::{LogConfig, LogTarget};
use anyhow::{Context, Result, bail};
use flate2::Compression;
use flate2::write::GzEncoder;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

static LOGGER: ConfiguredLogger = ConfiguredLogger;
static CONFIGURED: OnceLock<Mutex<Option<LoggerState>>> = OnceLock::new();

#[derive(Clone, Copy)]
enum LogFormat {
    Text,
}

const APPLICATION_LOG_FORMAT: LogFormat = LogFormat::Text;

pub mod event_ids {
    //! Closed registry for operational events that require stable log identifiers.

    /// The application initialized and began handling the requested operation.
    pub const APP_STARTED: &str = "app.started";
    /// The application completed or stopped after an operation failure.
    pub const APP_SHUTDOWN: &str = "app.shutdown";
    /// The process encountered an unrecoverable panic.
    pub const APP_PANIC: &str = "app.panic";
    /// The requested application operation returned an error.
    pub const APP_OPERATION_FAILED: &str = "app.operation_failed";
    /// A configuration boolean value could not be parsed.
    pub const CONFIG_BOOLEAN_INVALID: &str = "config.boolean_invalid";
    /// A configured color value could not be parsed.
    pub const CONFIG_COLOR_INVALID: &str = "config.color_invalid";
    /// The application persisted its configuration.
    pub const CONFIG_SAVED: &str = "config.saved";
    /// The application persisted a profile.
    pub const PROFILE_SAVED: &str = "profile.saved";
    /// The application persisted managed tool records.
    pub const TOOL_STORE_SAVED: &str = "tool_store.saved";
    /// The application added a repository trust configuration.
    pub const SECURITY_REPOSITORY_ADDED: &str = "security.repository_added";
    /// A repository configuration contained an invalid enabled value.
    pub const REPOSITORY_ENABLED_INVALID: &str = "repository.enabled_value_invalid";
    /// The output layer reported a successful operation.
    pub const UI_OUTPUT_SUCCESS: &str = "ui.output_success";
    /// The output layer reported an error.
    pub const UI_OUTPUT_ERROR: &str = "ui.output_error";
    /// The output layer reported a warning.
    pub const UI_OUTPUT_WARNING: &str = "ui.output_warning";
    /// The output layer displayed an informational message.
    pub const UI_OUTPUT_INFO: &str = "ui.output_info";

    /// Every stable event identifier accepted by the structured logger.
    pub const ALL: &[&str] = &[
        APP_STARTED,
        APP_SHUTDOWN,
        APP_PANIC,
        APP_OPERATION_FAILED,
        CONFIG_BOOLEAN_INVALID,
        CONFIG_COLOR_INVALID,
        CONFIG_SAVED,
        PROFILE_SAVED,
        TOOL_STORE_SAVED,
        SECURITY_REPOSITORY_ADDED,
        REPOSITORY_ENABLED_INVALID,
        UI_OUTPUT_SUCCESS,
        UI_OUTPUT_ERROR,
        UI_OUTPUT_WARNING,
        UI_OUTPUT_INFO,
    ];

    /// Return a catalog identifier only when the target is registered.
    pub fn registered(target: &str) -> Option<&'static str> {
        ALL.iter().copied().find(|event_id| *event_id == target)
    }
}

pub fn init(config: &LogConfig) -> Result<()> {
    let state = LoggerState::new(config)?;
    let configured = CONFIGURED.get_or_init(|| Mutex::new(None));
    let mut current = configured
        .lock()
        .map_err(|_| anyhow::anyhow!(text("errors.logging.configuration_lock")))?;
    if current.is_some() {
        return Ok(());
    }
    current.replace(state);
    log::set_logger(&LOGGER)
        .map_err(|_| anyhow::anyhow!(text("errors.logging.register_logger")))?;
    log::set_max_level(parse_level(&config.level)?);
    Ok(())
}

struct ConfiguredLogger;

impl Log for ConfiguredLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        log::max_level() >= metadata.level().to_level_filter()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let Some(configured) = CONFIGURED.get() else {
            return;
        };
        let Ok(mut state) = configured.lock() else {
            return;
        };
        if let Some(state) = state.as_mut()
            && state
                .write(
                    record.level(),
                    &sanitize(&record.args().to_string()),
                    event_ids::registered(record.target()),
                )
                .is_err()
        {
            eprintln!("{}", text("errors.logging.write_log"));
        }
    }

    fn flush(&self) {
        if let Some(configured) = CONFIGURED.get()
            && let Ok(mut state) = configured.lock()
            && let Some(state) = state.as_mut()
        {
            state.flush();
        }
    }
}

struct LoggerState {
    app: LogSink,
    error: LogSink,
    app_level: LevelFilter,
}

impl LoggerState {
    fn new(config: &LogConfig) -> Result<Self> {
        if config.app_log.file == config.error_log.file {
            bail!(text("errors.logging.duplicate_file_names"));
        }
        let directory = platform_log_dir()?;
        create_private_dir(&directory)?;
        create_private_dir(&directory.join("old"))?;
        Ok(Self {
            app: LogSink::new(
                &directory,
                &config.app_log,
                &config.rotate,
                &config.retention,
                config.compress,
            )?,
            error: LogSink::new(
                &directory,
                &config.error_log,
                &config.rotate,
                &config.retention,
                config.compress,
            )?,
            app_level: parse_level(&config.level)?,
        })
    }

    fn write(&mut self, level: Level, message: &str, event_id: Option<&str>) -> Result<()> {
        if level.to_level_filter() <= self.app_level {
            self.app.write(level, message, event_id)?;
        }
        if level == Level::Error {
            self.error.write(level, message, event_id)?;
        }
        Ok(())
    }

    fn flush(&mut self) {
        self.app.flush();
        self.error.flush();
    }
}

struct LogSink {
    path: PathBuf,
    file: Option<File>,
    rotation: Rotation,
    retention: Retention,
    compress: bool,
}

impl LogSink {
    fn new(
        directory: &Path,
        target: &LogTarget,
        inherited_rotate: &str,
        retention: &str,
        compress: bool,
    ) -> Result<Self> {
        let name = Path::new(&target.file)
            .file_name()
            .filter(|name| name.to_string_lossy() == target.file)
            .context(text("errors.logging.file_name_only"))?;
        let path = directory.join(name);
        let rotation = Rotation::parse(target.rotate.as_deref().unwrap_or(inherited_rotate))?;
        let retention = Retention::parse(retention)?;
        Ok(Self {
            file: Some(open_private_file(&path)?),
            path,
            rotation,
            retention,
            compress,
        })
    }

    fn write(&mut self, level: Level, message: &str, event_id: Option<&str>) -> Result<()> {
        if self.rotation.should_rotate(&self.path)? {
            self.rotate()?;
        }
        let timestamp = jiff::Timestamp::now().to_string();
        let message = message.replace(['\r', '\n'], " ");
        let line = match APPLICATION_LOG_FORMAT {
            LogFormat::Text => match event_id {
                Some(event_id) => format!("{timestamp} {level} event_id={event_id} {message}\n"),
                None => format!("{timestamp} {level} {message}\n"),
            },
        };
        self.file
            .as_mut()
            .context(text("errors.logging.file_closed_during_rotation"))?
            .write_all(line.as_bytes())?;
        Ok(())
    }

    fn rotate(&mut self) -> Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
            file.sync_all()?;
        }

        if self.retention == Retention::None {
            fs::remove_file(&self.path)?;
            prune_rotated(&self.path, &self.retention)?;
        } else {
            let stamp = jiff::Timestamp::now().strftime("%Y%m%d%H%M%S");
            let old_directory = self
                .path
                .parent()
                .context(text("errors.logging.missing_parent_directory"))?
                .join("old");
            create_private_dir(&old_directory)?;
            let rotated = old_directory.join(format!(
                "{}.{}.{}",
                self.path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("app.log"),
                stamp,
                uuid::Uuid::new_v4()
            ));
            fs::rename(&self.path, &rotated)?;
            if self.compress {
                compress_file(&rotated)?;
            }
            prune_rotated(&self.path, &self.retention)?;
        }
        self.file = Some(open_private_file(&self.path)?);
        Ok(())
    }

    fn flush(&mut self) {
        if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Rotation {
    age: Option<Duration>,
    size: Option<u64>,
}

impl Rotation {
    fn parse(value: &str) -> Result<Self> {
        let mut rotation = Self::default();
        for option in value.split(',').map(str::trim) {
            let option = option.to_ascii_lowercase();
            match option.as_str() {
                "never" => return Ok(Self::default()),
                "daily" => rotation.age = Some(Duration::from_secs(86_400)),
                "weekly" => rotation.age = Some(Duration::from_secs(604_800)),
                "monthly" => rotation.age = Some(Duration::from_secs(2_592_000)),
                "yearly" => rotation.age = Some(Duration::from_secs(31_536_000)),
                _ if parse_retention_age(&option).is_some() => {
                    rotation.age = Some(Duration::from_secs(
                        parse_retention_age(&option).unwrap_or_default(),
                    ))
                }
                _ if parse_rotation_size(&option).is_some() => {
                    rotation.size = parse_rotation_size(&option)
                }
                _ => bail!(text_with(
                    "errors.logging.invalid_rotation",
                    &[("option", &option)]
                )),
            }
        }
        Ok(rotation)
    }

    fn should_rotate(self, path: &Path) -> Result<bool> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        if self.size.is_some_and(|limit| metadata.len() >= limit) {
            return Ok(true);
        }
        Ok(self.age.is_some_and(|age| {
            metadata
                .modified()
                .ok()
                .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                .is_some_and(|elapsed| elapsed >= age)
        }))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Retention {
    None,
    Count(usize),
    Age(Duration),
    Forever,
}

impl Retention {
    fn parse(value: &str) -> Result<Self> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "0" => Ok(Self::None),
            "forever" => Ok(Self::Forever),
            _ if parse_retention_age(&value).is_some() => Ok(Self::Age(Duration::from_secs(
                parse_retention_age(&value).unwrap_or_default(),
            ))),
            _ => Ok(Self::Count(
                value
                    .parse()
                    .context(text("errors.logging.invalid_retention_count"))?,
            )),
        }
    }
}

fn parse_rotation_size(value: &str) -> Option<u64> {
    let (number, multiplier) = [
        ("gb", 1_073_741_824),
        ("g", 1_073_741_824),
        ("mb", 1_048_576),
        ("m", 1_048_576),
        ("kb", 1_024),
        ("k", 1_024),
    ]
    .into_iter()
    .find_map(|(suffix, multiplier)| {
        value
            .strip_suffix(suffix)
            .map(|number| (number, multiplier))
    })
    .unwrap_or((value, 1_048_576));
    number
        .parse::<u64>()
        .ok()
        .map(|number| number.saturating_mul(multiplier))
}

fn parse_retention_age(value: &str) -> Option<u64> {
    let (number, multiplier) = [
        ("mo", 2_592_000),
        ("s", 1),
        ("m", 60),
        ("h", 3_600),
        ("d", 86_400),
        ("w", 604_800),
        ("y", 31_536_000),
    ]
    .into_iter()
    .find_map(|(suffix, multiplier)| {
        value
            .strip_suffix(suffix)
            .map(|number| (number, multiplier))
    })?;
    number
        .parse::<u64>()
        .ok()
        .map(|number| number.saturating_mul(multiplier))
}

fn prune_rotated(path: &Path, retention: &Retention) -> Result<()> {
    let directory = path
        .parent()
        .context(text("errors.logging.missing_parent_directory"))?;
    let directory = directory.join("old");
    create_private_dir(&directory)?;
    let prefix = format!(
        "{}.",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    );
    let matcher = regex::Regex::new(&format!(
        r"^{}\.\d{{14}}\.[0-9a-f-]{{36}}(?:\.gz)?$",
        regex::escape(&prefix[..prefix.len() - 1])
    ))?;
    let mut backups = fs::read_dir(directory)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| matcher.is_match(&entry.file_name().to_string_lossy()))
        .collect::<Vec<_>>();
    backups.sort_by_key(|entry| {
        entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    });
    match retention {
        Retention::None => {}
        Retention::Forever => return Ok(()),
        Retention::Count(limit) => {
            let remove_count = backups.len().saturating_sub(limit.to_owned());
            for entry in backups.into_iter().take(remove_count) {
                fs::remove_file(entry.path())?;
            }
            return Ok(());
        }
        Retention::Age(max_age) => {
            for entry in backups {
                let expired = entry
                    .metadata()?
                    .modified()?
                    .elapsed()
                    .is_ok_and(|age| age > *max_age);
                if expired {
                    fs::remove_file(entry.path())?;
                }
            }
            return Ok(());
        }
    }
    for entry in backups {
        fs::remove_file(entry.path())?;
    }
    Ok(())
}

fn compress_file(path: &Path) -> Result<()> {
    let output_path = path.with_extension(format!(
        "{}.gz",
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
    ));
    let mut input = File::open(path)?;
    let output = open_private_file(&output_path)?;
    let mut encoder = GzEncoder::new(output, Compression::default());
    let mut buffer = [0; 16 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        encoder.write_all(&buffer[..count])?;
    }
    encoder.finish()?.sync_all()?;
    fs::remove_file(path)?;
    Ok(())
}

fn parse_level(value: &str) -> Result<LevelFilter> {
    match value.to_ascii_lowercase().as_str() {
        "off" => Ok(LevelFilter::Off),
        "error" => Ok(LevelFilter::Error),
        "warn" => Ok(LevelFilter::Warn),
        "info" => Ok(LevelFilter::Info),
        "debug" => Ok(LevelFilter::Debug),
        "trace" => Ok(LevelFilter::Trace),
        _ => bail!(text_with(
            "errors.logging.invalid_level",
            &[("level", value)]
        )),
    }
}

pub(crate) fn platform_log_dir() -> Result<PathBuf> {
    let org = crate::core::build_info::INTERNAL_ORG;
    let name = crate::core::build_info::INTERNAL_NAME;
    #[cfg(target_os = "macos")]
    {
        return Ok(dirs::home_dir()
            .context(text("errors.logging.user_home_directory"))?
            .join("Library")
            .join("Logs")
            .join(org)
            .join(name));
    }
    #[cfg(target_os = "windows")]
    {
        return Ok(dirs::data_local_dir()
            .context(text("errors.logging.local_data_directory"))?
            .join(org)
            .join(name)
            .join("Logs"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let state_root = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| dirs::home_dir().map(|home| home.join(".local").join("state")))
            .context(text("errors.logging.user_state_directory"))?;
        Ok(state_root.join(org).join(name).join("logs"))
    }
}

fn create_private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn open_private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub fn sanitize(message: &str) -> String {
    static SECRET: OnceLock<regex::Regex> = OnceLock::new();
    static URL_AUTH: OnceLock<regex::Regex> = OnceLock::new();
    let secret = SECRET.get_or_init(|| {
        regex::Regex::new(r"(?i)(password|token|secret|api[_-]?key)(\s*[:=]\s*)[^\s&,;]+")
            .expect("static secret-redaction regex")
    });
    let url_auth = URL_AUTH.get_or_init(|| {
        regex::Regex::new(r"([a-z][a-z0-9+.-]*://)[^/@\s]+@").expect("static URL-redaction regex")
    });
    let with_masked_values = secret.replace_all(message, "${1}${2}xxxxx");
    url_auth
        .replace_all(with_masked_values.as_ref(), "${1}xxxxx@")
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        APPLICATION_LOG_FORMAT, LogFormat, LogSink, Retention, Rotation, event_ids, parse_level,
        sanitize,
    };
    use crate::core::config::LogTarget;
    use log::{Level, LevelFilter};
    use std::fs;
    use std::time::Duration;

    #[test]
    fn parses_rotation_policies() {
        let rotation = Rotation::parse("weekly,50MB").expect("valid policy");
        assert_eq!(rotation.age, Some(Duration::from_secs(604_800)));
        assert_eq!(rotation.size, Some(50 * 1_048_576));
        assert_eq!(
            Rotation::parse("1GB").expect("gigabytes").size,
            Some(1_073_741_824)
        );
        assert_eq!(Rotation::parse("2KB").expect("kilobytes").size, Some(2_048));
        assert_eq!(
            Rotation::parse("2h").expect("hours").age,
            Some(Duration::from_secs(7_200))
        );
        assert!(
            Rotation::parse("never")
                .expect("valid policy")
                .age
                .is_none()
        );
        assert!(Rotation::parse("weekly,invalid").is_err());
    }

    #[test]
    fn parses_retention_policies() {
        assert_eq!(
            Retention::parse("0").expect("valid policy"),
            Retention::None
        );
        assert_eq!(
            Retention::parse("4").expect("valid policy"),
            Retention::Count(4)
        );
        assert_eq!(
            Retention::parse("2w").expect("valid policy"),
            Retention::Age(Duration::from_secs(1_209_600))
        );
        assert_eq!(
            Retention::parse("3m").expect("minutes"),
            Retention::Age(Duration::from_secs(180))
        );
        assert_eq!(
            Retention::parse("2mo").expect("months"),
            Retention::Age(Duration::from_secs(5_184_000))
        );
        assert_eq!(
            Retention::parse("4h").expect("hours"),
            Retention::Age(Duration::from_secs(14_400))
        );
        assert_eq!(
            Retention::parse("9s").expect("seconds"),
            Retention::Age(Duration::from_secs(9))
        );
        assert!(Retention::parse("forever").is_ok());
        assert!(Retention::parse("few").is_err());
    }

    #[test]
    fn parses_global_log_levels() {
        assert_eq!(parse_level("warn").expect("valid level"), LevelFilter::Warn);
        assert_eq!(
            parse_level("DEBUG").expect("valid level"),
            LevelFilter::Debug
        );
        assert!(parse_level("verbose").is_err());
    }

    #[test]
    fn redacts_secret_fields_and_url_credentials() {
        let url = ["https://user:", "pass", "word@example.test/path"].concat();
        let message = sanitize(&format!("token=abc123 {url}"));
        assert_eq!(message, "token=xxxxx https://xxxxx@example.test/path");
    }

    #[test]
    fn event_id_catalog_is_closed_unique_and_uses_stable_identifiers() {
        let unique = event_ids::ALL
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), event_ids::ALL.len());
        for event_id in event_ids::ALL {
            assert!(
                !event_id.is_empty()
                    && event_id.split('.').all(|part| !part.is_empty()
                        && part.bytes().all(|byte| byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || byte == b'_')),
                "invalid event identifier {event_id}"
            );
            assert_eq!(event_ids::registered(event_id), Some(*event_id));
        }
        assert_eq!(event_ids::registered("unregistered.event"), None);
        for required in [
            event_ids::APP_STARTED,
            event_ids::APP_SHUTDOWN,
            event_ids::CONFIG_SAVED,
            event_ids::SECURITY_REPOSITORY_ADDED,
            event_ids::PROFILE_SAVED,
            event_ids::TOOL_STORE_SAVED,
        ] {
            assert!(event_ids::ALL.contains(&required));
        }
    }

    #[test]
    fn size_rotation_applies_retention_and_reopens_the_active_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = LogTarget {
            file: "app.log".to_owned(),
            rotate: Some("1MB".to_owned()),
        };
        let mut sink =
            LogSink::new(directory.path(), &target, "never", "1", false).expect("log sink opens");
        fs::write(directory.path().join("app.log"), vec![b'x'; 1_048_576])
            .expect("large log is written");

        sink.write(Level::Info, "after rotation", None)
            .expect("rotation succeeds");
        let backups = fs::read_dir(directory.path().join("old"))
            .expect("log directory reads")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("app.log."))
            .count();

        assert_eq!(backups, 1);
        assert!(
            fs::read_to_string(directory.path().join("app.log"))
                .expect("new log reads")
                .contains("after rotation")
        );
    }

    #[test]
    fn application_log_format_is_constant_text() {
        assert!(matches!(APPLICATION_LOG_FORMAT, LogFormat::Text));
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = LogTarget {
            file: "app.log".to_owned(),
            rotate: None,
        };
        let mut sink =
            LogSink::new(directory.path(), &target, "never", "0", false).expect("log sink opens");
        sink.write(
            Level::Error,
            "line one line two",
            Some(event_ids::APP_OPERATION_FAILED),
        )
        .expect("record writes");
        sink.flush();

        let line = fs::read_to_string(directory.path().join("app.log")).expect("log reads");
        assert!(line.contains("ERROR event_id=app.operation_failed line one line two"));
        assert_eq!(line.lines().count(), 1);
    }

    #[test]
    fn rotation_compresses_old_logs_under_old_directory() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = LogTarget {
            file: "app.log".to_owned(),
            rotate: Some("1MB".to_owned()),
        };
        let mut sink = LogSink::new(directory.path(), &target, "never", "forever", true)
            .expect("log sink opens");
        fs::write(directory.path().join("app.log"), vec![b'x'; 1_048_576])
            .expect("large log is written");
        sink.write(Level::Info, "new active log", None)
            .expect("rotation succeeds");
        let backup = fs::read_dir(directory.path().join("old"))
            .expect("old log directory reads")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|extension| extension == "gz"))
            .expect("rotated file is compressed");
        let mut decoder =
            flate2::read::GzDecoder::new(fs::File::open(backup).expect("backup opens"));
        let mut contents = String::new();
        std::io::Read::read_to_string(&mut decoder, &mut contents).expect("backup decompresses");
        assert_eq!(contents.len(), 1_048_576);
    }
}
