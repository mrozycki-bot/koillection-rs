/// Whether an address starts with `http://` or `https://`. Only such addresses may become links,
/// because `javascript:` addresses run code.
pub fn is_web_address(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// Whether an address has another scheme than `http` and `https`, such as `javascript:`.
///
/// The scheme is read as browsers do: they skip spaces and control characters at the start, and tabs
/// and line breaks everywhere. An address without a scheme is not unsafe. That includes a host with a
/// port, such as `localhost:3000`, although browsers take the host for a scheme.
pub fn has_unsafe_scheme(address: &str) -> bool {
    let address: String = address
        .trim_start_matches(|c: char| c.is_whitespace() || c.is_control())
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };
    let is_scheme = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    if !is_scheme {
        return false;
    }
    let is = |other: &&str| scheme.eq_ignore_ascii_case(other);
    if ["http", "https"].iter().any(is) {
        return false;
    }
    // `javascript:1/alert(1)` looks like a host with a port, but runs
    ["javascript", "vbscript", "data"].iter().any(is) || !starts_with_port(rest)
}

fn starts_with_port(text: &str) -> bool {
    let port = text.split(['/', '?', '#']).next().unwrap_or_default();
    port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_schemes_are_unsafe() {
        for address in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "javascript://a.b/%0Aalert(1)",
            "javascript:1/alert(1)",
            "javascript:",
            "  javascript:alert(1)",
            "\u{1}\0 javascript:alert(1)",
            "\u{a0}javascript:alert(1)",
            "java\nscript:alert(1)",
            "j\ta\rvascript\n:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "DATA:1/html,a",
            "vbscript:1",
            "file:///etc/passwd",
            "ftp://a.b",
            "mailto:a@b.c",
            "a.b:99999",
            "a.b:80a",
        ] {
            assert!(has_unsafe_scheme(address), "{address:?}");
        }
    }

    #[test]
    fn web_addresses_and_those_without_a_scheme_are_not_unsafe() {
        for address in [
            "",
            " ",
            "http://a.b",
            " HTTPS://a.b/c?d=javascript:1",
            "ht\ntps://a.b",
            "www.example.com",
            "example.com/a:b",
            "example.com?a=b:c",
            "//a.b",
            "/a",
            "example.com:8080/x",
            "localhost:3000",
            "nas:5000?a",
            "192.168.0.1:80",
            "[::1]:80",
            "Shop on the corner: ask Anna",
            "żółw:a",
        ] {
            assert!(!has_unsafe_scheme(address), "{address:?}");
        }
    }

    #[test]
    fn only_http_and_https_are_web_addresses() {
        for address in ["http://a.b", "https://a.b/c?d#e", "HTTPS://A.B"] {
            assert!(is_web_address(address), "{address}");
        }
        for address in [
            "",
            "javascript:alert(1)",
            "javascript://a.b/%0Aalert(1)",
            " https://a.b",
            "https:a.b",
            "//a.b",
            "data:text/html,a",
            "żółw://a.b",
        ] {
            assert!(!is_web_address(address), "{address}");
        }
    }
}
