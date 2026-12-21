use serde::{Deserialize, Serialize};

/// Legacy API Platform `/api/logs` representation (`log:read` group).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogDto {
    pub id: String,
    #[serde(rename = "type")]
    pub log_type: Option<String>,
    pub logged_at: String,
    pub object_id: String,
    pub object_label: String,
    pub object_class: String,
    pub object_deleted: bool,
    pub owner: String,
}
