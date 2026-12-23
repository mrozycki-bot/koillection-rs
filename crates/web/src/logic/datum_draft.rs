//! Custom fields in the item and collection forms.

use koillection_shared::{
    choice_list_iri, DatumCreateRequest, DatumDto, DatumUpdateRequest, FieldDto, ScrapedDatumDto,
    SuggestedFieldDto,
};

use crate::logic::changes::{changed, changed_link, link, linked_id, non_blank, positions};
use crate::logic::datum_value::{scraped_value, value_to_save};
use crate::logic::upload_choice::{ScrapedImage, UploadChoice};

/// Editable form of a `Datum`. `F` is the type of a file to upload.
#[derive(Clone, PartialEq)]
pub struct DraftDatum<F> {
    /// Identifies the row in the form, also before it has an id.
    pub key: u32,
    pub datum_type: String,
    pub label: String,
    /// In the stored form, so JSON for lists.
    pub value: String,
    pub currency: String,
    pub choice_list_id: String,
    pub visibility: String,
    pub upload: UploadChoice<F>,
    /// What the server has, `None` for a new field.
    pub saved: Option<DatumDto>,
}

impl<F> DraftDatum<F> {
    fn new(key: u32, datum_type: &str) -> Self {
        Self {
            key,
            datum_type: datum_type.to_string(),
            label: String::new(),
            value: if datum_type == "checkbox" {
                "0".to_string()
            } else {
                String::new()
            },
            currency: String::new(),
            choice_list_id: String::new(),
            visibility: "public".to_string(),
            upload: UploadChoice::default(),
            saved: None,
        }
    }

    fn from_dto(key: u32, dto: &DatumDto) -> Self {
        Self {
            key,
            datum_type: dto.datum_type.clone(),
            label: dto.label.clone().unwrap_or_default(),
            value: dto.value.clone().unwrap_or_default(),
            currency: dto.currency.clone().unwrap_or_default(),
            choice_list_id: linked_id(dto.choice_list.as_deref()).to_string(),
            visibility: dto.visibility.clone(),
            upload: UploadChoice::default(),
            saved: Some(dto.clone()),
        }
    }

    pub fn existing_media(&self) -> Option<&str> {
        let saved = self.saved.as_ref()?;
        saved
            .image
            .as_deref()
            .or(saved.file.as_deref())
            .or(saved.video.as_deref())
    }

    /// Selects another choice list. Its values differ, but going back restores the saved ones.
    pub fn select_choice_list(&mut self, id: String) {
        self.value = self
            .saved
            .as_ref()
            .filter(|saved| linked_id(saved.choice_list.as_deref()) == id)
            .and_then(|saved| saved.value.clone())
            .unwrap_or_default();
        self.choice_list_id = id;
    }

    /// Request for a new field of an item or a collection.
    pub fn create_request(
        &self,
        position: i32,
        item: Option<String>,
        collection: Option<String>,
    ) -> DatumCreateRequest {
        DatumCreateRequest {
            item,
            collection,
            datum_type: self.datum_type.clone(),
            label: non_blank(self.label.trim()),
            value: value_to_save(&self.datum_type, None, &self.value),
            position: Some(position),
            currency: non_blank(self.currency.trim()),
            choice_list: link(&self.choice_list_id, choice_list_iri),
            visibility: Some(self.visibility.clone()),
        }
    }

