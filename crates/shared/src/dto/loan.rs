use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Legacy API Platform `/api/loans` representation (`loan:read` group).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoanDto {
    pub id: String,
    pub item: Option<String>,
    pub lent_to: String,
    pub lent_at: String,
    pub returned_at: Option<String>,
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanCreateRequest {
    pub item: String,
    pub lent_to: String,
    #[serde(default)]
    pub lent_at: Option<String>,
    #[serde(default)]
    pub returned_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lent_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lent_at: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub returned_at: Option<Option<String>>,
}
