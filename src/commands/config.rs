use crate::commands::Cli;
use crate::core::config::{Config, merge_missing_config_values};
use crate::ui::output::{Output, OutputFormat};
use crate::ui::theme::ThemeMode;
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use serde_json::{Map as JsonMap, Value as JsonValue};
use std::path::{Path, PathBuf};
use tokio::fs;

#[derive(Debug, Subcommand, Clone)]
pub enum ConfigCommands {
    /// List the effective configuration
    List,
    /// Read an effective configuration value by dotted key
    Get { key: String },
    /// Save a value to the configuration file
    Set { key: String, value: String },
    /// Remove a saved value and restore its default
    Remove { key: String },
    /// Remove the saved configuration file
    Reset,
    /// Select the dark, light, or automatic theme
    Theme,
}

pub async fn execute(
    cmd: ConfigCommands,
    _cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    match cmd {
        ConfigCommands::List => list(config, output),
        ConfigCommands::Get { key } => get(config, &key, output),
        ConfigCommands::Set { key, value } => set(&key, &value, output).await,
        ConfigCommands::Remove { key } => remove(&key, output).await,
        ConfigCommands::Reset => reset(output).await,
        ConfigCommands::Theme => theme(config, output).await,
    }
}

fn list(config: &Config, output: &Output) -> Result<()> {
    let mut value = serde_json::to_value(config).context(crate::common::i18n::text(
        "commands.config.serialize_failed",
    ))?;
    redact_secrets(&mut value, "");
    if output.format == OutputFormat::Json {
        output.print_json(&value)?;
    } else {
        let mut rows = Vec::new();
        flatten_json(&value, "", &mut rows);
        if output.format == OutputFormat::Plain {
            for (key, value) in rows {
                output.info(&crate::common::i18n::text_with(
                    "commands.config.plain_entry",
                    &[("key", &key), ("value", &value)],
                ));
            }
        } else {
            let rows = rows
                .into_iter()
                .map(|(key, value)| vec![key, value])
                .collect::<Vec<_>>();
            let headers = [
                crate::common::i18n::text("commands.config.table.key"),
                crate::common::i18n::text("commands.config.table.value"),
            ];
            output.print_table(&[headers[0].as_str(), headers[1].as_str()], &rows);
        }
    }
    Ok(())
}

fn get(config: &Config, key: &str, output: &Output) -> Result<()> {
    let segments = key_segments(key)?;
    let config_value = toml::Value::try_from(config).context(crate::common::i18n::text(
        "commands.config.serialize_failed",
    ))?;
    let value = value_at(&config_value, &segments).with_context(|| {
        crate::common::i18n::text_with("commands.config.key_not_found", &[("key", key)])
    })?;
    let value = serde_json::to_value(value).context(crate::common::i18n::text(
        "commands.config.serialize_value_failed",
    ))?;
    if output.format == OutputFormat::Json {
        let mut object = JsonMap::new();
        object.insert(key.to_owned(), value);
        output.print_json(&JsonValue::Object(object))?;
    } else {
        let display_value = json_value_text(&value);
        if output.format == OutputFormat::Plain {
            output.info(&crate::common::i18n::text_with(
                "commands.config.plain_entry",
                &[("key", key), ("value", &display_value)],
            ));
        } else {
            let headers = [
                crate::common::i18n::text("commands.config.table.key"),
                crate::common::i18n::text("commands.config.table.value"),
            ];
            output.print_table(
                &[headers[0].as_str(), headers[1].as_str()],
                &[vec![key.to_owned(), display_value]],
            );
        }
    }
    Ok(())
}

async fn set(key: &str, input: &str, output: &Output) -> Result<()> {
    let segments = key_segments(key)?;
    reject_internal_key(&segments)?;
    let defaults = default_config_value()?;
    let default_value = value_at(&defaults, &segments).cloned();
    let expected = default_value
        .clone()
        .or_else(|| is_dynamic_map_key(&segments).then(|| toml::Value::String(String::new())))
        .with_context(|| {
            crate::common::i18n::text_with("commands.config.key_not_in_schema", &[("key", key)])
        })?;
    let value = parse_value(input, &expected).with_context(|| {
        crate::common::i18n::text_with("commands.config.invalid_value", &[("key", key)])
    })?;
    ensure_same_type(&expected, &value, key)?;

    let (path, mut document) = load_persisted_config().await?;
    set_at(&mut document, &segments, value)?;
    validate_document(document.clone())?;
    write_config(&path, &document).await?;
    output.success(&crate::common::i18n::text_with(
        "commands.config.saved_key",
        &[("key", key)],
    ));
    Ok(())
}

