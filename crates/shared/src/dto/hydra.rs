use serde::{Deserialize, Serialize};

/// API Platform 5 unprefixed Hydra collection envelope (`application/ld+json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HydraCollection<T> {
    #[serde(rename = "@context")]
    pub context: String,
    #[serde(rename = "@id")]
    pub id: String,
    #[serde(rename = "@type")]
    pub kind: String,
    pub total_items: u64,
    pub member: Vec<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<HydraView>,
}

/// API Platform 5 unprefixed Hydra pagination view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HydraView {
    #[serde(rename = "@id")]
    pub id: String,
    #[serde(rename = "@type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// Validation violation item in API Platform 5 error responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConstraintViolation {
    pub property_path: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// API Platform 5 unprefixed error / Problem+JSON / Hydra Error payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiErrorBody {
    #[serde(rename = "@context", skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(rename = "@id", skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(rename = "@type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub violations: Option<Vec<ConstraintViolation>>,
}

impl<T> HydraCollection<T> {
    pub fn new(
        context: impl Into<String>,
        id: impl Into<String>,
        total_items: u64,
        member: Vec<T>,
        view: Option<HydraView>,
    ) -> Self {
        Self {
            context: context.into(),
            id: id.into(),
            kind: "Collection".to_string(),
            total_items,
            member,
            view,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hydra_collection_uses_unprefixed_keys() {
        let collection = HydraCollection::new(
            "/api/contexts/User",
            "/api/users",
            1,
            vec![serde_json::json!({ "id": "u1" })],
            Some(HydraView {
                id: "/api/users?page=1".to_string(),
                kind: "PartialCollectionView".to_string(),
                first: Some("/api/users?page=1".to_string()),
                last: Some("/api/users?page=1".to_string()),
                previous: None,
                next: None,
            }),
        );

        let value = serde_json::to_value(&collection).expect("serialize hydra collection");
        assert_eq!(value["@context"], "/api/contexts/User");
        assert_eq!(value["@id"], "/api/users");
        assert_eq!(value["@type"], "Collection");
        assert_eq!(value["totalItems"], 1);
        assert!(value["member"].is_array());
        assert!(value.get("hydra:member").is_none());
        assert!(value.get("hydra:totalItems").is_none());
        assert_eq!(value["view"]["first"], "/api/users?page=1");
        assert!(value["view"].get("next").is_none());
    }
}
