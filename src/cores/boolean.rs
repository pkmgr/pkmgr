pub const TRUTHY_WORDS: &[&str] = &[
    "1",
    "y",
    "t",
    "yes",
    "true",
    "on",
    "ok",
    "okay",
    "enable",
    "enabled",
    "yep",
    "yup",
    "yeah",
    "ja",
    "aye",
    "si",
    "oui",
    "da",
    "hai",
    "affirmative",
    "accept",
    "allow",
    "grant",
    "agree",
    "approve",
    "confirm",
    "permit",
    "include",
    "active",
    "sure",
    "totally",
    "always",
];

pub const FALSEY_WORDS: &[&str] = &[
    "0", "n", "f", "no", "false", "off", "disable", "disabled", "nope", "nah", "nay", "nee", "nix",
    "nein", "non", "niet", "iie", "lie", "negative", "reject", "block", "revoke", "deny",
    "disagree", "decline", "cancel", "forbid", "exclude", "inactive", "noway", "never", "none",
];

/// Parses the boolean words accepted by the project configuration contract.
pub fn parse(value: &str) -> Option<bool> {
    let normalized = value.trim().to_ascii_lowercase();
    if TRUTHY_WORDS.contains(&normalized.as_str()) {
        Some(true)
    } else if FALSEY_WORDS.contains(&normalized.as_str()) {
        Some(false)
    } else {
        None
    }
}

/// Returns whether a value is an accepted truthy word.
pub fn is_truthy(value: &str) -> bool {
    parse(value) == Some(true)
}

/// Returns whether a value is an accepted falsey word.
pub fn is_falsey(value: &str) -> bool {
    parse(value) == Some(false)
}

#[cfg(test)]
mod tests {
    use super::{FALSEY_WORDS, TRUTHY_WORDS, is_falsey, is_truthy, parse};

    #[test]
    fn parses_every_specified_truthy_and_falsey_word() {
        for word in TRUTHY_WORDS {
            assert_eq!(parse(word), Some(true), "truthy word {word:?}");
            assert!(is_truthy(&format!(" {} ", word.to_ascii_uppercase())));
        }
        for word in FALSEY_WORDS {
            assert_eq!(parse(word), Some(false), "falsey word {word:?}");
            assert!(is_falsey(&format!(" {} ", word.to_ascii_uppercase())));
        }

        assert_eq!(parse("maybe"), None);
        assert_eq!(parse(""), None);
        assert!(!is_truthy("maybe"));
        assert!(!is_falsey("maybe"));
    }
}
