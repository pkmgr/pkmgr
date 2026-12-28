use std::time::Duration;

pub fn duration(value: Duration) -> String {
    let seconds = value.as_secs();
    if seconds < 60 {
        return unit(seconds, "seconds");
    }

    let (major, remainder, major_unit, minor_unit) = if seconds < 3_600 {
        (seconds / 60, seconds % 60, "minutes", "seconds")
    } else if seconds < 86_400 {
        (seconds / 3_600, (seconds % 3_600) / 60, "hours", "minutes")
    } else {
        (
            seconds / 86_400,
            (seconds % 86_400) / 3_600,
            "days",
            "hours",
        )
    };

    let first = unit(major, major_unit);
    if remainder == 0 {
        first
    } else {
        format!("{first} {}", unit(remainder, minor_unit))
    }
}

pub fn duration_range(start: Duration, end: Duration) -> String {
    format!("{}–{}", duration(start), duration(end))
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "kilobytes", "megabytes", "gigabytes", "terabytes"];
    if bytes < 1024 {
        return unit(bytes, UNITS[0]);
    }

    let mut value = bytes as f64;
    let mut unit_index = 0;
    while value >= 1024.0 && unit_index < 4 {
        value /= 1024.0;
        unit_index += 1;
    }
    let rounded = (value * 10.0).round() / 10.0;
    let amount = if rounded.fract() == 0.0 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.1}")
    };
    let decimal =
        crate::common::i18n::text_for(locale_language(), "format.numbers.decimal_separator");
    let amount = amount.replace('.', &decimal);
    let amount = localize_digits(&amount, locale_language());
    crate::common::i18n::plural(
        &format!("format.{}", UNITS[unit_index]),
        rounded,
        &[("count", &amount)],
    )
}

pub fn count(value: u64) -> String {
    grouped_count(value, &locale())
}

pub fn quantity(value: u64, unit_key: &str) -> String {
    let unit = unit_key
        .strip_prefix("format.")
        .map(|key| key.split('_').next().unwrap_or(key))
        .unwrap_or(unit_key);
    crate::common::i18n::plural(&format!("format.{unit}"), value as f64, &[])
}

fn grouped_count(value: u64, locale: &str) -> String {
    let separator = grouping_separator(locale.to_owned());
    let digits = value.to_string();
    let mut output = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            output.push(separator);
        }
        output.push(digit);
    }
    localize_digits(&output, crate::common::i18n::language_for(locale))
}

pub fn datetime(value: &jiff::Timestamp) -> String {
    let zoned = (*value).to_zoned_datetime(jiff::tz::TimeZone::system());
    let rendered = zoned.strftime("%B %d, %Y at %H:%M:%S %Z").to_string();
    format_datetime(&rendered, locale_time_language())
}

fn format_datetime(rendered: &str, language: &str) -> String {
    let mut fields = rendered.split_whitespace();
    let (Some(month), Some(day), Some(year), Some(_), Some(time), Some(zone)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return rendered.to_owned();
    };
    let month = translate_month(language, month);
    let pattern = crate::common::i18n::text_for(language, "format.datetime");
    let value = pattern
        .replace("%H:%M:%S", time)
        .replace("%B", &month)
        .replace("%d", day.trim_end_matches(','))
        .replace("%Y", year)
        .replace("%Z", zone);
    localize_digits(&value, language)
}

fn unit(value: u64, name: &str) -> String {
    crate::common::i18n::plural(&format!("format.{name}"), value as f64, &[])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(test)]
