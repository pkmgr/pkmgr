use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

const SUPPORTED_LANGUAGES: [&str; 17] = [
    "ar", "be", "bn", "de", "en", "es", "fa", "fr", "it", "ja", "ko", "pl", "pt", "ru", "th", "uk",
    "zh",
];

const CATALOG_SOURCES: [(&str, &str); 17] = [
    ("ar", include_str!("locales/ar.json")),
    ("be", include_str!("locales/be.json")),
    ("bn", include_str!("locales/bn.json")),
    ("de", include_str!("locales/de.json")),
    ("en", include_str!("locales/en.json")),
    ("es", include_str!("locales/es.json")),
    ("fa", include_str!("locales/fa.json")),
    ("fr", include_str!("locales/fr.json")),
    ("it", include_str!("locales/it.json")),
    ("ja", include_str!("locales/ja.json")),
    ("ko", include_str!("locales/ko.json")),
    ("pl", include_str!("locales/pl.json")),
    ("pt", include_str!("locales/pt.json")),
    ("ru", include_str!("locales/ru.json")),
    ("th", include_str!("locales/th.json")),
    ("uk", include_str!("locales/uk.json")),
    ("zh", include_str!("locales/zh.json")),
];

static CATALOGS: OnceLock<HashMap<&'static str, Value>> = OnceLock::new();

pub fn current_language() -> &'static str {
    language_from_environment(&["LC_ALL", "LC_MESSAGES", "LANG"])
        .or_else(|| platform_locale().map(|locale| normalize_language(&locale)))
        .unwrap_or("en")
}

pub fn language_for(locale: &str) -> &'static str {
    normalize_language(locale)
}

pub fn current_number_language() -> &'static str {
    language_from_environment(&["LC_ALL", "LC_NUMERIC", "LANG"])
        .or_else(|| platform_locale().map(|locale| normalize_language(&locale)))
        .unwrap_or("en")
}

pub fn current_time_language() -> &'static str {
    language_from_environment(&["LC_ALL", "LC_TIME", "LANG"])
        .or_else(|| platform_locale().map(|locale| normalize_language(&locale)))
        .unwrap_or("en")
}

pub fn text(key: &str) -> String {
    text_for(current_language(), key)
}

pub fn text_with(key: &str, values: &[(&str, &str)]) -> String {
    text_with_for(current_language(), key, values)
}

/// Interpolate a translated message using an explicitly selected locale.
pub fn text_with_for(language: &str, key: &str, values: &[(&str, &str)]) -> String {
    interpolate(&text_for(language, key), values)
}

pub fn text_for(language: &str, key: &str) -> String {
    text_static_for(language, key).to_owned()
}

pub fn text_static(key: &str) -> &'static str {
    text_static_for(current_language(), key)
}

fn text_static_for(language: &str, key: &str) -> &'static str {
    let language = normalize_language(language);
    lookup(language, key)
        .or_else(|| lookup("en", key))
        .unwrap_or_else(|| panic!("missing embedded English localization key: {key}"))
}

pub fn plural(key: &str, count: f64, values: &[(&str, &str)]) -> String {
    let language = current_language();
    let category = plural_category(language, count);
    let catalog_key = format!("plurals.{key}.{category}");
    let count_text = format_number(count, language);
    let count_value = values
        .iter()
        .find(|(name, _)| *name == "count")
        .map_or(count_text.as_str(), |(_, value)| *value);
    let mut arguments = vec![("count", count_value)];
    arguments.extend(values.iter().copied().filter(|(name, _)| *name != "count"));
    let template = lookup(language, &catalog_key)
        .or_else(|| lookup(language, &format!("plurals.{key}.other")))
        .or_else(|| lookup("en", &catalog_key))
        .or_else(|| lookup("en", &format!("plurals.{key}.other")))
        .unwrap_or_else(|| panic!("missing embedded English plural key: {key}"));
    interpolate(template, &arguments)
}

