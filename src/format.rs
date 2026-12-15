use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

pub fn duration(value: Duration) -> String {
    let seconds = value.as_secs();
    if seconds < 60 {
        return unit(seconds, "format.seconds_one", "format.seconds_other");
    }

    let (major, remainder, major_one, major_other, minor_one, minor_other) = if seconds < 3_600 {
        (
            seconds / 60,
            seconds % 60,
            "format.minutes_one",
            "format.minutes_other",
            "format.seconds_one",
            "format.seconds_other",
        )
    } else if seconds < 86_400 {
        (
            seconds / 3_600,
            (seconds % 3_600) / 60,
            "format.hours_one",
            "format.hours_other",
            "format.minutes_one",
            "format.minutes_other",
        )
    } else {
        (
            seconds / 86_400,
            (seconds % 86_400) / 3_600,
            "format.days_one",
            "format.days_other",
            "format.hours_one",
            "format.hours_other",
        )
    };

    let first = unit(major, major_one, major_other);
    if remainder == 0 {
        first
    } else {
        format!("{first} {}", unit(remainder, minor_one, minor_other))
    }
}

pub fn duration_range(start: Duration, end: Duration) -> String {
    format!("{}–{}", duration(start), duration(end))
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = [
        "format.bytes_one",
        "format.kilobytes_one",
        "format.megabytes_one",
        "format.gigabytes_one",
        "format.terabytes_one",
    ];
    if bytes < 1024 {
        return unit(bytes, UNITS[0], "format.bytes_other");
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
    let base = UNITS[unit_index]
        .strip_prefix("format.")
        .and_then(|value| value.strip_suffix("_one"))
        .unwrap_or("bytes");
    let label = localized_unit(base, rounded, locale_language());
    format!("{amount} {label}")
}

pub fn count(value: u64) -> String {
    grouped_count(value, &locale())
}

pub fn quantity(value: u64, unit_key: &str) -> String {
    let unit = unit_key
        .strip_prefix("format.")
        .and_then(|key| {
            key.strip_suffix("_one")
                .or_else(|| key.strip_suffix("_other"))
        })
        .unwrap_or(unit_key);
    format!(
        "{} {}",
        count(value),
        localized_unit(unit, value as f64, locale_language())
    )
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
    output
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
    let day = day.trim_end_matches(',');
    let month = translate_month(language, month);
    let value = match language {
        "de" => format!("{day}. {month} {year} um {time} {zone}"),
        "es" => format!("{day} de {month} de {year} a las {time} {zone}"),
        "fr" => format!("{day} {month} {year} à {time} {zone}"),
        "it" => format!("{day} {month} {year} alle {time} {zone}"),
        "pt" => format!("{day} de {month} de {year} às {time} {zone}"),
        "ar" => format!("{day} {month} {year} في {time} {zone}"),
        "fa" => format!("{day} {month} {year} ساعت {time} {zone}"),
        "bn" => format!("{day} {month}, {year} এ {time} {zone}"),
        "th" => format!("{day} {month} {year} เวลา {time} {zone}"),
        "ru" => format!("{day} {month} {year} г. в {time} {zone}"),
        "uk" => format!("{day} {month} {year} р. о {time} {zone}"),
        "be" => format!("{day} {month} {year} г. у {time} {zone}"),
        "pl" => format!("{day} {month} {year} {time} {zone}"),
        "ja" => format!("{year}年{month}{day}日 {time} {zone}"),
        "zh" => format!("{year}年{month}{day}日 {time} {zone}"),
        "ko" => format!("{year}년 {month} {day}일 {time} {zone}"),
        _ => format!("{month} {day}, {year} at {time} {zone}"),
    };
    localize_digits(&value, language)
}

fn unit(value: u64, singular_key: &str, plural_key: &str) -> String {
    let key = if value == 1 { singular_key } else { plural_key };
    let base = key
        .strip_prefix("format.")
        .and_then(|value| {
            value
                .strip_suffix("_one")
                .or_else(|| value.strip_suffix("_other"))
        })
        .unwrap_or("seconds");
    format!(
        "{} {}",
        count(value),
        localized_unit(base, value as f64, locale_language())
    )
}

#[derive(Clone, Copy)]
enum PluralForm {
    One,
    Two,
    Few,
    Many,
    Other,
}

fn plural_form(language: &str, value: f64) -> PluralForm {
    if value.fract() != 0.0 {
        return PluralForm::Other;
    }
    let value = value as u64;
    match language {
        "ru" | "uk" | "be" => {
            if value % 10 == 1 && value % 100 != 11 {
                PluralForm::One
            } else if (2..=4).contains(&(value % 10)) && !(12..=14).contains(&(value % 100)) {
                PluralForm::Few
            } else {
                PluralForm::Many
            }
        }
        "pl" => {
            if value == 1 {
                PluralForm::One
            } else if (2..=4).contains(&(value % 10)) && !(12..=14).contains(&(value % 100)) {
                PluralForm::Few
            } else {
                PluralForm::Many
            }
        }
        "ar" => match value {
            0 => PluralForm::Many,
            1 => PluralForm::One,
            2 => PluralForm::Two,
            3..=10 => PluralForm::Few,
            _ if (11..=99).contains(&(value % 100)) => PluralForm::Many,
            _ => PluralForm::Other,
        },
        "fr" | "pt" if value <= 1 => PluralForm::One,
        "ja" | "zh" | "ko" => PluralForm::Other,
        _ if value == 1 => PluralForm::One,
        _ => PluralForm::Other,
    }
}

#[derive(Deserialize)]
struct TranslationCatalog {
    format: HashMap<String, String>,
}

fn localized_unit(unit: &str, value: f64, language: &str) -> String {
    let form = match plural_form(language, value) {
        PluralForm::One => "one",
        PluralForm::Two => "two",
        PluralForm::Few => "few",
        PluralForm::Many => "many",
        PluralForm::Other => "other",
    };
    let key = format!("{unit}_{form}");
    let catalogs = translation_catalogs();
    catalogs
        .get(language)
        .and_then(|catalog| catalog.format.get(&key))
        .or_else(|| {
            catalogs
                .get("en")
                .and_then(|catalog| catalog.format.get(&key))
        })
        .or_else(|| {
            catalogs
                .get("en")
                .and_then(|catalog| catalog.format.get(&format!("{unit}_other")))
        })
        .cloned()
        .unwrap_or_else(|| unit.to_owned())
}

fn translation_catalogs() -> &'static HashMap<&'static str, TranslationCatalog> {
    static CATALOGS: OnceLock<HashMap<&'static str, TranslationCatalog>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        [
            ("ar", include_str!("../assets/locales/ar.toml")),
            ("be", include_str!("../assets/locales/be.toml")),
            ("de", include_str!("../assets/locales/de.toml")),
            ("en", include_str!("../assets/locales/en.toml")),
            ("es", include_str!("../assets/locales/es.toml")),
            ("fr", include_str!("../assets/locales/fr.toml")),
            ("it", include_str!("../assets/locales/it.toml")),
            ("ja", include_str!("../assets/locales/ja.toml")),
            ("ko", include_str!("../assets/locales/ko.toml")),
            ("pl", include_str!("../assets/locales/pl.toml")),
            ("pt", include_str!("../assets/locales/pt.toml")),
            ("ru", include_str!("../assets/locales/ru.toml")),
            ("uk", include_str!("../assets/locales/uk.toml")),
            ("zh", include_str!("../assets/locales/zh.toml")),
        ]
        .into_iter()
        .map(|(language, contents)| {
            let catalog =
                toml::from_str(contents).expect("embedded format translation catalog is valid");
            (language, catalog)
        })
        .collect()
    })
}

