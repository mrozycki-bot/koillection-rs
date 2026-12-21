use chrono::NaiveDateTime;
use koillection_shared::{choice_list_iri, collection_iri, item_iri, user_iri, DatumDto};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct DatumRow {
    pub id: String,
    pub item_id: Option<String>,
    pub collection_id: Option<String>,
    pub choice_list_id: Option<String>,
    pub owner_id: Option<String>,
    #[sqlx(rename = "type")]
    pub datum_type: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub normalized_value: Option<String>,
    pub position: Option<i32>,
    pub currency: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub file: Option<String>,
    pub video: Option<String>,
    pub original_filename: Option<String>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl DatumRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_item_id(&self) -> Option<String> {
        self.item_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn trimmed_collection_id(&self) -> Option<String> {
        self.collection_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn trimmed_choice_list_id(&self) -> Option<String> {
        self.choice_list_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn to_dto(&self) -> DatumDto {
        let small_thumb = self
            .image_small_thumbnail
            .clone()
            .or_else(|| self.image_large_thumbnail.clone())
            .or_else(|| self.image.clone());
        let large_thumb = self
            .image_large_thumbnail
            .clone()
            .or_else(|| self.image.clone());

        DatumDto {
            id: self.trimmed_id(),
            item: self.trimmed_item_id().map(|id| item_iri(&id)),
            collection: self.trimmed_collection_id().map(|id| collection_iri(&id)),
            datum_type: self.datum_type.clone(),
            label: self.label.clone(),
            value: self.value.clone(),
            position: self.position,
            currency: self.currency.clone(),
            image: self.image.clone(),
            image_small_thumbnail: small_thumb,
            image_large_thumbnail: large_thumb,
            file: self.file.clone(),
            video: self.video.clone(),
            original_filename: self.original_filename.clone(),
            choice_list: self.trimmed_choice_list_id().map(|id| choice_list_iri(&id)),
            owner: self
                .owner_id
                .as_deref()
                .map(|o| user_iri(o.trim()))
                .unwrap_or_default(),
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            created_at: self
                .created_at
                .format("%Y-%m-%dT%H:%M:%S+00:00")
                .to_string(),
            updated_at: self
                .updated_at
                .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()),
        }
    }
}