pub fn plural_category(language: &str, value: f64) -> &'static str {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
        return "other";
    }
    let language = normalize_language(language);
    let value = value as u64;
    match language {
        "ar" => match value {
            0 => "zero",
            1 => "one",
            2 => "two",
            _ if (3..=10).contains(&(value % 100)) => "few",
            _ if (11..=99).contains(&(value % 100)) => "many",
            _ => "other",
        },
        "ru" | "uk" | "be" => {
            if value % 10 == 1 && value % 100 != 11 {
                "one"
            } else if (2..=4).contains(&(value % 10)) && !(12..=14).contains(&(value % 100)) {
                "few"
            } else {
                "many"
            }
        }
        "pl" => {
            if value == 1 {
                "one"
            } else if (2..=4).contains(&(value % 10)) && !(12..=14).contains(&(value % 100)) {
                "few"
            } else {
                "many"
            }
        }
        "es" | "it" if value != 0 && value.is_multiple_of(1_000_000) => "many",
        "fr" | "pt" if value != 0 && value.is_multiple_of(1_000_000) => "many",
        "fr" | "pt" if value <= 1 => "one",
        "fa" | "bn" if value <= 1 => "one",
        "ja" | "ko" | "th" | "zh" => "other",
        _ if value == 1 => "one",
        _ => "other",
    }
}

pub fn validate_catalogs() -> Result<(), String> {
    let catalogs = catalogs();
    if catalogs.len() != SUPPORTED_LANGUAGES.len() {
        return Err("embedded locale registry and catalog count differ".to_owned());
    }
    let english = catalogs
        .get("en")
        .ok_or_else(|| "English localization catalog is missing".to_owned())?;
    let english_shape = catalog_shape(english)?;
    for language in SUPPORTED_LANGUAGES {
        let catalog = catalogs
            .get(language)
            .ok_or_else(|| format!("locale catalog is missing: {language}"))?;
        validate_metadata(language, catalog)?;
        let shape = catalog_shape(catalog)?;
        if shape.regular_keys != english_shape.regular_keys {
            return Err(format!("message key set differs from English: {language}"));
        }
        if shape.plural_keys != english_shape.plural_keys {
            return Err(format!(
                "plural message key set differs from English: {language}"
            ));
        }
        for (key, english_placeholders) in &english_shape.placeholders {
            if shape.placeholders.get(key) != Some(english_placeholders) {
                return Err(format!(
                    "placeholder set differs from English: {language}:{key}"
                ));
            }
        }
        for (key, english_placeholders) in &english_shape.plural_placeholders {
            if shape.plural_placeholders.get(key) != Some(english_placeholders) {
                return Err(format!(
                    "plural placeholder set differs from English: {language}:{key}"
                ));
            }
        }
        let declared_categories = catalog["meta"]["plural_categories"]
            .as_array()
            .ok_or_else(|| format!("locale plural categories missing: {language}"))?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        if shape
            .plural_categories
            .values()
            .any(|categories| categories != &declared_categories)
        {
            return Err(format!(
                "plural categories differ from locale metadata: {language}"
            ));
        }
    }
    Ok(())
}

pub fn available_languages() -> &'static [&'static str] {
    &SUPPORTED_LANGUAGES
}

fn catalogs() -> &'static HashMap<&'static str, Value> {
    CATALOGS.get_or_init(|| {
        CATALOG_SOURCES
            .iter()
            .map(|(language, source)| {
                let catalog: Value = serde_json::from_str(source).unwrap_or_else(|error| {
                    panic!("embedded {language} catalog is invalid: {error}")
                });
                (*language, catalog)
            })
            .collect()
    })
}

fn lookup(language: &str, key: &str) -> Option<&'static str> {
    let mut node = catalogs().get(language)?;
    for part in key.split('.') {
        node = node.get(part)?;
    }
    node.as_str()
}

#[cfg(test)]
pub(crate) fn has_catalog_key(language: &str, key: &str) -> bool {
    lookup(normalize_language(language), key).is_some()
}

fn normalize_language(locale: &str) -> &'static str {
    let lowered = locale.trim().to_ascii_lowercase();
    let language = lowered.split(['_', '-', '.']).next().unwrap_or("en");
    SUPPORTED_LANGUAGES
        .iter()
        .copied()
        .find(|supported| *supported == language)
        .unwrap_or("en")
}