fn locale_language() -> &'static str {
    language_from_locale(&locale())
}

fn language_from_locale(locale: &str) -> &'static str {
    let locale = locale.to_ascii_lowercase();
    match locale.split(['_', '-', '.']).next().unwrap_or("en") {
        "de" => "de",
        "es" => "es",
        "fr" => "fr",
        "ru" => "ru",
        "uk" => "uk",
        "be" => "be",
        "pl" => "pl",
        "ar" => "ar",
        "pt" => "pt",
        "ja" => "ja",
        "zh" => "zh",
        "ko" => "ko",
        "it" => "it",
        _ => "en",
    }
}

fn locale_time_language() -> &'static str {
    let locale = normalize_locale(locale_from_environment(&["LC_ALL", "LC_TIME", "LANG"]));
    time_language_from_locale(&locale)
}

fn time_language_from_locale(locale: &str) -> &'static str {
    match locale.split(['_', '-', '.']).next().unwrap_or("en") {
        "de" => "de",
        "es" => "es",
        "fr" => "fr",
        "it" => "it",
        "pt" => "pt",
        "ar" => "ar",
        "fa" => "fa",
        "bn" => "bn",
        "th" => "th",
        "ru" => "ru",
        "uk" => "uk",
        "be" => "be",
        "pl" => "pl",
        "ja" => "ja",
        "zh" => "zh",
        "ko" => "ko",
        _ => "en",
    }
}

