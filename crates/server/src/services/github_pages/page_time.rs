//! The generation time in the footer of the exported pages.
//!
//! It does not count as a change: a page that differs from the published one only in this time is
//! not published again.

use chrono::{DateTime, NaiveDateTime, Utc};

/// No other part of a page contains such an element, as all text entered by users is escaped.
const FORMAT: &str = "<time datetime=\"%Y-%m-%dT%H:%MZ\">%Y-%m-%d %H:%M UTC</time>";
const START: &str = "<time datetime=\"";

pub fn time_element(time: DateTime<Utc>) -> String {
    time.format(FORMAT).to_string()
}

/// Whether `published` is `page` with another generation time. `page` is a new page of the export,
/// `published` is untrusted.
pub fn differs_only_in_time(page: &str, published: &[u8]) -> bool {
    // The footer comes after all content.
    let Some(start) = page.rfind(START) else {
        return false;
    };
    let Some(end) = page[start..].find("</time>").map(|i| start + i + 7) else {
        return false;
    };
    // All valid elements have the same length.
    page.len() == published.len()
        && page.as_bytes()[..start] == published[..start]
        && page.as_bytes()[end..] == published[end..]
        && is_time_element(&page.as_bytes()[start..end])
        && is_time_element(&published[start..end])
}

fn is_time_element(element: &[u8]) -> bool {
    // Parsing alone is too lenient, for example with spaces.
    std::str::from_utf8(element).is_ok_and(|element| {
        NaiveDateTime::parse_from_str(element, FORMAT)
            .is_ok_and(|time| time_element(time.and_utc()) == element)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: &str = "<time datetime=\"2026-01-02T03:04Z\">2026-01-02 03:04 UTC</time>";

    fn page(content: &str, time: &str) -> String {
        format!("<main>{content}</main><footer>{time}</footer></html>")
    }

    #[test]
    fn only_another_valid_time_is_no_change() {
        let time = DateTime::from_timestamp(1_767_323_040, 0).unwrap();
        assert_eq!(time_element(time), TIME);
        let new = page("Dune", TIME);
        let same = |published: &str| differs_only_in_time(&new, published.as_bytes());

        assert!(same(&new));
        let other = "<time datetime=\"2024-02-29T23:59Z\">2024-02-29 23:59 UTC</time>";
        assert!(same(&page("Dune", other)));

        assert!(!same(&page("Dun3", other)));
        assert!(!same(&page("Dune", other).replace("</html>", "</htmx>")));
        assert!(!same(&(page("Dune", other) + "\n")));
        assert!(!same(&page("Dune", "2026-01-02 03:04 UTC")));
        assert!(!same(""));
    }

    #[test]
    fn rejects_everything_but_the_exact_element() {
        for element in [
            // Two different times
            "<time datetime=\"2026-01-02T03:04Z\">2026-01-02 03:05 UTC</time>",
            // Times that do not exist
            "<time datetime=\"2026-02-29T03:04Z\">2026-02-29 03:04 UTC</time>",
            "<time datetime=\"2026-01-02T24:04Z\">2026-01-02 24:04 UTC</time>",
            "<time datetime=\"2026-01-02T03:60Z\">2026-01-02 03:60 UTC</time>",
            // Other characters, in the same length
            "<time datetime=\"2026-01- 2T03:04Z\">2026-01- 2 03:04 UTC</time>",
            "<time datetime=\"+026-01-02T03:04Z\">+026-01-02 03:04 UTC</time>",
            "<time datetime=\"2026-01-02T03:04Z\">2026-01-02\t03:04 UTC</time>",
            "<time datetime=\"2026-01-02T03:04Z\">2026-01-02 03:04 utc</time>",
            "<time datetime='2026-01-02T03:04Z'>2026-01-02 03:04 UTC</time>",
            "<time datetime=\"2026-01-02T03:04Z\"><script src=//a.b></time>",
        ] {
            let published = page("Dune", element);
            assert!(
                !differs_only_in_time(&page("Dune", TIME), published.as_bytes()),
                "{element}"
            );
        }
        let mut invalid_utf8 = page("Dune", TIME).into_bytes();
        let position = invalid_utf8.len() - 25;
        invalid_utf8[position] = 0xff;
        assert!(!differs_only_in_time(&page("Dune", TIME), &invalid_utf8));
    }

    #[test]
    fn a_time_in_the_content_counts_as_content() {
        let other = TIME.replace("03:04", "05:06");
        let new = page(TIME, TIME);
        assert!(differs_only_in_time(&new, page(TIME, &other).as_bytes()));
        assert!(!differs_only_in_time(&new, page(&other, TIME).as_bytes()));
        // Without a time in the footer
        let new = page("Dune", "");
        assert!(!differs_only_in_time(&new, new.as_bytes()));
    }
}
