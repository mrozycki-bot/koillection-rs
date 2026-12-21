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

pub fn tag_iri(id: &str) -> String {
    resource_iri("tags", id)
}

pub fn tag_category_iri(id: &str) -> String {
    resource_iri("tag_categories", id)
}

pub fn wishlist_iri(id: &str) -> String {
    resource_iri("wishlists", id)
}

pub fn wish_iri(id: &str) -> String {
    resource_iri("wishes", id)
}

pub fn album_iri(id: &str) -> String {
    resource_iri("albums", id)
}

pub fn photo_iri(id: &str) -> String {
    resource_iri("photos", id)
}

pub fn loan_iri(id: &str) -> String {
    resource_iri("loans", id)
}

pub fn inventory_iri(id: &str) -> String {
    resource_iri("inventories", id)
}

pub fn log_iri(id: &str) -> String {
    resource_iri("logs", id)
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
        assert_eq!(
            tag_iri("01950000-0000-7000-8000-000000000003"),
            "/api/tags/01950000-0000-7000-8000-000000000003"
        );
        assert_eq!(
            tag_category_iri("01950000-0000-7000-8000-000000000004"),
            "/api/tag_categories/01950000-0000-7000-8000-000000000004"
        );
    }
}