    /// Request with the changed parts of a saved field, `None` if nothing changed.
    pub fn update_request(&self, saved: &DatumDto, position: i32) -> Option<DatumUpdateRequest> {
        let changed_text = |saved: &Option<String>, now: &str| {
            (saved.as_deref().unwrap_or_default() != now).then(|| non_blank(now.trim()))
        };
        let request = DatumUpdateRequest {
            label: changed_text(&saved.label, &self.label),
            value: Some(&self.value)
                .filter(|value| saved.value.as_deref().unwrap_or_default() != value.as_str())
                .map(|value| value_to_save(&self.datum_type, saved.value.as_deref(), value))
                .filter(|value| *value != saved.value),
            position: (saved.position != Some(position)).then_some(Some(position)),
            currency: changed_text(&saved.currency, &self.currency),
            choice_list: changed_link(
                saved.choice_list.as_deref(),
                &self.choice_list_id,
                choice_list_iri,
            ),
            visibility: changed(&saved.visibility, &self.visibility),
            ..Default::default()
        };
        let is_empty = request.label.is_none()
            && request.value.is_none()
            && request.position.is_none()
            && request.currency.is_none()
            && request.choice_list.is_none()
            && request.visibility.is_none();
        (!is_empty).then_some(request)
    }
}

/// A field without a value, from a template or from other items.
pub struct NewField {
    pub label: String,
    pub datum_type: String,
    pub choice_list: Option<String>,
    pub visibility: String,
}

impl From<FieldDto> for NewField {
    fn from(field: FieldDto) -> Self {
        Self {
            label: field.name,
            datum_type: field.field_type,
            choice_list: field.choice_list,
            visibility: field.visibility,
        }
    }
}

impl From<SuggestedFieldDto> for NewField {
    fn from(field: SuggestedFieldDto) -> Self {
        Self {
            label: field.label,
            datum_type: field.datum_type,
            choice_list: field.choice_list,
            visibility: field.visibility,
        }
    }
}

/// All custom fields of a form.
#[derive(Clone, PartialEq)]
pub struct DraftList<F> {
    rows: Vec<DraftDatum<F>>,
    /// Ids of saved fields that the user removed and the server still has.
    removed: Vec<String>,
    next_key: u32,
}

impl<F> Default for DraftList<F> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            removed: Vec::new(),
            next_key: 0,
        }
    }
}

impl<F> DraftList<F> {
    pub fn from_dtos(data: &[DatumDto]) -> Self {
        let mut list = Self::default();
        for dto in data {
            let key = list.new_key();
            list.rows.push(DraftDatum::from_dto(key, dto));
        }
        list
    }

    fn new_key(&mut self) -> u32 {
        self.next_key += 1;
        self.next_key
    }

    pub fn rows(&self) -> &[DraftDatum<F>] {
        &self.rows
    }

    pub fn removed(&self) -> &[String] {
        &self.removed
    }

    pub fn row_mut(&mut self, key: u32) -> Option<&mut DraftDatum<F>> {
        self.rows.iter_mut().find(|row| row.key == key)
    }

    /// Position of every row on the server, in the order of the rows.
    pub fn positions(&self) -> Vec<i32> {
        positions(
            self.rows
                .iter()
                .map(|row| row.saved.as_ref().and_then(|saved| saved.position)),
        )
    }

    /// Appends an empty field.
    pub fn add(&mut self, datum_type: &str) -> &mut DraftDatum<F> {
        let row = DraftDatum::new(self.new_key(), datum_type);
        self.rows.push(row);
        self.rows.last_mut().expect("a row was just added")
    }

    /// Appends the fields whose labels are not used yet. Existing fields stay as they are.
    pub fn add_missing(&mut self, fields: Vec<NewField>) {
        let count = self.rows.len();
        for field in fields {
            let exists = self.rows[..count].iter().any(|r| r.label == field.label);
            if exists && field.datum_type != "blank-line" {
                continue;
            }
            let row = self.add(&field.datum_type);
            row.label = field.label;
            row.visibility = field.visibility;
            row.choice_list_id = linked_id(field.choice_list.as_deref()).to_string();
        }
    }

    /// Fills in scraped values and appends fields that do not exist yet. An empty scraped value
    /// never changes an existing field.
    pub fn apply_scraped(&mut self, data: Vec<ScrapedDatumDto>) {
        for scraped in data {
            let value = |field_type: &str| {
                scraped_value(&scraped.datum_type, field_type, scraped.value.as_deref())
            };
            let existing = self
                .rows
                .iter_mut()
                .find(|row| row.label.eq_ignore_ascii_case(&scraped.label));
            if let Some(row) = existing {
                if let Some(value) = value(&row.datum_type) {
                    row.value = value;
                }
            } else {
                let row = self.add(&scraped.datum_type);
                row.label = scraped.label.clone();
                if let Some(value) = value(&scraped.datum_type) {
                    row.value = value;
                }
            }
        }
    }

