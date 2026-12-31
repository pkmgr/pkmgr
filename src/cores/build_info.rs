use jiff::Timestamp;

pub const VERSION: &str = env!("APP_VERSION");
pub const TEMPLATE_VERSION: &str = env!("APP_TEMPLATE_VERSION");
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
    use jiff::civil::{Date, DateTime, Time};

    fn utc_datetime_for_epoch(epoch: i64) -> Option<DateTime> {
        let day = epoch.div_euclid(86_400);
        let second = epoch.rem_euclid(86_400);
        let date = Date::new(1970, 1, 1)
            .ok()?
            .checked_add(jiff::Span::new().days(day))
            .ok()?;
        let time = Time::new(
            (second / 3_600) as i8,
            ((second % 3_600) / 60) as i8,
            (second % 60) as i8,
            0,
        )
        .ok()?;
        Some(date.to_datetime(time))
    }

    #[test]
    fn unix_timestamp_round_trips_required_64_bit_epoch_values() {
        for (epoch, expected) in [
            (2_147_483_647_i64, "2038-01-19T03:14:07Z"),
            (2_147_483_648_i64, "2038-01-19T03:14:08Z"),
            (2_208_988_800_i64, "2040-01-01T00:00:00Z"),
            (253_402_207_200_i64, "9999-12-30T22:00:00Z"),
        ] {
            let parsed_epoch = parse_epoch(&epoch.to_string()).expect("64-bit epoch parses");
            assert_eq!(parsed_epoch, epoch);

            let datetime = utc_datetime_for_epoch(parsed_epoch).expect("epoch converts to time");
            let formatted = datetime.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
            assert_eq!(formatted, expected);
            let parsed_datetime = formatted
                .trim_end_matches('Z')
                .parse::<DateTime>()
                .expect("formatted timestamp parses");
            assert_eq!(parsed_datetime, datetime);

            let serialized = serde_json::to_string(&parsed_epoch).expect("timestamp serializes");
            let deserialized = serde_json::from_str::<i64>(&serialized)
                .expect("serialized timestamp deserializes");
            assert_eq!(deserialized, epoch);
        }
    }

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