fn language_from_environment(names: &[&str]) -> Option<&'static str> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .map(|locale| normalize_language(&locale))
}

#[cfg(windows)]
fn platform_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut buffer = [0_u16; LOCALE_NAME_MAX_LENGTH];
    let written = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    if written <= 1 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..written as usize - 1]))
}

#[cfg(not(windows))]
fn platform_locale() -> Option<String> {
    None
}

fn interpolate(template: &str, values: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        output.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            output.push_str(&rest[open..]);
            return output;
        };
        let name = &after_open[..close];
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            output.push_str(value);
        } else {
            output.push('{');
            output.push_str(name);
            output.push('}');
        }
        rest = &after_open[close + 1..];
    }
    output.push_str(rest);
    output
}

pub fn number(value: f64) -> String {
    format_number(value, current_number_language())
}

pub fn number_for(language: &str, value: f64) -> String {
    format_number(value, normalize_language(language))
}

fn format_number(value: f64, language: &str) -> String {
    let formatted = if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    let decimal = lookup(language, "format.numbers.decimal_separator").unwrap_or(".");
    let group = lookup(language, "format.numbers.group_separator").unwrap_or(",");
    let (whole, fractional) = formatted.split_once('.').unwrap_or((&formatted, ""));
    let mut grouped = String::new();
    for (index, character) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push_str(group);
        }
        grouped.push(character);
    }
    let rendered = if fractional.is_empty() {
        grouped
    } else {
        grouped.push_str(decimal);
        grouped.push_str(fractional);
        grouped
    };
    let digits = lookup(language, "format.digits").unwrap_or("0123456789");
    let digits = digits.chars().collect::<Vec<_>>();
    rendered
        .chars()
        .map(|character| {
            character
                .to_digit(10)
                .and_then(|digit| digits.get(digit as usize).copied())
                .unwrap_or(character)
        })
        .collect()
}

#[derive(Debug)]
struct CatalogShape {
    regular_keys: BTreeSet<String>,
    plural_keys: BTreeSet<String>,
    plural_categories: BTreeMap<String, BTreeSet<String>>,
    placeholders: BTreeMap<String, BTreeSet<String>>,
    plural_placeholders: BTreeMap<String, BTreeSet<String>>,
}

fn catalog_shape(catalog: &Value) -> Result<CatalogShape, String> {
    let mut shape = CatalogShape {
        regular_keys: BTreeSet::new(),
        plural_keys: BTreeSet::new(),
        plural_categories: BTreeMap::new(),
        placeholders: BTreeMap::new(),
        plural_placeholders: BTreeMap::new(),
    };
    let root = catalog
        .as_object()
        .ok_or_else(|| "locale catalog root must be an object".to_owned())?;
    for (name, value) in root {
        if name == "meta" {
            continue;
        }
        if name == "plurals" {
            collect_plural_shape(value, "plurals", &mut shape)?;
        } else {
            collect_regular_shape(value, name, &mut shape)?;
        }
    }
    Ok(shape)
}

fn collect_regular_shape(
    value: &Value,
    path: &str,
    shape: &mut CatalogShape,
) -> Result<(), String> {
    match value {
        Value::String(message) => {
            if message.contains("{count}") {
                return Err(format!(
                    "counted message must use a CLDR plural catalog: {path}"
                ));
            }
            shape.regular_keys.insert(path.to_owned());
            shape
                .placeholders
                .insert(path.to_owned(), placeholders(message));
            Ok(())
        }
        Value::Object(object) if object.is_empty() => {
            Err(format!("locale object must not be empty: {path}"))
        }
        Value::Object(object) => {
            for (name, child) in object {
                collect_regular_shape(child, &format!("{path}.{name}"), shape)?;
            }
            Ok(())
        }
        other => Err(format!(
            "locale message must be a string at {path}, found {}",
            json_type(other)
        )),
    }
}