    /// Offers a scraped image to the image field with this label.
    pub fn set_scraped_image(&mut self, label: &str, image: ScrapedImage<F>) {
        let row = self
            .rows
            .iter_mut()
            .find(|row| row.datum_type == "image" && row.label.eq_ignore_ascii_case(label));
        if let Some(row) = row {
            row.upload.set_scraped(Some(image));
        }
    }

    pub fn move_up(&mut self, key: u32) {
        if let Some(index) = self.index(key).filter(|index| *index > 0) {
            self.rows.swap(index - 1, index);
        }
    }

    pub fn move_down(&mut self, key: u32) {
        if let Some(index) = self.index(key).filter(|i| i + 1 < self.rows.len()) {
            self.rows.swap(index, index + 1);
        }
    }

    pub fn remove(&mut self, key: u32) {
        if let Some(index) = self.index(key) {
            self.removed
                .extend(self.rows.remove(index).saved.map(|saved| saved.id));
        }
    }

    fn index(&self, key: u32) -> Option<usize> {
        self.rows.iter().position(|row| row.key == key)
    }

    /// Records what the server has now. If the user removed the row while it was being created,
    /// the next save deletes it.
    pub fn mark_saved(&mut self, key: u32, saved: DatumDto) {
        if let Some(row) = self.row_mut(key) {
            row.saved = Some(saved);
        } else if !self.removed.contains(&saved.id) {
            self.removed.push(saved.id);
        }
    }

