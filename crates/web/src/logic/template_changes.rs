//! Fields in the template form.

use koillection_shared::{
    choice_list_iri, template_iri, FieldCreateRequest, FieldDto, FieldUpdateRequest,
};

use crate::logic::changes::{changed, changed_link, link, linked_id, positions};

#[derive(Clone, PartialEq)]
pub struct DraftField {
    /// Identifies the row in the form, also before it has an id.
    pub key: u32,
    pub name: String,
    pub field_type: String,
    pub choice_list_id: String,
    pub visibility: String,
    /// What the server has, `None` for a new field.
    pub saved: Option<FieldDto>,
}

impl DraftField {
    pub fn create_request(&self, template_id: &str, position: i32) -> FieldCreateRequest {
        FieldCreateRequest {
            name: self.name.clone(),
            position: Some(position),
            field_type: self.field_type.clone(),
            choice_list: link(&self.choice_list_id, choice_list_iri),
            template: template_iri(template_id),
            visibility: Some(self.visibility.clone()),
        }
    }

    /// Request with the changed parts of a saved field, `None` if nothing changed.
    pub fn update_request(&self, saved: &FieldDto, position: i32) -> Option<FieldUpdateRequest> {
        let request = FieldUpdateRequest {
            name: changed(&saved.name, &self.name),
            position: changed(&saved.position, &position),
            field_type: changed(&saved.field_type, &self.field_type),
            choice_list: changed_link(
                saved.choice_list.as_deref(),
                &self.choice_list_id,
                choice_list_iri,
            ),
            template: None,
            visibility: changed(&saved.visibility, &self.visibility),
        };
        let is_empty = request.name.is_none()
            && request.position.is_none()
            && request.field_type.is_none()
            && request.choice_list.is_none()
            && request.visibility.is_none();
        (!is_empty).then_some(request)
    }
}

/// All fields of the form.
#[derive(Clone, PartialEq, Default)]
pub struct DraftFields {
    pub rows: Vec<DraftField>,
    /// Ids of saved fields that the user removed and the server still has.
    pub removed: Vec<String>,
    next_key: u32,
}

impl DraftFields {
    pub fn from_dtos(fields: Vec<FieldDto>) -> Self {
        let mut list = Self::default();
        for field in fields {
            let row = list.add();
            row.name = field.name.clone();
            row.field_type = field.field_type.clone();
            row.choice_list_id = linked_id(field.choice_list.as_deref()).to_string();
            row.visibility = field.visibility.clone();
            row.saved = Some(field);
        }
        list
    }

    /// Appends an empty field.
    pub fn add(&mut self) -> &mut DraftField {
        self.next_key += 1;
        self.rows.push(DraftField {
            key: self.next_key,
            name: String::new(),
            field_type: "text".to_string(),
            choice_list_id: String::new(),
            visibility: "public".to_string(),
            saved: None,
        });
        self.rows.last_mut().expect("a row was just added")
    }

    /// Position of every row on the server, in the order of the rows.
    pub fn positions(&self) -> Vec<i32> {
        let saved = |row: &DraftField| row.saved.as_ref().map(|saved| saved.position);
        positions(self.rows.iter().map(saved))
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.rows.len() {
            let row = self.rows.remove(index);
            self.removed.extend(row.saved.map(|saved| saved.id));
        }
    }

    /// Records what the server has now. If the user removed the row while it was being created,
    /// the next save deletes it.
    pub fn mark_saved(&mut self, key: u32, saved: FieldDto) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.key == key) {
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

    fn field(id: &str, position: i32) -> FieldDto {
        serde_json::from_value(json!({
            "id": id, "name": format!("Field {id}"), "position": position, "type": "text",
            "template": "/api/templates/1", "owner": "", "visibility": "public",
            "finalVisibility": "public", "createdAt": ""
        }))
        .unwrap()
    }

    fn updates(fields: &DraftFields) -> Vec<serde_json::Value> {
        let rows = fields.rows.iter().zip(fields.positions());
        rows.filter_map(|(row, position)| row.update_request(row.saved.as_ref()?, position))
            .map(|request| serde_json::to_value(request).unwrap())
            .collect()
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let mut fields = DraftFields::from_dtos(vec![field("a", 1), field("b", 2)]);
        assert!(updates(&fields).is_empty());
        fields.rows[1].name = "Author".to_string();
        assert_eq!(updates(&fields), [json!({"name": "Author"})]);
    }

    #[test]
    fn created_and_removed_fields_are_remembered_for_a_retry() {
        let mut fields = DraftFields::from_dtos(vec![field("a", 1)]);
        fields.remove(0);
        let key = fields.add().key;
        assert_eq!(fields.removed, ["a"]);
        fields.mark_deleted("a");
        fields.mark_saved(key, field("b", 0));
        fields.remove(0);
        assert_eq!(fields.removed, ["b"]);
    }
}
