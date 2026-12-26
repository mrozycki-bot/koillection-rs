//! What the columns of a CSV file become when it is imported.

use koillection_shared::{DatumType, ImportColumnMapping, ImportDraftDto, ImportMappingRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Name,
    Quantity,
    Tags,
    Visibility,
    Image,
    Field,
    Skip,
}

impl Role {
    /// With the value of the `<option>` and its label.
    pub const ALL: [(Self, &'static str, &'static str); 7] = [
        (Self::Name, "name", "Name"),
        (Self::Quantity, "quantity", "Quantity"),
        (Self::Tags, "tags", "Tags"),
        (Self::Visibility, "visibility", "Visibility"),
        (Self::Image, "image", "Image"),
        (Self::Field, "field", "New field"),
        (Self::Skip, "skip", "Do not import"),
    ];

    pub fn from_value(value: &str) -> Option<Self> {
        let mut all = Self::ALL.iter();
        all.find(|(_, own, _)| *own == value)
            .map(|(role, ..)| *role)
    }

    /// What the cells have to look like.
    pub fn help(self) -> Option<&'static str> {
        match self {
            Self::Quantity => Some("A whole number from 1. An empty cell means 1."),
            Self::Tags => Some("Separate tags with commas."),
            Self::Visibility => {
                Some("Public, internal or private. An empty cell means the same as the collection.")
            }
            Self::Image => Some("A web address, or the name of a file in the ZIP file."),
            Self::Name | Self::Field | Self::Skip => None,
        }
    }

    /// Whether only one column can have it.
    fn is_single(self) -> bool {
        !matches!(self, Self::Field | Self::Skip)
    }
}

/// What the cells of a field of this type have to look like.
pub fn field_help(datum_type: &str) -> Option<&'static str> {
    Some(match datum_type {
        "list" => {
            "Separate entries with commas. For entries that contain a comma, use a JSON array: \
             [\"Herbert, Frank\", \"Asimov, Isaac\"]"
        }
        "date" => "Like 2026-12-31.",
        "price" => "Like 8.50 EUR.",
        "rating" => "A whole number from 1 to 10.",
        "checkbox" => "1 for yes, 0 for no.",
        "country" => "A code of two letters, like PL.",
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub header: String,
    pub role: Role,
    /// Used only with [`Role::Field`], but kept so that nothing has to be entered again.
    pub field: ImportColumnMapping,
}

pub fn columns(draft: &ImportDraftDto) -> Vec<Column> {
    let single = [
        (draft.name_index, Role::Name),
        (draft.quantity_index, Role::Quantity),
        (draft.tags_index, Role::Tags),
        (draft.visibility_index, Role::Visibility),
        (draft.image_index, Role::Image),
    ];
    let headers = draft.headers.iter().enumerate();
    headers
        .map(|(index, header)| {
            let role = single.iter().find(|(column, _)| *column == Some(index));
            let field = draft.mapping.iter().find(|m| m.column_index == index);
            Column {
                header: header.clone(),
                role: match (role, field) {
                    (Some((_, role)), _) => *role,
                    (None, Some(_)) => Role::Field,
                    (None, None) => Role::Skip,
                },
                field: field.cloned().unwrap_or_else(|| new_field(index, header)),
            }
        })
        .collect()
}

/// Like the fields that the server suggests.
fn new_field(column_index: usize, header: &str) -> ImportColumnMapping {
    ImportColumnMapping {
        column_index,
        datum_type: DatumType::Text.as_str().to_string(),
        datum_label: header.to_string(),
        datum_visibility: "public".to_string(),
        datum_position: 0,
        create_corresponding_tags: false,
    }
}

/// Another column that had the role becomes a field, so that its cells are not lost unnoticed.
pub fn set_role(columns: &mut [Column], index: usize, role: Role) {
    for (other, column) in columns.iter_mut().enumerate() {
        if other == index {
            column.role = role;
        } else if column.role == role && role.is_single() {
            column.role = Role::Field;
        }
    }
}

pub fn mapping_request(columns: &[Column]) -> ImportMappingRequest {
    let index_of = |role| columns.iter().position(|column| column.role == role);
    let fields = columns.iter().filter(|column| column.role == Role::Field);
    ImportMappingRequest {
        name_index: index_of(Role::Name),
        quantity_index: index_of(Role::Quantity),
        image_index: index_of(Role::Image),
        tags_index: index_of(Role::Tags),
        visibility_index: index_of(Role::Visibility),
        mapping: fields
            .zip(1..)
            .map(|(column, position)| ImportColumnMapping {
                datum_position: position,
                ..column.field.clone()
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> ImportDraftDto {
        let headers = ["title", "artist", "", "copies"];
        ImportDraftDto {
            id: "1".to_string(),
            collection_id: "2".to_string(),
            filename: "records.csv".to_string(),
            headers: headers.map(String::from).to_vec(),
            row_count: 3,
            name_index: None,
            quantity_index: Some(3),
            image_index: None,
            tags_index: None,
            visibility_index: None,
            mapping: vec![
                new_field(0, "title"),
                ImportColumnMapping {
                    datum_type: "list".to_string(),
                    datum_visibility: "private".to_string(),
                    ..new_field(1, "artist")
                },
            ],
            archive_entries: Vec::new(),
        }
    }

    fn roles(columns: &[Column]) -> Vec<Role> {
        columns.iter().map(|column| column.role).collect()
    }

    #[test]
    fn columns_start_with_what_the_server_found() {
        let columns = columns(&draft());
        assert_eq!(
            roles(&columns),
            [Role::Field, Role::Field, Role::Skip, Role::Quantity]
        );
        assert_eq!(columns[3].field.datum_label, "copies");
    }

    #[test]
    fn a_role_moves_from_one_column_to_another() {
        let mut columns = columns(&draft());
        set_role(&mut columns, 0, Role::Name);
        set_role(&mut columns, 1, Role::Name);
        assert_eq!(roles(&columns)[..2], [Role::Field, Role::Name]);
        set_role(&mut columns, 0, Role::Skip);
        assert_eq!(roles(&columns)[..3], [Role::Skip, Role::Name, Role::Skip]);
    }

    #[test]
    fn the_request_keeps_the_settings_of_fields() {
        let mut columns = columns(&draft());
        set_role(&mut columns, 0, Role::Name);
        let request = mapping_request(&columns);
        assert_eq!(request.name_index, Some(0));
        assert_eq!(request.quantity_index, Some(3));
        assert_eq!(request.tags_index, None);
        let [field] = &request.mapping[..] else {
            panic!("only the artist is a field");
        };
        assert_eq!((field.column_index, field.datum_position), (1, 1));
        assert_eq!(field.datum_type, "list");
        assert_eq!(field.datum_visibility, "private");
    }

    #[test]
    fn every_role_has_its_own_value() {
        for (role, value, _) in Role::ALL {
            assert_eq!(Role::from_value(value), Some(role));
        }
        assert_eq!(Role::from_value(""), None);
    }
}
