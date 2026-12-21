use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;

/// Search text normalizer matching Legacy PHP `App\Service\SearchNormalizer`:
/// 1. Hiragana → Katakana transliteration
/// 2. Unicode case-folding
/// 3. NFD decomposition
/// 4. Strip `\p{Mn}` (Unicode Nonspacing Marks / combining accents)
/// 5. NFC recomposition
pub struct SearchNormalizer;

impl SearchNormalizer {
    pub fn normalize(input: &str) -> String {
        let mut folded = String::with_capacity(input.len());

        for ch in input.chars() {
            let kana = hiragana_to_katakana(ch);
            match kana {
                // Unicode full case-folding for Eszett
                'ß' | 'ẞ' => folded.push_str("ss"),
                other => {
                    for lower in other.to_lowercase() {
                        folded.push(lower);
                    }
                }
            }
        }

        folded
            .nfd()
            .filter(|&c| get_general_category(c) != GeneralCategory::NonspacingMark)
            .nfc()
            .collect()
    }

    /// Normalizes a JSON array of strings (for `list` and `choice-list` datum values),
    /// matching Legacy PHP `SearchNormalizer::normalizeList`.
    pub fn normalize_list(json: &str) -> String {
        match serde_json::from_str::<serde_json::Value>(json) {
            Ok(serde_json::Value::Array(items)) => {
                let normalized: Vec<serde_json::Value> = items
                    .into_iter()
                    .map(|v| match v {
                        serde_json::Value::String(s) => {
                            serde_json::Value::String(Self::normalize(&s))
                        }
                        other => other,
                    })
                    .collect();
                serde_json::to_string(&normalized).unwrap_or_else(|_| Self::normalize(json))
            }
            _ => Self::normalize(json),
        }
    }

    /// Normalizes a single element for substring matching inside a normalized JSON list,
    /// matching Legacy PHP `SearchNormalizer::normalizeListElement`.
    pub fn normalize_list_element(input: &str) -> String {
        let normalized = Self::normalize(input);
        serde_json::to_string(&normalized).unwrap_or_else(|_| format!("\"{normalized}\""))
    }
}

/// Converts Hiragana code points to their Katakana equivalents (ICU `Hiragana-Katakana` parity).
fn hiragana_to_katakana(ch: char) -> char {
    let code = ch as u32;
    if (0x3041..=0x3096).contains(&code) || (0x309D..=0x309E).contains(&code) {
        char::from_u32(code + 0x60).unwrap_or(ch)
    } else {
        ch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_accents_and_folds_case() {
        assert_eq!(
            SearchNormalizer::normalize("Frieren Édition collector"),
            "frieren edition collector"
        );
        assert_eq!(SearchNormalizer::normalize("EDITION"), "edition");
        assert_eq!(
            SearchNormalizer::normalize("Frieren #1 Édition spéciale"),
            "frieren #1 edition speciale"
        );
        assert_eq!(SearchNormalizer::normalize("SPECIALE"), "speciale");
        assert_eq!(SearchNormalizer::normalize("Crème brûlée"), "creme brulee");
        assert_eq!(SearchNormalizer::normalize("naïve façade"), "naive facade");
        assert_eq!(SearchNormalizer::normalize("Straße"), "strasse");
    }

    #[test]
    fn converts_hiragana_to_katakana() {
        // NFD + strip \p{Mn} strips combining dakuten (U+3099), matching PHP SearchNormalizer
        assert_eq!(SearchNormalizer::normalize("ひらがな"), "ヒラカナ");
        assert_eq!(
            SearchNormalizer::normalize("ひらがな"),
            SearchNormalizer::normalize("ヒラガナ")
        );
        assert_eq!(SearchNormalizer::normalize("ふりーれん"), "フリーレン");
        assert_eq!(SearchNormalizer::normalize("カタカナ"), "カタカナ");
        assert_eq!(
            SearchNormalizer::normalize("あいうえお"),
            SearchNormalizer::normalize("アイウエオ")
        );
    }

    #[test]
    fn handles_empty_and_ascii() {
        assert_eq!(SearchNormalizer::normalize(""), "");
        assert_eq!(SearchNormalizer::normalize("Sci-Fi 2026"), "sci-fi 2026");
    }
}
