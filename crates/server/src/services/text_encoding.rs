//! Decodes scraped documents.

use std::sync::LazyLock;

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use regex::Regex;
use scraper::{Html, Selector};

/// Browsers look for a declared encoding only in this many bytes at the start of a document.
const DECLARATION_SEARCH_BYTES: usize = 1024;

static CHARSET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)charset\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s;"']+))"#)
        .expect("valid charset regex")
});

static XML_ENCODING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^<\?xml\s[^>]*?encoding\s*=\s*["']([^"']+)["']"#)
        .expect("valid XML declaration regex")
});

static META_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("meta").expect("valid meta selector"));

/// Decodes an HTML page. The encoding comes from the byte order mark, the `Content-Type` header or
/// the document, in this order. A page that names none is UTF-8 if it is valid, otherwise
/// Windows-1252. Invalid bytes become replacement characters.
pub fn decode_html(bytes: &[u8], content_type: Option<&str>) -> String {
    let encoding = Encoding::for_bom(bytes)
        .map(|(encoding, _)| encoding)
        .or_else(|| content_type.and_then(charset_parameter))
        .or_else(|| declared_encoding(bytes))
        .unwrap_or_else(|| {
            if std::str::from_utf8(bytes).is_ok() {
                UTF_8
            } else {
                WINDOWS_1252
            }
        });
    encoding.decode_with_bom_removal(bytes).0.into_owned()
}

/// JSON is always UTF-8. A byte order mark is ignored.
pub fn decode_json(bytes: &[u8]) -> Result<&str, std::str::Utf8Error> {
    std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

/// The encoding in `text/html; charset=...`, `None` if it is missing or unknown.
fn charset_parameter(content_type: &str) -> Option<&'static Encoding> {
    let captures = CHARSET_RE.captures(content_type)?;
    let label = captures.iter().skip(1).flatten().next()?;
    known_encoding(label.as_str())
}

fn known_encoding(label: &str) -> Option<&'static Encoding> {
    Encoding::for_label_no_replacement(label.as_bytes())
}

/// The encoding that the start of the document names in a `<meta>` tag or its XML declaration.
fn declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    let start = &bytes[..bytes.len().min(DECLARATION_SEARCH_BYTES)];
    // Declarations are ASCII, and every byte is valid in this encoding
    let (start, _) = WINDOWS_1252.decode_without_bom_handling(start);

    let in_meta = Html::parse_document(&start)
        .select(&META_SELECTOR)
        .find_map(|meta| {
            let meta = meta.value();
            if let Some(label) = meta.attr("charset") {
                return known_encoding(label);
            }
            meta.attr("http-equiv")
                .filter(|name| name.eq_ignore_ascii_case("content-type"))
                .and_then(|_| charset_parameter(meta.attr("content")?))
        });
    let encoding = in_meta.or_else(|| known_encoding(&XML_ENCODING_RE.captures(&start)?[1]))?;
    // The declaration could be read as ASCII, so the document cannot be UTF-16
    Some(if encoding == UTF_16LE || encoding == UTF_16BE {
        UTF_8
    } else {
        encoding
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATIN_2: Option<&str> = Some("text/html; charset=ISO-8859-2");

    #[test]
    fn the_header_names_the_encoding() {
        for (content_type, bytes, text) in [
            ("text/html; charset=ISO-8859-2", &b"\xB1\xE6"[..], "ąć"),
            ("text/html;Charset=\"windows-1251\"", b"\xCC\xE8\xF0", "Мир"),
            ("text/html; charset=shift_jis", b"\x93\xFA\x96\x7B", "日本"),
            ("text/html; charset=gbk", b"\xD6\xD0\xCE\xC4", "中文"),
            // Browsers read this label as Windows-1252
            ("text/html; charset=iso-8859-1", b"\x80 5", "€ 5"),
        ] {
            assert_eq!(decode_html(bytes, Some(content_type)), text);
        }
    }

    #[test]
    fn a_byte_order_mark_wins_and_is_removed() {
        assert_eq!(decode_html("\u{feff}ą".as_bytes(), LATIN_2), "ą");
        assert_eq!(decode_html(b"\xFF\xFE\x05\x01", LATIN_2), "ą");
        assert_eq!(decode_html(b"\xFE\xFF\x01\x05", None), "ą");
    }

    #[test]
    fn the_document_names_the_encoding() {
        for declaration in [
            r#"<meta charset="iso-8859-2">"#,
            r#"<META content='text/html; charset=iso-8859-2' HTTP-EQUIV=Content-Type>"#,
            r#"<!-- <meta charset="shift_jis"> --><meta charset=iso-8859-2>"#,
            r#"<meta charset="unknown"><meta charset="iso-8859-2">"#,
            r#"<?xml version="1.0" encoding="iso-8859-2"?><html>"#,
        ] {
            let page = [declaration.as_bytes(), b"<h1>\xB1</h1>"].concat();
            for content_type in [None, Some("text/html"), Some("text/html; charset=nonsense")] {
                let html = decode_html(&page, content_type);
                assert!(html.ends_with("<h1>ą</h1>"), "{html}");
            }
        }
        let page = b"<meta charset=\"shift_jis\">\xB1";
        assert!(decode_html(page, LATIN_2).ends_with('ą'));
        let page = "<meta charset=\"utf-16\">ą";
        assert_eq!(decode_html(page.as_bytes(), None), page);
    }

    #[test]
    fn only_the_start_of_the_document_is_searched() {
        let page = |padding: usize| {
            let mut page = b"<html>".to_vec();
            page.resize(padding, b' ');
            page.extend_from_slice(b"<meta charset=\"iso-8859-2\">\xB1");
            decode_html(&page, None)
        };
        assert!(page(900).ends_with('ą'));
        assert!(page(DECLARATION_SEARCH_BYTES - 10).ends_with('±'));
        assert!(page(5000).ends_with('±'));
    }

    #[test]
    fn a_document_without_encoding_is_utf_8_if_valid() {
        assert_eq!(decode_html("ą".as_bytes(), None), "ą");
        assert_eq!(decode_html(b"caf\xE9 \x80", None), "café €");
        assert_eq!(decode_html(b"", None), "");
    }

    #[test]
    fn invalid_bytes_are_replaced_in_html_and_refused_in_json() {
        let utf_8 = Some("text/html; charset=utf-8");
        assert_eq!(decode_html(b"a\xFFb", utf_8), "a\u{fffd}b");
        assert!(decode_json(b"{\"a\": \"\xE9\"}").is_err());
        assert_eq!(decode_json("\u{feff}\"ą\"".as_bytes()), Ok("\"ą\""));
    }
}
