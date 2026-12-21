use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Public API representation of a `Template` resource (`template:read`, `skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDto {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/templates`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateCreateRequest {
    pub name: String,
}

/// Request payload for `PUT /api/templates/{id}` and `PATCH /api/templates/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Public API representation of a `Field` resource (`field:read`, `skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDto {
    pub id: String,
    pub name: String,
    pub position: i32,
    #[serde(rename = "type")]
    pub field_type: String,
    pub choice_list: Option<String>,
    pub template: String,
    pub visibility: String,
    pub owner: String,
}

/// Request payload for `POST /api/fields`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldCreateRequest {
    pub name: String,
    pub position: Option<i32>,
    #[serde(rename = "type")]
    pub field_type: String,
    pub choice_list: Option<String>,
    pub template: String,
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/fields/{id}` and `PATCH /api/fields/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<i32>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub choice_list: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}