    /// Records that a removed field is gone from the server.
    pub fn mark_deleted(&mut self, id: &str) {
        self.removed.retain(|removed| removed != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type Drafts = DraftList<()>;

    fn dto(id: &str, datum_type: &str, value: Option<&str>, position: i32) -> DatumDto {
        serde_json::from_value(json!({
            "id": id, "type": datum_type, "label": format!("Label {id}"), "value": value,
            "position": position, "owner": "", "visibility": "public",
            "finalVisibility": "public", "createdAt": ""
        }))
        .unwrap()
    }

    fn drafts() -> Drafts {
        Drafts::from_dtos(&[
            dto("a", "list", Some(r#"[ "A, B", "C" ]"#), 1),
            dto("b", "text", Some("Text"), 2),
            dto("c", "price", None, 3),
        ])
    }

    /// The updates that saving sends, as pairs of id and request.
    fn updates(drafts: &Drafts) -> Vec<(String, serde_json::Value)> {
        drafts
            .rows()
            .iter()
            .zip(drafts.positions())
            .filter_map(|(row, position)| {
                let saved = row.saved.as_ref()?;
                let request = row.update_request(saved, position)?;
                Some((saved.id.clone(), serde_json::to_value(request).unwrap()))
            })
            .collect()
    }

    fn new_field(label: &str, datum_type: &str) -> NewField {
        NewField {
            label: label.to_string(),
            datum_type: datum_type.to_string(),
            choice_list: Some("/api/choice_lists/1".to_string()),
            visibility: "private".to_string(),
        }
    }

    fn scraped(label: &str, datum_type: &str, value: Option<&str>) -> ScrapedDatumDto {
        ScrapedDatumDto {
            label: label.to_string(),
            datum_type: datum_type.to_string(),
            value: value.map(str::to_string),
            image_url: None,
            image_data_url: None,
            position: 0,
        }
    }

    #[test]
    fn untouched_fields_are_not_sent() {
        assert_eq!(updates(&drafts()), []);
    }

    #[test]
    fn only_changed_parts_are_sent() {
        let mut list = drafts();
        let keys: Vec<u32> = list.rows().iter().map(|r| r.key).collect();
        list.row_mut(keys[0]).unwrap().value = r#"["A, B"]"#.to_string();
        list.row_mut(keys[1]).unwrap().value.clear();
        list.row_mut(keys[2]).unwrap().currency = "EUR".to_string();
        assert_eq!(
            updates(&list),
            [
                ("a".to_string(), json!({"value": r#"["A, B"]"#})),
                ("b".to_string(), json!({"value": null})),
                ("c".to_string(), json!({"currency": "EUR"})),
            ]
        );
    }

    #[test]
    fn an_undone_list_edit_is_not_sent() {
        let mut list = drafts();
        let key = list.rows()[0].key;
        list.row_mut(key).unwrap().value = r#"["A, B","C",""]"#.to_string();
        assert_eq!(updates(&list), []);
    }

    #[test]
    fn moving_a_field_sends_only_positions() {
        let mut list = drafts();
        list.move_up(list.rows()[2].key);
        list.move_down(list.rows()[2].key);
        assert_eq!(updates(&list), [("b".to_string(), json!({"position": 4}))]);
    }

    #[test]
    fn missing_fields_are_added_after_the_existing_ones() {
        let mut list = drafts();
        list.add_missing(vec![
            new_field("Label b", "number"),
            new_field("New", "choice-list"),
            new_field("", "blank-line"),
            new_field("", "blank-line"),
        ]);
        let labels: Vec<&str> = list.rows().iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Label a", "Label b", "Label c", "New", "", ""]);
        assert_eq!(list.rows()[1].value, "Text");
        assert_eq!(list.rows()[3].choice_list_id, "1");
        assert_eq!(list.rows()[3].visibility, "private");
        assert_eq!(list.positions(), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn scraped_values_fill_fields_but_never_empty_them() {
        let mut list = drafts();
        list.apply_scraped(vec![
            scraped("label A", "list", Some(r#"["D, E"]"#)),
            scraped("Label b", "text", None),
            scraped("Pages", "number", Some("412")),
        ]);
        let values: Vec<&str> = list.rows().iter().map(|r| r.value.as_str()).collect();
        assert_eq!(values, [r#"["D, E"]"#, "Text", "", "412"]);
    }

    #[test]
    fn scraped_images_go_to_image_fields() {
        let mut list = Drafts::from_dtos(&[
            dto("a", "image", None, 0),
            dto("b", "text", Some("Text"), 1),
        ]);
        let image = || ScrapedImage {
            file: (),
            preview: "data:".into(),
        };
        list.apply_scraped(vec![scraped("New", "image", None)]);
        for label in ["label A", "Label b", "New"] {
            list.set_scraped_image(label, image());
        }
        let uploads: Vec<bool> = list
            .rows()
            .iter()
            .map(|row| row.upload.file().is_some())
            .collect();
        assert_eq!(uploads, [true, false, true]);
    }

    #[test]
    fn a_created_field_is_updated_or_deleted_afterwards() {
        let mut list = Drafts::default();
        let kept = list.add("text").key;
        let removed = list.add("text").key;
        list.remove(removed);
        list.mark_saved(kept, dto("a", "text", None, 0));
        list.mark_saved(removed, dto("b", "text", None, 1));
        assert_eq!(list.rows()[0].saved.as_ref().unwrap().id, "a");
        assert_eq!(list.removed(), ["b"]);
        list.mark_deleted("b");
        assert!(list.removed().is_empty());
    }

    #[test]
    fn going_back_to_the_saved_choice_list_restores_its_values() {
        let mut saved = dto("a", "choice-list", Some(r#"["Mint"]"#), 0);
        saved.choice_list = Some("/api/choice_lists/1".to_string());
        let mut list = Drafts::from_dtos(&[saved]);
        let key = list.rows()[0].key;
        let row = list.row_mut(key).unwrap();
        row.select_choice_list("2".to_string());
        assert_eq!(row.value, "");
        row.select_choice_list("1".to_string());
        assert_eq!(updates(&list), []);
    }
}
