//! The custom fields of an item or a collection, with the label next to the value.

use koillection_shared::DatumDto;
use yew::prelude::*;

use crate::components::datum_display::view_value;
use crate::formats::{use_formats, Formats};

#[derive(Properties, PartialEq)]
pub struct FieldListProps {
    pub data: Vec<DatumDto>,
    /// Narrow and below a title of its own, in the panel of a list.
    #[prop_or_default]
    pub in_panel: bool,
    /// Opens the picture of the field with this id. Without it, pictures are not buttons.
    #[prop_or_default]
    pub on_picture: Option<Callback<String>>,
}

#[function_component(FieldList)]
pub fn field_list(props: &FieldListProps) -> Html {
    let formats = use_formats();
    let mut parts = Vec::new();
    let mut fields = Vec::new();
    for field in &props.data {
        let test_id = format!("datum-{}", field.id);
        // These two are not fields, so they stand between lists
        let between = match field.datum_type.as_str() {
            "section" => {
                let label = field.label.clone();
                if props.in_panel {
                    html! { <h4 class="fh" data-testid={test_id}>{ label }</h4> }
                } else {
                    html! { <h2 class="fh" data-testid={test_id}>{ label }</h2> }
                }
            }
            "blank-line" => html! { <div class="blank" data-testid={test_id} /> },
            _ => {
                fields.push(view_field(field, &formats, props.on_picture.as_ref()));
                continue;
            }
        };
        parts.push(view_fields(&mut fields));
        parts.push(between);
    }
    parts.push(view_fields(&mut fields));

    if props.data.is_empty() {
        return Html::default();
    }
    html! {
        <div class={classes!("fields", props.in_panel.then_some("narrow"))} data-testid="datum-list">
            { for parts }
        </div>
    }
}

fn view_fields(fields: &mut Vec<Html>) -> Html {
    if fields.is_empty() {
        return Html::default();
    }
    html! { <dl>{ for fields.drain(..) }</dl> }
}

fn view_field(field: &DatumDto, formats: &Formats, on_picture: Option<&Callback<String>>) -> Html {
    let label = field.label.clone().unwrap_or_default();
    let value = match field.datum_type.as_str() {
        "image" | "sign" => view_picture(field, &label, on_picture),
        "video" => match &field.video {
            Some(video) => {
                html! { <video controls=true preload="metadata" src={format!("/{video}")} /> }
            }
            None => html! { <span class="mute">{"No video uploaded"}</span> },
        },
        _ => view_value(&field.into(), formats),
    };
    html! {
        <div data-testid={format!("datum-{}", field.id)}>
            <dt>{ label }</dt>
            <dd>{ value }</dd>
        </div>
    }
}

fn view_picture(field: &DatumDto, label: &str, on_picture: Option<&Callback<String>>) -> Html {
    let small = field.image_small_thumbnail.as_deref();
    let Some(path) = small.or(field.image.as_deref()) else {
        return html! { <span class="mute">{"No image uploaded"}</span> };
    };
    let picture = html! { <img loading="lazy" src={format!("/{path}")} alt={label.to_string()} /> };
    match on_picture {
        Some(on_picture) => {
            let id = field.id.clone();
            html! {
                <button
                    type="button"
                    class="thumb"
                    aria-label={format!("Enlarge {label}")}
                    onclick={on_picture.reform(move |_: MouseEvent| id.clone())}
                >
                    { picture }
                </button>
            }
        }
        None => html! { <span class="thumb">{ picture }</span> },
    }
}
