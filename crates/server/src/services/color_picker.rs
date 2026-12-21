use rand::seq::SliceRandom;

/// Random pastel hex color picker matching Legacy PHP `App\Service\ColorPicker`.
/// Always returns a 6-character uppercase hex string WITHOUT a leading `#` (`koi_collection.color VARCHAR(6)`).
pub struct ColorPicker;

impl ColorPicker {
    pub const PALETTE: [&'static str; 5] = ["E3F2FD", "F3E5F5", "FBE9E7", "EEEEEE", "E8EAF6"];

    pub fn pick_random_color() -> String {
        let mut rng = rand::thread_rng();
        (*Self::PALETTE.choose(&mut rng).unwrap_or(&Self::PALETTE[0])).to_string()
    }

    /// Normalizes a user-supplied color for `VARCHAR(6)` columns: strips leading `#` if present.
    pub fn normalize_six_char_hex(input: &str) -> Result<String, String> {
        let trimmed = input.trim().trim_start_matches('#');
        if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            Ok(trimmed.to_ascii_uppercase())
        } else {
            Err("Color must be a 6-character hex code.".to_string())
        }
    }

    /// Validates and normalizes a user-supplied color for `koi_tag_category.color` (`VARCHAR(7)`).
    /// Accepts both 6-char hex without `#` (e.g. `E3F2FD`) and 7-char hex with leading `#`
    /// (e.g. `#ff5500`), preserving the leading `#` when supplied by the UI color picker.
    pub fn normalize_tag_category_color(input: &str) -> Result<String, String> {
        let trimmed = input.trim();
        if let Some(hex) = trimmed.strip_prefix('#') {
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(format!("#{}", hex.to_ascii_lowercase()));
            }
        } else if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(trimmed.to_ascii_uppercase());
        }
        Err("Color must be a 6-character hex code with optional leading '#'.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_valid_six_char_hex_from_palette() {
        for _ in 0..20 {
            let color = ColorPicker::pick_random_color();
            assert_eq!(color.len(), 6);
            assert!(!color.starts_with('#'));
            assert!(ColorPicker::PALETTE.contains(&color.as_str()));
        }
    }

    #[test]
    fn normalizes_hex_colors() {
        assert_eq!(
            ColorPicker::normalize_six_char_hex("#a1b2c3").unwrap(),
            "A1B2C3"
        );
        assert_eq!(
            ColorPicker::normalize_six_char_hex("E3F2FD").unwrap(),
            "E3F2FD"
        );
        assert!(ColorPicker::normalize_six_char_hex("12345").is_err());
        assert!(ColorPicker::normalize_six_char_hex("ZZZZZZ").is_err());
    }

    #[test]
    fn normalizes_tag_category_colors_both_formats() {
        assert_eq!(
            ColorPicker::normalize_tag_category_color("#ff5500").unwrap(),
            "#ff5500"
        );
        assert_eq!(
            ColorPicker::normalize_tag_category_color("#AABBCC").unwrap(),
            "#aabbcc"
        );
        assert_eq!(
            ColorPicker::normalize_tag_category_color("e3f2fd").unwrap(),
            "E3F2FD"
        );
        assert!(ColorPicker::normalize_tag_category_color("").is_err());
        assert!(ColorPicker::normalize_tag_category_color("#12345").is_err());
        assert!(ColorPicker::normalize_tag_category_color("#1234567").is_err());
        assert!(ColorPicker::normalize_tag_category_color("#GGGGGG").is_err());
    }
}
