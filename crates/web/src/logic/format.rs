//! Text formatting shared by pages. What needs the browser is in `crate::formats`.

use koillection_shared::{DATE_FORMATS, DEFAULT_DATE_FORMAT};

/// Human-readable size in binary units.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Class name without its PHP namespace, e.g. `App\Entity\Item` becomes `Item`.
pub fn short_class_label(fqcn: &str) -> &str {
    fqcn.rsplit('\\').next().unwrap_or(fqcn)
}

/// Number with separators, e.g. `1,240`.
pub fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// `count` as a percentage of `total` with at most two decimals, e.g. `33.33 %`.
pub fn format_percentage(count: u64, total: u64) -> String {
    let total = total.max(1);
    let hundredths = (count * 10_000 + total / 2) / total;
    let (whole, decimals) = (hundredths / 100, hundredths % 100);
    let text = format!("{whole}.{decimals:02}");
    format!("{} %", text.trim_end_matches('0').trim_end_matches('.'))
}

/// The first names of a list, e.g. `Artist, Year, Rating, Paid, Country and 4 more`.
pub fn first_names<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> String {
    const SHOWN: usize = 5;
    let names: Vec<S> = names.into_iter().collect();
    let names: Vec<&str> = names
        .iter()
        .map(|name| name.as_ref().trim())
        .filter(|name| !name.is_empty())
        .collect();
    match names.get(SHOWN..) {
        Some(rest) if !rest.is_empty() => format!(
            "{} and {} more",
            names[..SHOWN].join(", "),
            format_count(rest.len())
        ),
        _ => names.join(", "),
    }
}

/// The first `max` characters of a text, with an ellipsis if it is longer.
pub fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

/// The day at the start of a date or timestamp in one of the [`DATE_FORMATS`]. Another format counts
/// as the default one. `None` if the value does not start with a day.
pub fn format_day(value: &str, format: &str) -> Option<String> {
    let (day, rest) = value.split_at_checked("YYYY-MM-DD".len())?;
    if !(rest.is_empty() || rest.starts_with(['T', ' '])) {
        return None;
    }
    let [year, month, day]: [&str; 3] = day.split('-').collect::<Vec<_>>().try_into().ok()?;
    let is_number = |text: &str, length: usize, max: u16| {
        text.len() == length
            && text.bytes().all(|b| b.is_ascii_digit())
            && text.parse().is_ok_and(|number: u16| number <= max)
    };
    if !(is_number(year, 4, 9999) && is_number(month, 2, 12) && is_number(day, 2, 31)) {
        return None;
    }
    let format = if DATE_FORMATS.contains(&format) {
        format
    } else {
        DEFAULT_DATE_FORMAT
    };
    Some(
        format
            .replace('Y', year)
            .replace('m', month)
            .replace('d', day),
    )
}

/// Whether a value is a day without a time, or a timestamp at midnight.
pub fn is_midnight(value: &str) -> bool {
    value
        .split_once('T')
        .is_none_or(|(_, time)| time.starts_with("00:00:00"))
}

/// The number of decimals of a price without zeros at the end. `None` if the text is not a number
/// that can be formatted.
pub fn price_decimals(value: &str) -> Option<usize> {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, decimals) = match unsigned.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (unsigned, ""),
    };
    let is_number = !unsigned.is_empty()
        && whole.bytes().chain(decimals.bytes()).all(|b| b.is_ascii_digit())
        // Browsers show larger numbers as infinite
        && value.parse::<f64>().is_ok_and(f64::is_finite);
    is_number.then(|| decimals.trim_end_matches('0').len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_bytes_switches_unit_at_each_boundary() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(1024 * 1024), "1.00 MiB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.00 GiB");
        assert_eq!(format_bytes(5 * 1024 * 1024 * 1024 / 2), "2.50 GiB");
    }

    #[test]
    fn counts_have_separators() {
        let texts = [0, 999, 1000, 1240, 1_234_567].map(format_count);
        assert_eq!(texts, ["0", "999", "1,000", "1,240", "1,234,567"]);
    }

    #[test]
    fn percentages_are_rounded_to_two_decimals() {
        assert_eq!(format_percentage(0, 0), "0 %");
        assert_eq!(format_percentage(1, 3), "33.33 %");
        assert_eq!(format_percentage(2, 3), "66.67 %");
        assert_eq!(format_percentage(1, 8), "12.5 %");
        assert_eq!(format_percentage(1, 200), "0.5 %");
        assert_eq!(format_percentage(10, 100), "10 %");
        assert_eq!(format_percentage(7, 7), "100 %");
    }

    #[test]
    fn only_long_texts_are_truncated() {
        assert_eq!(truncate("Édition", 7), "Édition");
        assert_eq!(truncate("Édition", 3), "Édi…");
        assert_eq!(truncate("one two", 4), "one…");
    }

    #[test]
    fn days_follow_each_format() {
        let days = DATE_FORMATS.map(|format| format_day("2026-03-09", format).unwrap());
        assert_eq!(
            days,
            [
                "2026-03-09",
                "2026/03/09",
                "09-03-2026",
                "09/03/2026",
                "03-09-2026",
                "03/09/2026"
            ]
        );
        for unknown in ["", "d.m.Y", "j M y"] {
            assert_eq!(format_day("2026-03-09", unknown).unwrap(), "2026-03-09");
        }
    }

    #[test]
    fn the_time_does_not_change_a_day() {
        for value in ["2026-03-09T00:00:00+00:00", "2026-03-09 23:59:59"] {
            assert_eq!(format_day(value, "d/m/Y").unwrap(), "09/03/2026");
        }
    }

    #[test]
    fn values_that_are_no_day_are_refused() {
        for value in [
            "",
            "soon",
            "2026-3-9",
            "2026-13-01",
            "2026-01-32",
            "2026-03-091",
            "+026-03-09",
            "09/03/2026",
            "2026-03-0ż",
        ] {
            assert_eq!(format_day(value, "Y-m-d"), None, "{value}");
        }
    }

    #[test]
    fn midnight_marks_a_plain_day() {
        assert!(is_midnight("2026-03-09"));
        assert!(is_midnight("2026-03-09T00:00:00+00:00"));
        assert!(!is_midnight("2026-03-09T00:00:01+00:00"));
    }

    #[test]
    fn decimals_of_prices() {
        for (value, decimals) in [
            ("1500", 0),
            ("1500.00", 0),
            ("1234.5", 1),
            (".99", 2),
            ("-0.1250", 3),
            ("12345678901234567.89", 2),
        ] {
            assert_eq!(price_decimals(value), Some(decimals), "{value}");
        }
        for value in [
            "", "-", ".", "5.", "19,99", "1e5", "inf", "about 5", "1.2.3",
        ] {
            assert_eq!(price_decimals(value), None, "{value}");
        }
        assert_eq!(price_decimals(&"9".repeat(400)), None);
    }

    #[test]
    fn short_class_label_drops_the_namespace() {
        assert_eq!(short_class_label(r"App\Entity\Item"), "Item");
        assert_eq!(short_class_label("Item"), "Item");
        assert_eq!(short_class_label(""), "");
    }

    #[test]
    fn a_long_list_shows_its_first_names() {
        assert_eq!(first_names(Vec::<&str>::new()), "");
        assert_eq!(first_names(["A", " ", "B "]), "A, B");
        assert_eq!(first_names(["A", "B", "C", "D", "E"]), "A, B, C, D, E");
        assert_eq!(
            first_names(["A", "B", "C", "D", "E", "F", "G"]),
            "A, B, C, D, E and 2 more"
        );
    }
}