fn translate_month<'a>(language: &str, english: &'a str) -> &'a str {
    const ENGLISH: [&str; 12] = [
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
    const GERMAN: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    const FRENCH: [&str; 12] = [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ];
    const SPANISH: [&str; 12] = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    const ITALIAN: [&str; 12] = [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ];
    const PORTUGUESE: [&str; 12] = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ];
    const ARABIC: [&str; 12] = [
        "يناير",
        "فبراير",
        "مارس",
        "أبريل",
        "مايو",
        "يونيو",
        "يوليو",
        "أغسطس",
        "سبتمبر",
        "أكتوبر",
        "نوفمبر",
        "ديسمبر",
    ];
    const PERSIAN: [&str; 12] = [
        "ژانویهٔ",
        "فوریه",
        "مارس",
        "آوریل",
        "مه",
        "ژوئن",
        "ژوئیه",
        "اوت",
        "سپتامبر",
        "اکتبر",
        "نوامبر",
        "دسامبر",
    ];
    const BENGALI: [&str; 12] = [
        "জানুয়ারি",
        "ফেব্রুয়ারি",
        "মার্চ",
        "এপ্রিল",
        "মে",
        "জুন",
        "জুলাই",
        "আগস্ট",
        "সেপ্টেম্বর",
        "অক্টোবর",
        "নভেম্বর",
        "ডিসেম্বর",
    ];
    const THAI: [&str; 12] = [
        "มกราคม",
        "กุมภาพันธ์",
        "มีนาคม",
        "เมษายน",
        "พฤษภาคม",
        "มิถุนายน",
        "กรกฎาคม",
        "สิงหาคม",
        "กันยายน",
        "ตุลาคม",
        "พฤศจิกายน",
        "ธันวาคม",
    ];
    const RUSSIAN: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    const UKRAINIAN: [&str; 12] = [
        "січня",
        "лютого",
        "березня",
        "квітня",
        "травня",
        "червня",
        "липня",
        "серпня",
        "вересня",
        "жовтня",
        "листопада",
        "грудня",
    ];
    const BELARUSIAN: [&str; 12] = [
        "студзеня",
        "лютага",
        "сакавіка",
        "красавіка",
        "мая",
        "чэрвеня",
        "ліпеня",
        "жніўня",
        "верасня",
        "кастрычніка",
        "лістапада",
        "снежня",
    ];
    const POLISH: [&str; 12] = [
        "stycznia",
        "lutego",
        "marca",
        "kwietnia",
        "maja",
        "czerwca",
        "lipca",
        "sierpnia",
        "września",
        "października",
        "listopada",
        "grudnia",
    ];
    const JAPANESE: [&str; 12] = [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ];
    const CHINESE: [&str; 12] = [
        "一月",
        "二月",
        "三月",
        "四月",
        "五月",
        "六月",
        "七月",
        "八月",
        "九月",
        "十月",
        "十一月",
        "十二月",
    ];
    const KOREAN: [&str; 12] = [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ];
    let Some(index) = ENGLISH.iter().position(|month| *month == english) else {
        return english;
    };
    match language {
        "de" => GERMAN[index],
        "es" => SPANISH[index],
        "fr" => FRENCH[index],
        "it" => ITALIAN[index],
        "pt" => PORTUGUESE[index],
        "ar" => ARABIC[index],
        "fa" => PERSIAN[index],
        "bn" => BENGALI[index],
        "th" => THAI[index],
        "ru" => RUSSIAN[index],
        "uk" => UKRAINIAN[index],
        "be" => BELARUSIAN[index],
        "pl" => POLISH[index],
        "ja" => JAPANESE[index],
        "zh" => CHINESE[index],
        "ko" => KOREAN[index],
        _ => ENGLISH[index],
    }
}

fn localize_digits(value: &str, language: &str) -> String {
    let digits = match language {
        "ar" => Some(['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩']),
        "fa" => Some(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']),
        "bn" => Some(['০', '১', '২', '৩', '৪', '৫', '৬', '৭', '৮', '৯']),
        "th" => Some(['๐', '๑', '๒', '๓', '๔', '๕', '๖', '๗', '๘', '๙']),
        _ => None,
    };
    let Some(digits) = digits else {
        return value.to_owned();
    };
    value
        .chars()
        .map(|character| {
            character
                .to_digit(10)
                .map_or(character, |digit| digits[digit as usize])
        })
        .collect()
}

fn locale() -> String {
    normalize_locale(locale_from_environment(&["LC_ALL", "LC_NUMERIC", "LANG"]))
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
        "de" | "es" | "it" | "pt" | "nl" => '.',
        "fr" | "ru" | "uk" | "sv" | "no" | "da" | "fi" => '\u{202f}',
        _ => ',',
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
            ("ar", 0.0, PluralForm::Many),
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
            ("fa", "۰۵ ژانویهٔ ۲۰۲۶ ساعت ۱۴:۰۳:۰۷ UTC"),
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