async fn remove(key: &str, output: &Output) -> Result<()> {
    let segments = key_segments(key)?;
    reject_internal_key(&segments)?;
    let defaults = default_config_value()?;
    if value_at(&defaults, &segments).is_none() && !is_dynamic_map_key(&segments) {
        bail!(
            "{}",
            crate::common::i18n::text_with("commands.config.key_not_in_schema", &[("key", key)])
        );
    }
    let (path, mut document) = load_persisted_config().await?;
    if remove_at(&mut document, &segments).is_none() {
        bail!(
            "{}",
            crate::common::i18n::text_with("commands.config.key_not_saved", &[("key", key)])
        );
    }

    validate_document(document.clone())?;
    write_config(&path, &document).await?;
    output.success(&crate::common::i18n::text_with(
        "commands.config.removed_key",
        &[("key", key)],
    ));
    Ok(())
}

async fn reset(output: &Output) -> Result<()> {
    let path = config_file_path()?;
    match fs::remove_file(&path).await {
        Ok(()) => output.success(&crate::common::i18n::text("commands.config.reset_success")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            output.info(&crate::common::i18n::text("commands.config.reset_missing"));
        }
        Err(error) => {
            return Err(error).context(crate::common::i18n::text("commands.config.reset_failed"));
        }
    }
    Ok(())
}

async fn theme(config: &Config, output: &Output) -> Result<()> {
    let current = ThemeMode::parse(&config.defaults.theme)?;
    let themes = [ThemeMode::Dark, ThemeMode::Light, ThemeMode::Auto];
    let labels = [
        crate::common::i18n::text("ui.theme.dark"),
        crate::common::i18n::text("ui.theme.light"),
        crate::common::i18n::text("ui.theme.auto"),
    ];
    let current_index = themes
        .iter()
        .position(|theme| *theme == current)
        .unwrap_or(0);
    let selected = output.prompt().select_with_default(
        &crate::common::i18n::text("commands.config.select_theme"),
        &labels,
        current_index,
    )?;
    let selected = themes.get(selected).context(crate::common::i18n::text(
        "commands.config.invalid_theme_selection",
    ))?;
    config.save_theme_setting(selected.as_str()).await?;
    let selected_label = crate::common::i18n::text(match selected {
        ThemeMode::Dark => "ui.theme.dark",
        ThemeMode::Light => "ui.theme.light",
        ThemeMode::Auto => "ui.theme.auto",
    });
    output.success(&crate::common::i18n::text_with(
        "commands.config.theme_set",
        &[("theme", &selected_label)],
    ));
    Ok(())
}

