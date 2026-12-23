//! The address that an entry was scraped from (`scraped_from_url`).

use koillection_shared::{is_web_address, ConstraintViolation};
use url::Url;

use crate::api::error::ApiError;

/// Address for a new entry. A blank one counts as missing.
pub fn new_source_address(address: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(address) = address.map(|a| a.trim().to_string()) else {
        return Ok(None);
    };
    if address.is_empty() {
        return Ok(None);
    }
    let is_valid = is_web_address(&address)
        && !address.contains(char::is_control)
        && Url::parse(&address).is_ok();
    if !is_valid {
        let message = "This value is not a valid http or https address.";
        return Err(ApiError::unprocessable(
            format!("scrapedFromUrl: {message}"),
            vec![ConstraintViolation {
                property_path: "scrapedFromUrl".to_string(),
                message: message.to_string(),
                code: None,
            }],
        ));
    }
    Ok(Some(address))
}

/// Address after an update. A missing change keeps the saved address, whatever it is.
pub fn updated_source_address(
    change: Option<Option<String>>,
    saved: Option<String>,
) -> Result<Option<String>, ApiError> {
    match change {
        Some(address) if address != saved => new_source_address(address),
        _ => Ok(saved),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[test]
    fn web_addresses_are_kept_as_typed() {
        for address in ["https://example.com", "HTTP://Example.com/a b?c=ą#d"] {
            assert_eq!(new_source_address(text(address)).unwrap(), text(address));
        }
        assert_eq!(
            new_source_address(text(" https://a.b ")).unwrap(),
            text("https://a.b")
        );
        assert_eq!(new_source_address(text(" ")).unwrap(), None);
        assert_eq!(new_source_address(None).unwrap(), None);
    }

    #[test]
    fn other_addresses_are_refused() {
        for address in [
            "javascript:alert(1)",
            "JavaScript://a.b/%0Aalert(1)",
            "java\nscript:alert(1)",
            "ftp://a.b",
            "example.com",
            "https://",
            "https://a.b/\0",
        ] {
            assert!(new_source_address(text(address)).is_err(), "{address}");
            assert!(
                updated_source_address(Some(text(address)), None).is_err(),
                "{address}"
            );
        }
    }

    #[test]
    fn an_update_without_the_address_keeps_it() {
        let saved = || text("https://a.b");
        assert_eq!(updated_source_address(None, saved()).unwrap(), saved());
        assert_eq!(
            updated_source_address(Some(text("https://c.d")), saved()).unwrap(),
            text("https://c.d")
        );
        assert_eq!(updated_source_address(Some(None), saved()).unwrap(), None);
        // The PHP version stores any text, which clients may send back unchanged
        let old = || text("example.com");
        assert_eq!(updated_source_address(Some(old()), old()).unwrap(), old());
    }
}
