use chrono::{NaiveDateTime, TimeZone};
use chrono_tz::Tz;

/// Finds a timezone by its IANA name, such as `Europe/Paris`. Unknown names give UTC,
/// because the profile accepts any text.
pub fn timezone_or_utc(name: &str) -> Tz {
    name.trim().parse().unwrap_or(Tz::UTC)
}

/// Converts a UTC timestamp from the database to the local time in `timezone`.
pub fn utc_to_local(utc: NaiveDateTime, timezone: Tz) -> NaiveDateTime {
    timezone.from_utc_datetime(&utc).naive_local()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(utc: &str, timezone: &str) -> String {
        let utc = NaiveDateTime::parse_from_str(utc, "%Y-%m-%d %H:%M").unwrap();
        utc_to_local(utc, timezone_or_utc(timezone))
            .format("%Y-%m-%d %H:%M")
            .to_string()
    }

    #[test]
    fn converts_with_the_offset_of_each_date() {
        for (utc, expected) in [
            ("2026-01-01 03:00", "2025-12-31 19:00"),
            // Daylight saving time starts between these two
            ("2026-03-08 09:30", "2026-03-08 01:30"),
            ("2026-03-08 10:30", "2026-03-08 03:30"),
            // and ends between these two, which have the same local time
            ("2026-11-01 08:30", "2026-11-01 01:30"),
            ("2026-11-01 09:30", "2026-11-01 01:30"),
        ] {
            assert_eq!(local(utc, "America/Los_Angeles"), expected, "{utc}");
        }
    }

    #[test]
    fn unknown_names_give_utc() {
        for name in ["", "Mars/Olympus_Mons", "UTC"] {
            assert_eq!(timezone_or_utc(name), Tz::UTC, "{name:?}");
        }
    }
}
