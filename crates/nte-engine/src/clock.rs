//! Wall-clock helpers. Timestamps are microseconds since the Unix epoch (UTC).

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_micros() as i64)
        .unwrap_or(0)
}

/// `YYYYMMDD-HHMMSS` in UTC, for file names.
pub fn file_stamp(ts_us: i64) -> String {
    let [year, month, day, hour, minute, second] = civil(ts_us);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// `YYYY-MM-DD HH:MM:SS`, with no time-zone conversion.
pub fn date_time(ts_us: i64) -> String {
    let [year, month, day, hour, minute, second] = civil(ts_us);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Year, month, day, hour, minute and second of a timestamp.
fn civil(ts_us: i64) -> [i64; 6] {
    let seconds = ts_us.div_euclid(1_000_000);
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);

    // Civil-from-days (Howard Hinnant's algorithm), valid for the proleptic
    // Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    [year, month, day, time / 3_600, time % 3_600 / 60, time % 60]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_instants() {
        assert_eq!(file_stamp(0), "19700101-000000");
        assert_eq!(file_stamp(1_798_372_800_000_000), "20261227-120000");
        assert_eq!(file_stamp(951_782_399_999_999), "20000228-235959");
        assert_eq!(file_stamp(951_782_400_000_000), "20000229-000000");
        assert_eq!(file_stamp(1_735_689_599_000_000), "20241231-235959");
        assert_eq!(date_time(1_798_128_939_105_000), "2026-12-24 16:15:39");
        assert_eq!(date_time(0), "1970-01-01 00:00:00");
    }

    #[test]
    fn now_is_after_2026() {
        assert!(now_us() > 1_767_225_600_000_000);
    }
}