async fn load_persisted_config() -> Result<(PathBuf, toml::Value)> {
    let path = config_file_path()?;
    let value = match fs::read_to_string(&path).await {
        Ok(content) => toml::from_str(&content).with_context(|| {
            crate::common::i18n::text_with(
                "commands.config.parse_failed",
                &[("path", &path.display().to_string())],
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => default_config_value()?,
        Err(error) => {
            return Err(error).context(crate::common::i18n::text("commands.config.read_failed"));
        }
    };
    Ok((path, value))
}

fn config_file_path() -> Result<PathBuf> {
    Ok(Config::get_config_dir()?.join("config.toml"))
}

fn default_config_value() -> Result<toml::Value> {
    toml::Value::try_from(Config::default()).context(crate::common::i18n::text(
        "commands.config.serialize_defaults_failed",
    ))
}

async fn write_config(path: &Path, document: &toml::Value) -> Result<()> {
    let directory = path.parent().context(crate::common::i18n::text(
        "commands.config.path_parent_missing",
    ))?;
    fs::create_dir_all(directory)
        .await
        .context(crate::common::i18n::text(
            "commands.config.create_directory_failed",
        ))?;
    set_private_permissions(directory, 0o700).await?;
    let serialized = toml::to_string_pretty(document).context(crate::common::i18n::text(
        "commands.config.serialize_failed",
    ))?;
    fs::write(path, serialized)
        .await
        .context(crate::common::i18n::text("commands.config.write_failed"))?;
    set_private_permissions(path, 0o600).await?;
    Ok(())
}

#[cfg(unix)]
async fn set_private_permissions(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).await?;
    Ok(())
}

#[cfg(not(unix))]
async fn set_private_permissions(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

fn validate_document(mut document: toml::Value) -> Result<()> {
    merge_missing_config_values(&mut document, default_config_value()?);
    let _: Config = document
        .try_into()
        .context(crate::common::i18n::text("commands.config.schema_mismatch"))?;
    Ok(())
}

fn key_segments(key: &str) -> Result<Vec<&str>> {
    let segments = key.split('.').collect::<Vec<_>>();
    if segments.is_empty() || segments.iter().any(|segment| segment.trim().is_empty()) {
        bail!(
            "{}",
            crate::common::i18n::text("commands.config.key_invalid")
        );
    }
    Ok(segments)
}

fn reject_internal_key(segments: &[&str]) -> Result<()> {
    if segments.first() == Some(&"pkmgr") {
        bail!(
            "{}",
            crate::common::i18n::text("commands.config.internal_key_read_only")
        );
    }
    Ok(())
}

fn is_dynamic_map_key(segments: &[&str]) -> bool {
    segments.len() == 2 && matches!(segments[0], "repositories" | "aliases")
}

fn value_at<'a>(root: &'a toml::Value, segments: &[&str]) -> Option<&'a toml::Value> {
    let mut value = root;
    for segment in segments {
        value = value.as_table()?.get(*segment)?;
    }
    Some(value)
}

fn set_at(root: &mut toml::Value, segments: &[&str], value: toml::Value) -> Result<()> {
    let (last, parents) = segments
        .split_last()
        .context(crate::common::i18n::text("commands.config.key_empty"))?;
    let mut parent = root;
    for segment in parents {
        parent = parent
            .as_table_mut()
            .and_then(|table| table.get_mut(*segment))
            .with_context(|| {
                crate::common::i18n::text_with(
                    "commands.config.parent_not_found",
                    &[("segment", segment)],
                )
            })?;
    }
    let table = parent
        .as_table_mut()
        .context(crate::common::i18n::text("commands.config.key_not_table"))?;
    table.insert((*last).to_owned(), value);
    Ok(())
}

fn remove_at(root: &mut toml::Value, segments: &[&str]) -> Option<toml::Value> {
    let (last, parents) = segments.split_last()?;
    let mut parent = root;
    for segment in parents {
        parent = parent.as_table_mut()?.get_mut(*segment)?;
    }
    parent.as_table_mut()?.remove(*last)
}

fn parse_value(input: &str, expected: &toml::Value) -> Result<toml::Value> {
    let parsed = toml::from_str::<toml::Value>(&format!("value = {input}"))
        .ok()
        .and_then(|table| table.get("value").cloned());
    if let Some(value) = parsed {
        return Ok(value);
    }
    if matches!(expected, toml::Value::String(_)) {
        return Ok(toml::Value::String(input.to_owned()));
    }
    bail!(
        "{}",
        crate::common::i18n::text("commands.config.invalid_toml_value")
    )
}

fn ensure_same_type(expected: &toml::Value, actual: &toml::Value, key: &str) -> Result<()> {
    let expected_type = value_type(expected);
    let actual_type = value_type(actual);
    if expected_type != actual_type {
        bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.config.type_mismatch",
                &[
                    ("key", key),
                    ("expected", expected_type),
                    ("actual", actual_type)
                ]
            )
        );
    }
    Ok(())
}

fn value_type(value: &toml::Value) -> &'static str {
    match value {
        toml::Value::String(_) => "a string",
        toml::Value::Integer(_) => "an integer",
        toml::Value::Float(_) => "a number",
        toml::Value::Boolean(_) => "a boolean",
        toml::Value::Datetime(_) => "a date or time",
        toml::Value::Array(_) => "an array",
        toml::Value::Table(_) => "a table",
    }
}

