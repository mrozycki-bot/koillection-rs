use koillection_shared::list_value::shown_list_entries;
use koillection_shared::{ColumnValueDto, DatumDto, ImportPreviewDatumDto};
use yew::prelude::*;

use crate::components::icon::Icon;
use crate::components::markdown::Markdown;
use crate::components::marks::view_stars;
use crate::formats::{use_formats, Formats};
use crate::logic::markdown::safe_url;

#[derive(Properties, PartialEq)]
pub struct DatumDisplayListProps {
    pub data: Vec<DatumDto>,
}

#[function_component(DatumDisplayList)]
pub fn datum_display_list(props: &DatumDisplayListProps) -> Html {
    let lightbox_img = use_state(|| None::<String>);
    let formats = use_formats();

    if props.data.is_empty() {
        return Html::default();
    }

    html! {
        <div class="card datum-list-card" data-testid="datum-list">
            <h3 style="margin-bottom: 0.75rem;">{"Additional Data"}</h3>
            <div class="datum-list">
                { for props.data.iter().map(|d| render_datum_row(d, &formats, &lightbox_img)) }
            </div>

            if let Some(ref img_url) = *lightbox_img {
                <div
                    class="lightbox-overlay"
                    data-testid="datum-lightbox"
                    onclick={{
                        let lightbox_img = lightbox_img.clone();
                        Callback::from(move |_| lightbox_img.set(None))
                    }}
                >
                    <img src={img_url.clone()} alt="Datum full size" />
                </div>
            }
        </div>
    }
}

fn render_datum_row(
    d: &DatumDto,
    formats: &Formats,
    lightbox_img: &UseStateHandle<Option<String>>,
) -> Html {
    let label = d.label.as_deref().unwrap_or("");

    match d.datum_type.as_str() {
        "blank-line" => html! {
            <div class="datum-blank-line" data-testid={format!("datum-{}", d.id)} />
        },
        "section" => html! {
            <div class="datum-section-heading" data-testid={format!("datum-{}", d.id)}>
                <h4>{ label }</h4>
            </div>
        },
        "image" | "sign" => {
            let thumb = d.image_small_thumbnail.as_deref().or(d.image.as_deref());
            let full = d.image.as_deref().map(|p| format!("/{p}"));
            html! {
                <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                    <div class="datum-label">
                        { label }
                        if d.datum_type == "sign" {
                            <span class="badge" style="margin-left: 0.4rem;">{"Signature"}</span>
                        }
                    </div>
                    <div class="datum-value">
                        if let Some(t) = thumb {
                            <img
                                loading="lazy"
                                src={format!("/{t}")}
                                alt={label.to_string()}
                                class="datum-thumb"
                                onclick={{
                                    let lightbox_img = lightbox_img.clone();
                                    let full = full.clone();
                                    Callback::from(move |_| lightbox_img.set(full.clone()))
                                }}
                            />
                        } else {
                            <span class="text-muted">{"No image uploaded"}</span>
                        }
                    </div>
                </div>
            }
        }
        "video" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value">
                    if let Some(ref vid) = d.video {
                        <video controls=true class="datum-video" src={format!("/{vid}")} />
                    } else {
                        <span class="text-muted">{"No video uploaded"}</span>
                    }
                </div>
            </div>
        },
        _ => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                { view_field_value(&d.into(), formats) }
            </div>
        },
    }
}

/// Value of a field that is not an image, a video or a part of the layout.
pub struct FieldValue<'a> {
    datum_type: &'a str,
    value: &'a str,
    currency: Option<&'a str>,
    file: Option<&'a str>,
    original_filename: Option<&'a str>,
}

macro_rules! impl_from_field {
    ($($dto:ty),+) => {
        $(impl<'a> From<&'a $dto> for FieldValue<'a> {
            fn from(field: &'a $dto) -> Self {
                Self {
                    datum_type: &field.datum_type,
                    value: field.value.as_deref().unwrap_or_default(),
                    currency: field.currency.as_deref(),
                    file: field.file.as_deref(),
                    original_filename: field.original_filename.as_deref(),
                }
            }
        })+
    };
}

