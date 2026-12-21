//! Helpers for building and parsing API Platform IRI strings (e.g. `/api/users/{id}`).

pub fn resource_iri(resource: &str, id: &str) -> String {
    format!("/api/{resource}/{id}")
}

pub fn user_iri(id: &str) -> String {
    resource_iri("users", id)
}

pub fn collection_iri(id: &str) -> String {
    resource_iri("collections", id)
}

pub fn item_iri(id: &str) -> String {
    resource_iri("items", id)
}

pub fn template_iri(id: &str) -> String {
    resource_iri("templates", id)
}

pub fn datum_iri(id: &str) -> String {
    resource_iri("data", id)
}

pub fn field_iri(id: &str) -> String {
    resource_iri("fields", id)
}

pub fn choice_list_iri(id: &str) -> String {
    resource_iri("choice_lists", id)
}

/// Extracts the trailing UUID/ID segment from an IRI or returns the input as-is if already a bare ID.
pub fn extract_id_from_iri(iri_or_id: &str) -> &str {
    iri_or_id
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(iri_or_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iri_helpers_roundtrip() {
        let id = "01950000-0000-7000-8000-000000000001";
        let iri = user_iri(id);
        assert_eq!(iri, "/api/users/01950000-0000-7000-8000-000000000001");
        assert_eq!(extract_id_from_iri(&iri), id);
        assert_eq!(extract_id_from_iri(id), id);
        assert_eq!(extract_id_from_iri("/api/collections/abc/"), "abc");
        assert_eq!(
            item_iri("01950000-0000-7000-8000-000000000002"),
            "/api/items/01950000-0000-7000-8000-000000000002"
        );
    }
}