enum PluralForm {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

#[cfg(test)]
fn plural_form(language: &str, value: f64) -> PluralForm {
    match crate::common::i18n::plural_category(language, value) {
        "zero" => PluralForm::Zero,
        "one" => PluralForm::One,
        "two" => PluralForm::Two,
        "few" => PluralForm::Few,
        "many" => PluralForm::Many,
        _ => PluralForm::Other,
    }
}

#[cfg(test)]
fn localized_unit(unit: &str, value: f64, language: &str) -> String {
    if !matches!(
        unit,
        "seconds"
            | "minutes"
            | "hours"
            | "days"
            | "bytes"
            | "kilobytes"
            | "megabytes"
            | "gigabytes"
            | "terabytes"
    ) {
        return unit.to_owned();
    }
    let category = crate::common::i18n::plural_category(language, value);
    let message =
        crate::common::i18n::text_for(language, &format!("plurals.format.{unit}.{category}"));
    message.strip_prefix("{count} ").unwrap_or(unit).to_owned()
}

fn locale_language() -> &'static str {
    crate::common::i18n::current_number_language()
}

#[cfg(test)]
fn language_from_locale(locale: &str) -> &'static str {
    crate::common::i18n::language_for(locale)
}

fn locale_time_language() -> &'static str {
    crate::common::i18n::current_time_language()
}

#[cfg(test)]
fn time_language_from_locale(locale: &str) -> &'static str {
    crate::common::i18n::language_for(locale)
}

fn translate_month(language: &str, english: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let Some(index) = MONTHS.iter().position(|month| *month == english) else {
        return english.to_owned();
    };
    crate::common::i18n::text_for(language, &format!("format.months.month_{:02}", index + 1))
}

fn localize_digits(value: &str, language: &str) -> String {
    let digits = crate::common::i18n::text_for(language, "format.digits");
    let digits = digits.chars().collect::<Vec<_>>();
    value
        .chars()
        .map(|character| {
            character
                .to_digit(10)
                .and_then(|digit| digits.get(digit as usize).copied())
                .unwrap_or(character)
        })
        .collect()
}

fn locale() -> String {
    locale_from_environment(&["LC_ALL", "LC_NUMERIC", "LANG"])
        .map(|locale| normalize_locale(Some(locale)))
        .unwrap_or_else(|| crate::common::i18n::current_number_language().to_owned())
}

fn locale_from_environment(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

fn normalize_locale(locale: Option<String>) -> String {
    locale
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "en".to_owned())
        .to_ascii_lowercase()
}

