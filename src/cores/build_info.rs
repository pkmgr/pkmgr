use jiff::Timestamp;

pub const VERSION: &str = env!("APP_VERSION");
pub const COMMIT_ID: &str = env!("APP_COMMIT_ID");
pub const BUILD_EPOCH: i64 = match option_env!("APP_BUILD_EPOCH") {
    Some(value) => match parse_epoch(value) {
        Some(epoch) => epoch,
        None => 0,
    },
    None => 0,
};
pub const OFFICIAL_SITE: &str = env!("APP_OFFICIAL_SITE");
pub const INTERNAL_NAME: &str = env!("APP_INTERNAL_NAME");
pub const INTERNAL_ORG: &str = env!("APP_INTERNAL_ORG");

const fn parse_epoch(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut result = 0_i64;
    while index < bytes.len() {
        let digit = bytes[index];
        if digit < b'0' || digit > b'9' {
            return None;
        }
        result = match result.checked_mul(10) {
            Some(value) => value,
            None => return None,
        };
        result = match result.checked_add((digit - b'0') as i64) {
            Some(value) => value,
            None => return None,
        };
        index += 1;
    }
    Some(result)
}

pub fn build_date() -> String {
    timestamp_for_epoch(BUILD_EPOCH)
        .map(|timestamp| timestamp.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_else(|| "N/A".to_owned())
}

pub fn display_build_date() -> String {
    timestamp_for_epoch(BUILD_EPOCH)
        .map(|timestamp| crate::format::datetime(&timestamp))
        .unwrap_or_else(|| "N/A".to_owned())
}

fn timestamp_for_epoch(epoch: i64) -> Option<Timestamp> {
    if epoch <= 0 {
        return None;
    }
    Timestamp::from_second(epoch).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_epoch_parser_rejects_invalid_and_overflowing_values() {
        assert_eq!(parse_epoch("0"), Some(0));
        assert_eq!(parse_epoch("1797190980"), Some(1_797_190_980));
        assert_eq!(parse_epoch(""), Some(0));
        assert_eq!(parse_epoch("-1"), None);
        assert_eq!(parse_epoch("12x"), None);
        assert_eq!(parse_epoch("999999999999999999999999999999"), None);
        assert_eq!(build_date_for_epoch(1), "1970-01-01T00:00:01Z");
        assert_eq!(build_date_for_epoch(0), "N/A");
        assert_eq!(display_build_date_for_epoch(0), "N/A");
        assert!(!display_build_date_for_epoch(1).is_empty());
    }

    fn build_date_for_epoch(epoch: i64) -> String {
        timestamp_for_epoch(epoch)
            .map(|timestamp| timestamp.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
            .unwrap_or_else(|| "N/A".to_owned())
    }

    fn display_build_date_for_epoch(epoch: i64) -> String {
        timestamp_for_epoch(epoch)
            .map(|timestamp| crate::format::datetime(&timestamp))
            .unwrap_or_else(|| "N/A".to_owned())
    }
}