fn flatten_json(value: &JsonValue, prefix: &str, rows: &mut Vec<(String, String)>) {
    match value {
        JsonValue::Object(object) => {
            for (key, value) in object {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_json(value, &path, rows);
            }
        }
        _ => rows.push((prefix.to_owned(), json_value_text(value))),
    }
}

fn json_value_text(value: &JsonValue) -> String {
    match value {
        JsonValue::String(value) => value.clone(),
        _ => value.to_string(),
    }
}

fn redact_secrets(value: &mut JsonValue, prefix: &str) {
    match value {
        JsonValue::Object(object) => {
            for (key, value) in object {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                let lower = key.to_ascii_lowercase();
                if ["password", "secret", "token", "credential", "api_key"]
                    .iter()
                    .any(|needle| lower.contains(needle))
                {
                    value.clone_from(&JsonValue::String("xxxxx".to_owned()));
                } else if lower == "proxy" {
                    if let Some(proxy) = value.as_str() {
                        value.clone_from(&JsonValue::String(redact_url_credentials(proxy)));
                    }
                } else {
                    redact_secrets(value, &path);
                }
            }
        }
        JsonValue::Array(values) => {
            for value in values {
                redact_secrets(value, prefix);
            }
        }
        _ => {}
    }
}

fn redact_url_credentials(value: &str) -> String {
    let Ok(mut url) = reqwest::Url::parse(value) else {
        return value.to_owned();
    };
    let had_credentials = !url.username().is_empty() || url.password().is_some();
    if !had_credentials {
        return value.to_owned();
    }
    let _ = url.set_username("xxxxx");
    let _ = url.set_password(Some("xxxxx"));
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        default_config_value, ensure_same_type, key_segments, parse_value, remove_at, set_at,
        validate_document, value_at,
    };
    use crate::core::config::{Config, merge_missing_config_values};
    use toml::Value;

    #[test]
    fn dotted_paths_reject_empty_segments() {
        assert_eq!(
            key_segments("defaults.theme").unwrap(),
            ["defaults", "theme"]
        );
        assert!(key_segments("defaults..theme").is_err());
        assert!(key_segments("").is_err());
    }

    #[test]
    fn config_values_parse_as_toml_and_match_schema_types() {
        let expected = Value::Boolean(false);
        let parsed = parse_value("true", &expected).unwrap();
        assert_eq!(parsed, Value::Boolean(true));
        assert!(ensure_same_type(&expected, &parsed, "defaults.auto_fix").is_ok());
        assert!(
            ensure_same_type(
                &expected,
                &Value::String("true".to_owned()),
                "defaults.auto_fix"
            )
            .is_err()
        );
    }

    #[test]
    fn map_values_can_be_removed_without_affecting_siblings() {
        let mut value =
            toml::from_str::<Value>("[aliases]\nfoo = \"bar\"\nbaz = \"qux\"\n").unwrap();
        assert_eq!(
            remove_at(&mut value, &["aliases", "foo"]),
            Some(Value::String("bar".into()))
        );
        assert_eq!(value["aliases"]["baz"], Value::String("qux".into()));
    }

    #[test]
    fn removed_saved_values_remain_absent_and_resolve_to_defaults() {
        let mut stored = default_config_value().expect("default config serializes");
        assert_eq!(
            remove_at(&mut stored, &["defaults", "theme"]),
            Some(Value::String("dark".to_owned()))
        );
        validate_document(stored.clone()).expect("partial config validates");
        assert!(value_at(&stored, &["defaults", "theme"]).is_none());

        merge_missing_config_values(
            &mut stored,
            default_config_value().expect("default config serializes"),
        );
        let effective: Config = stored.try_into().expect("defaulted config deserializes");
        assert_eq!(effective.defaults.theme, "dark");
    }

    #[test]
    fn nested_set_replaces_one_value() {
        let mut value = toml::from_str::<Value>("[defaults]\ntheme = \"dark\"\n").unwrap();
        set_at(
            &mut value,
            &["defaults", "theme"],
            Value::String("light".into()),
        )
        .unwrap();
        assert_eq!(value["defaults"]["theme"], Value::String("light".into()));
    }
}
