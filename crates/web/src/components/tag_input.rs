use koillection_shared::TagAutocompleteItem;
use web_sys::{HtmlInputElement, KeyboardEvent};
use yew::prelude::*;

use super::button::Button;
use super::field::Field;
use super::marks::Chip;
use super::page_task::spawn_page_task;
use crate::api;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedTag {
    /// `None` for a tag that does not exist yet.
    pub id: Option<String>,
    pub label: String,
}

impl SelectedTag {
    /// A tag of which only the name is known.
    pub fn typed(text: &str) -> Self {
        Self {
            id: None,
            label: text.trim().to_string(),
        }
    }
}

/// Adds `tag`, unless it has no name or is already there.
pub fn add_tag(tags: &mut Vec<SelectedTag>, tag: SelectedTag) {
    let exists = tags
        .iter()
        .any(|t| (t.id.is_some() && t.id == tag.id) || t.label.eq_ignore_ascii_case(&tag.label));
    if !exists && !tag.label.is_empty() {
        tags.push(tag);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TagInputIds {
    pub input: &'static str,
    pub add: &'static str,
    pub selected: &'static str,
    pub suggestions: &'static str,
}

#[derive(Properties, PartialEq)]
pub struct TagInputProps {
    pub tags: Vec<SelectedTag>,
    pub on_add: Callback<SelectedTag>,
    pub on_remove: Callback<SelectedTag>,
    /// The text in the field that is not a tag yet.
    pub text: String,
    pub on_text: Callback<String>,
    #[prop_or_default]
    pub optional: bool,
    /// Test ids. That of the field is also its id.
    pub ids: TagInputIds,
}

/// A field for any number of tags, with suggestions while the user types.
#[function_component(TagInput)]
pub fn tag_input(props: &TagInputProps) -> Html {
    let suggestions = use_state(Vec::<TagAutocompleteItem>::new);
    {
        let suggestions = suggestions.clone();
        use_effect_with(props.text.trim().to_string(), move |text| {
            let text = text.clone();
            spawn_page_task(async move {
                if text.is_empty() {
                    suggestions.set(Vec::new());
                } else if let Ok(found) = api::autocomplete_tags(&text).await {
                    suggestions.set(found);
                }
            })
        });
    }
    let on_add = {
        let on_add = props.on_add.clone();
        let on_text = props.on_text.clone();
        Callback::from(move |tag| {
            on_add.emit(tag);
            on_text.emit(String::new());
        })
    };
    let on_add_typed = {
        let on_add = on_add.clone();
        let text = props.text.clone();
        Callback::from(move |()| on_add.emit(SelectedTag::typed(&text)))
    };

    html! {
        <Field id={props.ids.input} label="Tags" optional={props.optional}>
            if !props.tags.is_empty() {
                <div class="chips" data-testid={props.ids.selected}>
                    { for props.tags.iter().map(|tag| {
                        let removed = tag.clone();
                        html! {
                            <Chip
                                key={tag.label.clone()}
                                name={tag.label.clone()}
                                on_remove={props.on_remove.reform(move |()| removed.clone())}
                            >
                                { &tag.label }
                            </Chip>
                        }
                    }) }
                </div>
            }
            <div class="with-button">
                <input
                    id={props.ids.input}
                    type="text"
                    autocomplete="off"
                    placeholder="Type to find or create a tag"
                    data-testid={props.ids.input}
                    value={props.text.clone()}
                    oninput={props.on_text.reform(|e: InputEvent| {
                        e.target_unchecked_into::<HtmlInputElement>().value()
                    })}
                    onkeydown={{
                        let on_add_typed = on_add_typed.clone();
                        Callback::from(move |e: KeyboardEvent| {
                            if e.key() == "Enter" {
                                e.prevent_default();
                                on_add_typed.emit(());
                            }
                        })
                    }}
                />
                <Button
                    onclick={on_add_typed.reform(|_: MouseEvent| ())}
                    test_id={props.ids.add}
                >
                    {"Add"}
                </Button>
            </div>
            if !suggestions.is_empty() {
                <div class="suggestions" data-testid={props.ids.suggestions}>
                    { for suggestions.iter().map(|found| {
                        let tag = SelectedTag {
                            id: Some(found.id.clone()),
                            label: found.label.clone(),
                        };
                        html! {
                            <Button
                                key={found.id.clone()}
                                small=true
                                onclick={on_add.reform(move |_: MouseEvent| tag.clone())}
                            >
                                { &found.label }
                            </Button>
                        }
                    }) }
                </div>
            }
        </Field>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_added_once() {
        let known = |id: &str, label: &str| SelectedTag {
            id: Some(id.to_string()),
            label: label.to_string(),
        };
        let mut tags = vec![known("1", "Folk")];
        for same in [
            SelectedTag::typed(" folk "),
            known("1", "Renamed"),
            SelectedTag::typed("  "),
        ] {
            add_tag(&mut tags, same);
        }
        assert_eq!(tags, [known("1", "Folk")]);
        add_tag(&mut tags, SelectedTag::typed(" Live "));
        assert_eq!(tags[1], SelectedTag::typed("Live"));
    }
}
