//! Text formatting shared by pages.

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

/// The first `max` characters of a text, with an ellipsis if it is longer.
pub fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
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
    fn short_class_label_drops_the_namespace() {
        assert_eq!(short_class_label(r"App\Entity\Item"), "Item");
        assert_eq!(short_class_label("Item"), "Item");
        assert_eq!(short_class_label(""), "");
    }
}
