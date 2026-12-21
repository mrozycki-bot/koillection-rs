use serde::{Deserialize, Serialize};

/// Public API representation of a `ChoiceList` resource (`choiceList:read`, `skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceListDto {
    pub id: String,
    pub name: String,
    pub choices: Vec<String>,
    pub owner: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/choice_lists`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceListCreateRequest {
    pub name: String,
    #[serde(default)]
    pub choices: Vec<String>,
}

/// Request payload for `PUT /api/choice_lists/{id}` and `PATCH /api/choice_lists/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceListUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
}
