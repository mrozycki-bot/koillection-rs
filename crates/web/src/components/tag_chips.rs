use std::collections::HashMap;

use koillection_shared::{extract_id_from_iri, TagDto};
use yew::prelude::*;

use super::nav_link::NavLink;
use super::page_task::spawn_page_task;
use crate::api;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagChipsProps {
    pub tags: Vec<TagDto>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
    /// The owner of the tags, on a page for visitors. Those do not see the categories.
    #[prop_or_default]
    pub owner: Option<AttrValue>,
    /// For a page that has nothing but tags.
    #[prop_or_default]
    pub large: bool,
}

/// Links to tags, with a dot in the colour of their category.
#[function_component(TagChips)]
pub fn tag_chips(props: &TagChipsProps) -> Html {
    let colours = use_state(HashMap::<String, String>::new);
    let has_category = props.owner.is_none() && props.tags.iter().any(|tag| tag.category.is_some());
    {
        let colours = colours.clone();
        use_effect_with(has_category, move |has_category| {
            let task = has_category.then(|| {
                spawn_page_task(async move {
                    // Without them, the tags just have no dots
                    if let Ok(categories) = api::fetch_all_tag_categories().await {
                        let colour = |c: koillection_shared::TagCategoryDto| (c.id, c.color);
                        colours.set(categories.into_iter().map(colour).collect());
                    }
                })
            });
            move || {
                if let Some(cancel) = task {
                    cancel();
                }
            }
        });
    }

    if props.tags.is_empty() {
        return Html::default();
    }
    let route = |id: String| match &props.owner {
        Some(owner) => Route::SharedTagDetail {
            username: owner.to_string(),
            id,
        },
        None => Route::TagDetail { id },
    };
    html! {
        <div class={classes!("chips", props.large.then_some("large"))} data-testid={props.test_id.clone()}>
            { for props.tags.iter().map(|tag| {
                let category = tag.category.as_deref().map(extract_id_from_iri);
                let colour = category.and_then(|id| colours.get(id));
                html! {
                    <NavLink
                        key={tag.id.clone()}
                        class="chip"
                        to={route(tag.id.clone())}
                    >
                        if let Some(colour) = colour {
                            <i style={format!("background: #{}", colour.trim_start_matches('#'))} />
                        }
                        { &tag.label }
                    </NavLink>
                }
            }) }
        </div>
    }
}