impl_from_field!(DatumDto, ColumnValueDto);

impl<'a> From<&'a ImportPreviewDatumDto> for FieldValue<'a> {
    fn from(field: &'a ImportPreviewDatumDto) -> Self {
        Self {
            datum_type: &field.datum_type,
            value: field.value.as_deref().unwrap_or_default(),
            currency: field.currency.as_deref(),
            file: None,
            original_filename: None,
        }
    }
}

/// The value of a field on a page.
pub fn view_value(field: &FieldValue, formats: &Formats) -> Html {
    let val = field.value;
    match field.datum_type {
        "file" => match field.file {
            Some(path) => html! {
                <a
                    href={format!("/{path}")}
                    download={field.original_filename.unwrap_or("download").to_string()}
                    class="btn sm"
                >
                    { Icon::Download }
                    { field.original_filename.unwrap_or(path) }
                </a>
            },
            None => html! { <span class="mute">{"No file uploaded"}</span> },
        },
        "rating" => {
            let score = parse_score(val);
            html! { <>{ view_stars(score) }<small class="score">{ format!("{score}/10") }</small></> }
        }
        "checkbox" if val == "1" => html! { <span class="st ok">{ Icon::Check }{"Yes"}</span> },
        "checkbox" => html! { <span class="st mute">{ Icon::Close }{"No"}</span> },
        _ if val.is_empty() => Html::default(),
        "price" => html! { <b>{ formats.price(val, field.currency) }</b> },
        "date" => html! { formats.day(val) },
        // Visitors see links that another user has entered
        "link" => match safe_url(val) {
            Some(url) => html! {
                <a class="a" href={url.to_string()} target="_blank" rel="noopener noreferrer">
                    { val }
                </a>
            },
            None => html! { val },
        },
        "country" => html! { formats.country(val) },
        "list" => html! {
            <ul class="entry-list">
                { for shown_list_entries(val).iter().map(|entry| html! { <li>{ entry }</li> }) }
            </ul>
        },
        "choice-list" => html! {
            <span class="chips">
                { for shown_list_entries(val).iter().map(|entry| html! {
                    <span class="chip">{ entry }</span>
                }) }
            </span>
        },
        "textarea" => html! { <div class="pre">{ val }</div> },
        "markdown" => html! { <Markdown text={val.to_string()} /> },
        _ => html! { val },
    }
}

/// The value for a cell of a table, where numbers next to stars and bold prices are too much.
pub fn view_cell(field: &FieldValue, formats: &Formats) -> Html {
    match field.datum_type {
        "rating" => view_stars(parse_score(field.value)),
        "price" if !field.value.is_empty() => {
            html! { formats.price(field.value, field.currency) }
        }
        _ => view_value(field, formats),
    }
}

fn parse_score(value: &str) -> u8 {
    value.parse().unwrap_or(0).min(10)
}

pub fn view_field_value(field: &FieldValue, formats: &Formats) -> Html {
    html! { <div class="datum-value">{ view_value(field, formats) }</div> }
}

/// A field below the name of an entry: one line, without its label unless the value alone says
/// nothing. It must not contain links, because it is part of one.
pub fn view_short_value(field: &ColumnValueDto, formats: &Formats) -> Html {
    let value = field.value.as_deref().unwrap_or_default();
    let label = &field.label;
    let text = match field.datum_type.as_str() {
        "rating" => return view_stars(parse_score(value)),
        "checkbox" => format!("{label}: {}", if value == "1" { "Yes" } else { "No" }),
        "price" => formats.price(value, field.currency.as_deref()),
        "date" => formats.day(value),
        "country" => formats.country(value),
        "list" | "choice-list" => shown_list_entries(value).join(", "),
        "file" => field.original_filename.clone().unwrap_or_default(),
        _ => value.to_string(),
    };
    if text.is_empty() {
        return Html::default();
    }
    html! { <span class="val" title={label.clone()}>{ text }</span> }
}
