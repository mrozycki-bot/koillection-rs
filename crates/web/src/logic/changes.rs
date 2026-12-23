//! Parts of update requests. Only what the user changed is sent: `None` leaves a field as it is on
//! the server, and `Some(None)` clears it.

use koillection_shared::extract_id_from_iri;

/// The new value, or `None` if it is still the saved one.
pub fn changed<T: PartialEq + ?Sized + ToOwned>(saved: &T, now: &T) -> Option<T::Owned> {
    (saved != now).then(|| now.to_owned())
}

/// Change of an optional text. A blank text clears it.
pub fn changed_text(saved: Option<&str>, now: &str) -> Option<Option<String>> {
    (saved.unwrap_or_default() != now).then(|| non_blank(now))
}

/// Change of the address that an entry was scraped from. `now` is `None` unless the user scraped,
/// so this never clears the address.
pub fn changed_source(saved: Option<&str>, now: Option<&str>) -> Option<Option<String>> {
    now.filter(|now| saved != Some(now))
        .map(|now| Some(now.to_string()))
}

/// Change of a color, which cannot be cleared.
pub fn changed_color(saved: &str, now: &str) -> Option<String> {
    changed(saved, now).filter(|color| !color.trim().is_empty())
}

/// Change of an optional link to another entry. `now` is its id, or empty to clear the link.
pub fn changed_link(
    saved: Option<&str>,
    now: &str,
    to_iri: impl Fn(&str) -> String,
) -> Option<Option<String>> {
    (linked_id(saved) != now).then(|| link(now, to_iri))
}

/// The id in an optional link, empty without a link.
pub fn linked_id(iri: Option<&str>) -> &str {
    iri.map(extract_id_from_iri).unwrap_or_default()
}

/// The link to an entry, `None` for an empty id.
pub fn link(id: &str, to_iri: impl Fn(&str) -> String) -> Option<String> {
    (!id.is_empty()).then(|| to_iri(id))
}

/// `None` for a blank text.
pub fn non_blank(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// Positions that keep rows in their current order. Saved positions stay as they are where
/// possible, so that untouched rows need no update.
pub fn positions(saved: impl IntoIterator<Item = Option<i32>>) -> Vec<i32> {
    let mut next = 0;
    saved
        .into_iter()
        .map(|position| {
            let position = position.filter(|p| *p >= next).unwrap_or(next);
            next = position.saturating_add(1);
            position
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koillection_shared::tag_iri;

    #[test]
    fn unchanged_values_are_not_sent() {
        assert_eq!(changed("Dune", "Dune"), None);
        assert_eq!(changed(&1, &1), None);
        assert_eq!(changed_text(None, ""), None);
        assert_eq!(changed_text(Some(" a "), " a "), None);
        assert_eq!(changed_color("ff0000", "ff0000"), None);
        assert_eq!(changed_link(None, "", tag_iri), None);
        assert_eq!(changed_link(Some("/api/tags/1"), "1", tag_iri), None);
    }

    #[test]
    fn changed_values_are_sent_and_emptied_ones_cleared() {
        assert_eq!(changed("Dune", "Arrakis").as_deref(), Some("Arrakis"));
        assert_eq!(changed_text(None, "New"), Some(Some("New".to_string())));
        assert_eq!(changed_text(Some("Old"), " "), Some(None));
        assert_eq!(changed_color("ff0000", " "), None);
        assert_eq!(
            changed_link(Some("/api/tags/1"), "2", tag_iri),
            Some(Some(tag_iri("2")))
        );
        assert_eq!(changed_link(Some("/api/tags/1"), "", tag_iri), Some(None));
    }

    #[test]
    fn positions_change_only_where_the_order_did() {
        assert_eq!(positions([Some(0), Some(1), Some(2)]), [0, 1, 2]);
        assert_eq!(positions([Some(1), Some(4), None]), [1, 4, 5]);
        assert_eq!(positions([Some(2), Some(0), Some(1)]), [2, 3, 4]);
        assert_eq!(positions([Some(0), None, Some(1)]), [0, 1, 2]);
        assert_eq!(positions([Some(1), Some(1)]), [1, 2]);
        assert_eq!(positions([None, None]), [0, 1]);
    }
}