fn grouping_separator(locale: String) -> char {
    let region = locale.split('.').next().unwrap_or(&locale);
    if region.ends_with("_ch") || region.ends_with("-ch") {
        return '\u{2019}';
    }
    let language = locale.split(['_', '-', '.']).next().unwrap_or("en");
    match language {
        "nl" => '.',
        "sv" | "no" | "da" | "fi" => '\u{202f}',
        _ => crate::common::i18n::text_for(
            crate::common::i18n::language_for(&locale),
            "format.numbers.group_separator",
        )
        .chars()
        .next()
        .unwrap_or(','),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_names_are_loaded_from_embedded_translation_keys() {
        assert_eq!(localized_unit("seconds", 1.0, "es"), "segundo");
        assert_eq!(localized_unit("seconds", 2.0, "ru"), "секунды");
        assert_eq!(localized_unit("seconds", 5.0, "ar"), "ثوان");
        assert_eq!(localized_unit("megabytes", 1.0, "en"), "megabyte");
    }

    #[test]
    fn duration_uses_at_most_two_full_units() {
        assert_eq!(duration(Duration::from_secs(1)), "1 second");
        assert_eq!(duration(Duration::from_secs(45)), "45 seconds");
        assert_eq!(duration(Duration::from_secs(185)), "3 minutes 5 seconds");
        assert_eq!(duration(Duration::from_secs(5_400)), "1 hour 30 minutes");
        assert_eq!(duration(Duration::from_secs(93_600)), "1 day 2 hours");
    }

    #[test]
    fn sizes_use_binary_units_and_drop_trailing_decimal_zero() {
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(512), "512 bytes");
        assert_eq!(size(1024), "1 kilobyte");
        assert_eq!(size(2 * 1024 * 1024 + 512 * 1024), "2.5 megabytes");
    }

    #[test]
    fn quantity_uses_shared_locale_count_and_unit_translation() {
        assert_eq!(quantity(1, "format.days_one"), format!("{} day", count(1)));
        assert_eq!(
            quantity(2, "format.days_other"),
            format!("{} days", count(2))
        );
    }

    #[test]
    fn counts_group_digits_for_common_locales() {
        assert_eq!(grouped_count(12_847, "en_US"), "12,847");
        assert_eq!(grouping_separator("de_DE".to_owned()), '.');
        assert_eq!(grouping_separator("fr_FR".to_owned()), '\u{202f}');
    }

    #[test]
    fn translations_apply_language_plural_rules() {
        assert_eq!(localized_unit("seconds", 1.0, "de"), "Sekunde");
        assert_eq!(localized_unit("seconds", 2.0, "ru"), "секунды");
        assert_eq!(localized_unit("seconds", 5.0, "ru"), "секунд");
        assert_eq!(localized_unit("seconds", 2.0, "ar"), "ثانيتان");
        assert_eq!(localized_unit("seconds", 3.0, "uk"), "секунди");
        assert_eq!(localized_unit("seconds", 5.0, "pl"), "sekund");
        assert!(matches!(plural_form("pl", 24.0), PluralForm::Few));
        assert!(matches!(plural_form("ar", 2.0), PluralForm::Two));
    }

    #[test]
    fn plural_rules_cover_slavic_arabic_and_invariant_languages() {
        for (language, value, expected) in [
            ("ru", 1.0, PluralForm::One),
            ("ru", 11.0, PluralForm::Many),
            ("uk", 3.0, PluralForm::Few),
            ("be", 24.0, PluralForm::Few),
            ("pl", 1.0, PluralForm::One),
            ("pl", 5.0, PluralForm::Many),
            ("ar", 0.0, PluralForm::Zero),
            ("ar", 1.0, PluralForm::One),
            ("ar", 2.0, PluralForm::Two),
            ("ar", 7.0, PluralForm::Few),
            ("ar", 15.0, PluralForm::Many),
            ("ar", 101.0, PluralForm::Other),
            ("fr", 1.0, PluralForm::One),
            ("pt", 0.0, PluralForm::One),
            ("ja", 1.0, PluralForm::Other),
            ("en", 1.5, PluralForm::Other),
            ("en", 2.0, PluralForm::Other),
        ] {
            assert!(
                std::mem::discriminant(&plural_form(language, value))
                    == std::mem::discriminant(&expected),
                "{language} {value}"
            );
        }
    }

    #[test]
    fn unit_translations_cover_supported_language_forms() {
        for (language, singular, plural) in [
            ("de", "Sekunde", "Sekunden"),
            ("fr", "seconde", "secondes"),
            ("es", "segundo", "segundos"),
            ("ru", "секунда", "секунды"),
        ] {
            assert_eq!(localized_unit("seconds", 1.0, language), singular);
            assert_eq!(localized_unit("seconds", 2.0, language), plural);
        }
        for (unit_name, one, other) in [
            ("minutes", "Minute", "Minuten"),
            ("hours", "Stunde", "Stunden"),
            ("days", "Tag", "Tage"),
            ("bytes", "Byte", "Bytes"),
            ("kilobytes", "Kilobyte", "Kilobytes"),
            ("megabytes", "Megabyte", "Megabytes"),
            ("gigabytes", "Gigabyte", "Gigabytes"),
            ("terabytes", "Terabyte", "Terabytes"),
        ] {
            assert_eq!(localized_unit(unit_name, 1.0, "de"), one);
            assert_eq!(localized_unit(unit_name, 2.0, "de"), other);
        }
        for unit_name in [
            "minutes",
            "hours",
            "days",
            "bytes",
            "kilobytes",
            "megabytes",
            "gigabytes",
            "terabytes",
        ] {
            assert!(!localized_unit(unit_name, 1.0, "fr").is_empty());
            assert!(!localized_unit(unit_name, 2.0, "fr").is_empty());
        }
        for (unit_name, one, few, many) in [
            ("seconds", "секунда", "секунды", "секунд"),
            ("minutes", "минута", "минуты", "минут"),
            ("hours", "час", "часа", "часов"),
            ("days", "день", "дня", "дней"),
        ] {
            assert_eq!(localized_unit(unit_name, 1.0, "ru"), one);
            assert_eq!(localized_unit(unit_name, 3.0, "ru"), few);
            assert_eq!(localized_unit(unit_name, 5.0, "ru"), many);
        }
        assert_eq!(localized_unit("unknown", 2.0, "en"), "unknown");
    }

    #[test]
    fn localized_units_cover_all_declared_translations() {
        for (language, units) in [
            (
                "de",
                [
                    "Sekunde", "Minute", "Stunde", "Tag", "Byte", "Kilobyte", "Megabyte",
                    "Gigabyte", "Terabyte",
                ],
            ),
            (
                "fr",
                [
                    "seconde",
                    "minute",
                    "heure",
                    "jour",
                    "octet",
                    "kilooctet",
                    "mégaoctet",
                    "gigaoctet",
                    "téraoctet",
                ],
            ),
            (
                "es",
                [
                    "segundo", "minuto", "hora", "día", "byte", "kilobyte", "megabyte", "gigabyte",
                    "terabyte",
                ],
            ),
            (
                "ru",
                [
                    "секунда",
                    "минута",
                    "час",
                    "день",
                    "байт",
                    "килобайт",
                    "мегабайт",
                    "гигабайт",
                    "терабайт",
                ],
            ),
        ] {
            for (unit_name, expected) in [
                "seconds",
                "minutes",
                "hours",
                "days",
                "bytes",
                "kilobytes",
                "megabytes",
                "gigabytes",
                "terabytes",
            ]
            .into_iter()
            .zip(units)
            {
                assert_eq!(
                    localized_unit(unit_name, 1.0, language),
                    expected,
                    "{language} {unit_name}"
                );
            }
        }
        for unit_name in ["seconds", "minutes", "hours", "days"] {
            assert_eq!(
                localized_unit(unit_name, 2.0, "es"),
                match unit_name {
                    "seconds" => "segundos",
                    "minutes" => "minutos",
                    "hours" => "horas",
                    _ => "días",
                }
            );
        }
        for unit_name in ["seconds", "minutes", "hours", "days"] {
            assert_eq!(
                localized_unit(unit_name, 2.0, "ru"),
                match unit_name {
                    "seconds" => "секунды",
                    "minutes" => "минуты",
                    "hours" => "часа",
                    _ => "дня",
                }
            );
        }
    }

    #[test]
    fn month_translation_and_digit_localization_cover_declared_locales() {
        for language in [
            "de", "es", "fr", "it", "pt", "ar", "fa", "bn", "th", "ru", "uk", "be", "pl", "ja",
            "zh", "ko", "en", "unknown",
        ] {
            assert_ne!(translate_month(language, "January"), "");
        }
        assert_eq!(translate_month("unknown", "NotAMonth"), "NotAMonth");
        for (language, expected) in [
            ("ar", "١٢٣"),
            ("fa", "۱۲۳"),
            ("bn", "১২৩"),
            ("th", "๑๒๓"),
            ("en", "123"),
        ] {
            assert_eq!(localize_digits("123", language), expected);
        }
        assert_eq!(grouping_separator("it_IT".to_owned()), '.');
        assert_eq!(grouping_separator("de_ch".to_owned()), '\u{2019}');
        assert_eq!(grouping_separator("en_US".to_owned()), ',');
    }

    #[test]
    fn locale_language_mapping_and_datetime_layouts_cover_supported_locales() {
        assert_eq!(normalize_locale(None), "en");
        assert_eq!(
            normalize_locale(Some("FR_fr.UTF-8".to_owned())),
            "fr_fr.utf-8"
        );
        for (locale, expected) in [
            ("de_DE.UTF-8", "de"),
            ("es_MX", "es"),
            ("fr_FR", "fr"),
            ("ru_RU", "ru"),
            ("uk_UA", "uk"),
            ("be_BY", "be"),
            ("pl_PL", "pl"),
            ("ar_EG", "ar"),
            ("pt_BR", "pt"),
            ("ja_JP", "ja"),
            ("zh_CN", "zh"),
            ("ko_KR", "ko"),
            ("it_IT", "it"),
            ("unknown", "en"),
        ] {
            assert_eq!(language_from_locale(locale), expected);
        }
        for (locale, expected) in [
            ("de_DE.UTF-8", "de"),
            ("es_MX", "es"),
            ("fr_FR", "fr"),
            ("it_IT", "it"),
            ("pt_BR", "pt"),
            ("ar_EG", "ar"),
            ("fa_IR", "fa"),
            ("bn_BD", "bn"),
            ("th_TH", "th"),
            ("ru_RU", "ru"),
            ("uk_UA", "uk"),
            ("be_BY", "be"),
            ("pl_PL", "pl"),
            ("ja_JP", "ja"),
            ("zh_CN", "zh"),
            ("ko_KR", "ko"),
            ("unknown", "en"),
        ] {
            assert_eq!(time_language_from_locale(locale), expected);
        }

        let date = "January 05, 2026 at 14:03:07 UTC";
        for (language, expected) in [
            ("de", "05. Januar 2026 um 14:03:07 UTC"),
            ("es", "05 de enero de 2026 a las 14:03:07 UTC"),
            ("fr", "05 janvier 2026 à 14:03:07 UTC"),
            ("it", "05 gennaio 2026 alle 14:03:07 UTC"),
            ("pt", "05 de janeiro de 2026 às 14:03:07 UTC"),
            ("ar", "٠٥ يناير ٢٠٢٦ في ١٤:٠٣:٠٧ UTC"),
            ("fa", "۰۵ ژانویه ۲۰۲۶، ساعت ۱۴:۰۳:۰۷ UTC"),
            ("bn", "০৫ জানুয়ারি, ২০২৬ এ ১৪:০৩:০৭ UTC"),
            ("th", "๐๕ มกราคม ๒๐๒๖ เวลา ๑๔:๐๓:๐๗ UTC"),
            ("ru", "05 января 2026 г. в 14:03:07 UTC"),
            ("uk", "05 січня 2026 р. о 14:03:07 UTC"),
            ("be", "05 студзеня 2026 г. у 14:03:07 UTC"),
            ("pl", "05 stycznia 2026 14:03:07 UTC"),
            ("ja", "2026年1月05日 14:03:07 UTC"),
            ("zh", "2026年一月05日 14:03:07 UTC"),
            ("ko", "2026년 1월 05일 14:03:07 UTC"),
            ("en", "January 05, 2026 at 14:03:07 UTC"),
        ] {
            assert_eq!(format_datetime(date, language), expected);
        }
        assert_eq!(
            format_datetime("unrecognized date", "en"),
            "unrecognized date"
        );
        assert_eq!(localized_unit("days", 2.0, "en"), "days");
        assert_eq!(localized_unit("terabytes", 2.0, "en"), "terabytes");
        for language in ["it", "pt", "uk", "be", "pl", "ar", "ja", "zh", "ko"] {
            for unit_name in [
                "seconds",
                "minutes",
                "hours",
                "days",
                "bytes",
                "kilobytes",
                "megabytes",
                "gigabytes",
                "terabytes",
            ] {
                assert!(
                    !localized_unit(unit_name, 2.0, language).is_empty(),
                    "{language} {unit_name}"
                );
            }
        }
    }
}
