/// Whether an address starts with `http://` or `https://`. Only such addresses may become links,
/// because `javascript:` addresses run code.
pub fn is_web_address(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
