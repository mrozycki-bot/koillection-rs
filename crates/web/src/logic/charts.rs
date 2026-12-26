//! Numbers and days of the statistics as places in the charts.

use koillection_shared::ChartBucketDto;

pub const MONTHS: [&str; 12] = [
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

pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Monday, as for a new user in Legacy PHP.
pub const DEFAULT_FIRST_WEEKDAY: usize = 1;

/// The number of a day `YYYY-MM-DD`, counted from 1970-01-01.
pub fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // The year starts in March here, so that a leap day is its last one
    let year = if month > 2 { year } else { year - 1 };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    Some(
        365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day_of_year
            - 719_468,
    )
}

/// 0 is Sunday.
fn weekday(day_number: i64) -> usize {
    // 1970-01-01 was a Thursday
    (day_number + 4).rem_euclid(7) as usize
}

/// The weeks of a year as columns of seven days.
pub struct YearGrid {
    pub weeks: usize,
    /// Free places before 1 January.
    pub skipped: usize,
    /// All days as `YYYY-MM-DD`.
    pub days: Vec<String>,
    /// The column in which each month starts, from 0.
    pub months: [usize; 12],
}

impl YearGrid {
    pub fn new(year: i32, first_weekday: usize) -> Self {
        let number =
            |year: i32, month: usize| day_number(&format!("{year}-{month}-1")).unwrap_or_default();
        let first = number(year, 1);
        let skipped = (weekday(first) + 7 - first_weekday % 7) % 7;
        let mut days = Vec::with_capacity(366);
        let mut months = [0; 12];
        for month in 1..=12 {
            months[month - 1] = (days.len() + skipped) / 7;
            let start = number(year, month);
            let end = if month == 12 {
                number(year + 1, 1)
            } else {
                number(year, month + 1)
            };
            days.extend((1..=end - start).map(|day| format!("{year:04}-{month:02}-{day:02}")));
        }
        Self {
            weeks: (days.len() + skipped).div_ceil(7),
            skipped,
            days,
            months,
        }
    }
}

/// The step of the colour for a day, from 0 (nothing) to 3 (the most).
pub fn heat(count: i64, max: i64) -> i64 {
    if count <= 0 {
        0
    } else {
        ((count * 3 + max - 1) / max.max(1)).clamp(1, 3)
    }
}

/// Round numbers for the lines behind a chart, from 0 to at most `max`.
pub fn axis(max: i64) -> Vec<i64> {
    let mut size = 1;
    loop {
        for step in [size, 2 * size, 5 * size] {
            if max / step <= 3 {
                return (0..=max.max(0) / step).map(|i| i * step).collect();
            }
        }
        size *= 10;
    }
}

/// The years below a chart with their first days, at most `limit` of them.
pub fn years(first_day: i64, last_day: i64, limit: usize) -> Vec<(i32, i64)> {
    let starts: Vec<_> = (1970 + first_day.div_euclid(366)..=1970 + last_day.div_euclid(365) + 1)
        .filter_map(|year| {
            Some((
                i32::try_from(year).ok()?,
                day_number(&format!("{year}-1-1"))?,
            ))
        })
        .filter(|(_, start)| (first_day..=last_day).contains(start))
        .collect();
    let every = starts.len().div_ceil(limit).max(1);
    starts.into_iter().step_by(every).collect()
}

/// Weekdays in the order of the user's week, with their full names. The server starts on Sunday.
pub fn week_from(first_weekday: usize, buckets: &[ChartBucketDto]) -> Vec<(String, i64)> {
    let mut days: Vec<_> = WEEKDAYS
        .iter()
        .zip(buckets)
        .map(|(name, bucket)| ((*name).to_string(), bucket.count))
        .collect();
    let first = first_weekday % days.len().max(1);
    days.rotate_left(first);
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_over_leap_years() {
        let numbers = [
            "1970-01-01",
            "1969-12-31",
            "2000-02-29",
            "2000-03-01",
            "2026-12-26",
        ]
        .map(|day| day_number(day).unwrap());
        assert_eq!(numbers, [0, -1, 11_016, 11_017, 20_813]);
        assert_eq!(WEEKDAYS[weekday(20_813)], "Saturday");
        assert_eq!(day_number("2026-xx-01"), None);
    }

    #[test]
    fn a_year_starts_below_its_weekday() {
        // 1 January 2026 is a Thursday
        let grid = YearGrid::new(2026, 1);
        assert_eq!((grid.skipped, grid.weeks, grid.days.len()), (3, 53, 365));
        assert_eq!(grid.months[..3], [0, 4, 8]);
        assert_eq!(YearGrid::new(2026, 0).skipped, 4);
        assert_eq!(YearGrid::new(2026, 6).skipped, 5);
        // A leap year that starts at the end of a week
        let grid = YearGrid::new(2028, 0);
        assert_eq!((grid.skipped, grid.weeks, grid.days.len()), (6, 54, 366));
        assert_eq!(grid.days[59], "2028-02-29");
        assert_eq!(grid.days[365], "2028-12-31");
    }

    #[test]
    fn colours_have_three_steps() {
        assert_eq!(
            [0, 1, 3, 4, 6, 7, 9].map(|n| heat(n, 9)),
            [0, 1, 1, 2, 2, 3, 3]
        );
        assert_eq!(heat(1, 1), 3);
    }

    #[test]
    fn an_axis_has_round_numbers() {
        assert_eq!(axis(0), [0]);
        assert_eq!(axis(3), [0, 1, 2, 3]);
        assert_eq!(axis(17), [0, 5, 10, 15]);
        assert_eq!(axis(2146), [0, 1000, 2000]);
    }

    #[test]
    fn only_years_that_start_in_the_chart_are_named() {
        let day = |date| day_number(date).unwrap();
        let named = |from, to, limit| -> Vec<i32> {
            let years = years(day(from), day(to), limit).into_iter();
            years.map(|(year, _)| year).collect()
        };
        assert_eq!(named("2024-01-02", "2026-12-26", 6), [2025, 2026]);
        assert_eq!(named("2025-01-01", "2025-12-31", 6), [2025]);
        assert_eq!(
            named("2015-06-01", "2026-12-26", 6),
            [2016, 2018, 2020, 2022, 2024, 2026]
        );
    }

    #[test]
    fn the_week_starts_on_the_day_of_the_user() {
        let buckets: Vec<_> = (0..7)
            .map(|count| ChartBucketDto {
                abscissa: String::new(),
                count,
            })
            .collect();
        let days = week_from(6, &buckets);
        assert_eq!(days[0], ("Saturday".to_string(), 6));
        assert_eq!(days[1], ("Sunday".to_string(), 0));
        assert_eq!(week_from(1, &buckets)[6], ("Sunday".to_string(), 0));
        assert!(week_from(1, &[]).is_empty());
    }
}