fn collect_plural_shape(value: &Value, path: &str, shape: &mut CatalogShape) -> Result<(), String> {
    match value {
        Value::Object(object) if !object.is_empty() && object.values().all(Value::is_string) => {
            let categories: BTreeSet<_> = object.keys().cloned().collect();
            if !categories.contains("other") {
                return Err(format!("plural message requires other category: {path}"));
            }
            shape.plural_keys.insert(path.to_owned());
            shape.plural_categories.insert(path.to_owned(), categories);
            let mut common = None;
            for (category, message) in object {
                let message = message.as_str().expect("checked plural message string");
                let names = placeholders(message)
                    .into_iter()
                    .filter(|name| name != "count")
                    .collect::<BTreeSet<_>>();
                if common.as_ref().is_some_and(|expected| expected != &names) {
                    return Err(format!("plural placeholders differ by category: {path}"));
                }
                common = Some(names);
                if !placeholders(message).contains("count") {
                    return Err(format!(
                        "plural message is missing count placeholder: {path}.{category}"
                    ));
                }
            }
            shape
                .plural_placeholders
                .insert(path.to_owned(), common.unwrap_or_default());
            Ok(())
        }
        Value::Object(object) => {
            for (name, child) in object {
                collect_plural_shape(child, &format!("{path}.{name}"), shape)?;
            }
            Ok(())
        }
        _ => Err(format!("plural catalog node must be an object: {path}")),
    }
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn placeholders(message: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = message;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let name = &after_open[..close];
        if !name.is_empty()
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            found.insert(name.to_owned());
        }
        rest = &after_open[close + 1..];
    }
    found
}

fn validate_metadata(language: &str, catalog: &Value) -> Result<(), String> {
    let meta = catalog
        .get("meta")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("locale metadata missing: {language}"))?;
    for field in ["language", "name", "native_name", "direction", "version"] {
        if meta
            .get(field)
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(format!("locale metadata field missing: {language}:{field}"));
        }
    }
    if meta.get("language").and_then(Value::as_str) != Some(language) {
        return Err(format!("locale metadata language mismatch: {language}"));
    }
    if !matches!(
        meta.get("direction").and_then(Value::as_str),
        Some("ltr" | "rtl")
    ) {
        return Err(format!("locale text direction is invalid: {language}"));
    }
    let category_values = meta
        .get("plural_categories")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("locale plural categories missing: {language}"))?;
    let declared_categories = category_values
        .iter()
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| format!("locale plural category is not a string: {language}"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if declared_categories.len() != category_values.len() {
        return Err(format!(
            "locale plural categories contain duplicates: {language}"
        ));
    }
    let required_categories = cldr_categories(language)
        .ok_or_else(|| format!("locale has no CLDR category rule: {language}"))?;
    if declared_categories != required_categories {
        return Err(format!(
            "locale metadata has incorrect CLDR categories: {language}"
        ));
    }
    for key in ["format.date", "format.time", "format.datetime"] {
        if lookup(language, key).is_none_or(str::is_empty) {
            return Err(format!(
                "locale date/time format is missing: {language}:{key}"
            ));
        }
    }
    Ok(())
}

