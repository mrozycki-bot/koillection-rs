#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SearchRow {
    pub id: String,
    pub display_configuration_id: Option<String>,
    pub owner_id: Option<String>,
    pub name: Option<String>,
    pub number_of_results: Option<i64>,
}

impl SearchRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SearchBlockRow {
    pub id: String,
    pub search_id: Option<String>,
    pub condition: Option<String>,
}

impl SearchBlockRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_search_id(&self) -> String {
        self.search_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SearchFilterRow {
    pub id: String,
    pub block_id: Option<String>,
    pub condition: Option<String>,
    #[sqlx(rename = "type")]
    pub filter_type: String,
    pub datum_label: Option<String>,
    pub datum_type: Option<String>,
    pub operator: String,
    pub value: Option<String>,
}

impl SearchFilterRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_block_id(&self) -> String {
        self.block_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    }
}