fn cldr_categories(language: &str) -> Option<BTreeSet<&'static str>> {
    let categories: &[&str] = match language {
        "ar" => &["zero", "one", "two", "few", "many", "other"],
        "be" | "pl" | "ru" | "uk" => &["one", "few", "many", "other"],
        "es" | "fr" | "it" | "pt" => &["one", "many", "other"],
        "bn" | "de" | "en" | "fa" => &["one", "other"],
        "ja" | "ko" | "th" | "zh" => &["other"],
        _ => return None,
    };
    Some(categories.iter().copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_has_metadata_and_valid_message_parity() {
        validate_catalogs().expect("embedded localization catalogs must be complete");
    }

    #[test]
    fn locale_registry_preserves_all_supported_languages() {
        assert_eq!(available_languages().len(), 17);
        for language in SUPPORTED_LANGUAGES {
            assert_eq!(normalize_language(language), language);
            let catalog = catalogs().get(language).expect("catalog exists");
            assert_eq!(catalog["meta"]["language"], language);
            assert!(!catalog["meta"]["native_name"].as_str().unwrap().is_empty());
        }
    }

    #[test]
    fn plural_rules_cover_all_declared_locale_categories() {
        for (language, value, category) in [
            ("en", 1.0, "one"),
            ("de", 2.0, "other"),
            ("es", 1_000_000.0, "many"),
            ("fr", 0.0, "one"),
            ("it", 1.0, "one"),
            ("ar", 0.0, "zero"),
            ("ar", 2.0, "two"),
            ("ar", 7.0, "few"),
            ("ar", 20.0, "many"),
            ("ru", 3.0, "few"),
            ("uk", 5.0, "many"),
            ("be", 1.0, "one"),
            ("pl", 2.0, "few"),
            ("fa", 1.0, "one"),
            ("bn", 2.0, "other"),
            ("ja", 1.0, "other"),
            ("ko", 1.0, "other"),
            ("th", 1.0, "other"),
            ("zh", 1.0, "other"),
        ] {
            assert_eq!(
                plural_category(language, value),
                category,
                "{language} {value}"
            );
        }
    }

    #[test]
    fn malformed_catalog_values_are_rejected_with_their_key_path() {
        for (catalog, expected) in [
            (serde_json::json!({"format": {"date": 3}}), "format.date"),
            (serde_json::json!({"format": {"date": {}}}), "format.date"),
        ] {
            let error = match catalog_shape(&catalog) {
                Err(error) => error,
                Ok(_) => panic!("malformed catalog must fail"),
            };
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn counted_messages_require_plural_catalogs_with_locale_categories() {
        let malformed = serde_json::json!({"messages": {"items": "{count} items"}});
        let error = catalog_shape(&malformed).expect_err("flat counted message must fail");
        assert!(error.contains("messages.items"), "{error}");
        validate_catalogs().expect("all embedded counted messages use plural catalogs");
    }

    #[test]
    fn newly_cataloged_iso_profile_and_runtime_errors_interpolate_by_locale() {
        assert_eq!(
            text_with_for(
                "es",
                "messages.iso_downloading",
                &[("distribution", "Debian")],
            ),
            "Descargando ISO: Debian"
        );
        assert_eq!(
            text_with_for(
                "fr",
                "messages.iso_checksum_missing",
                &[("file", "image.iso")],
            ),
            "Aucune somme de contrôle trouvée pour image.iso"
        );
        assert_eq!(
            text_with_for(
                "de",
                "messages.profile_template_not_found",
                &[("name", "server")],
            ),
            "Vorlage „server“ nicht gefunden"
        );
        assert_eq!(
            text_with_for(
                "ru",
                "commands.recovery.failed_to_run_command",
                &[("command", "rpm")],
            ),
            "Не удалось выполнить rpm"
        );
        assert_eq!(
            text_for("es", "domain.doctors.report.export.title"),
            "Informe de salud del sistema pkmgr"
        );
        assert_eq!(
            text_with_for(
                "fr",
                "domain.doctors.report.export.details",
                &[("value", "Détails du contrôle")],
            ),
            "    Détails : Détails du contrôle"
        );
    }

    #[test]
    fn keyed_messages_and_plural_values_interpolate_named_arguments() {
        assert_eq!(
            interpolate(
                "{count} item for {name}",
                &[("count", "2"), ("name", "Sam")]
            ),
            "2 item for Sam"
        );
        assert_eq!(interpolate("Missing {name}", &[]), "Missing {name}");
        assert_eq!(text_for("de", "format.date"), "%d. %B %Y");
        assert_eq!(
            text_with_for("es", "commands.install.success", &[("package", "demo")]),
            "✅ Se instaló demo"
        );
        assert_eq!(
            text_with_for(
                "fr",
                "messages.unknown_export_format",
                &[("format", "yaml")]
            ),
            "Format d’exportation inconnu : yaml"
        );
        assert!(plural("format.seconds", 2.0, &[]).contains("2"));
    }
}
