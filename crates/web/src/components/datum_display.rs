use koillection_shared::DatumDto;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct DatumDisplayListProps {
    pub data: Vec<DatumDto>,
}

#[function_component(DatumDisplayList)]
pub fn datum_display_list(props: &DatumDisplayListProps) -> Html {
    let lightbox_img = use_state(|| None::<String>);

    if props.data.is_empty() {
        return Html::default();
    }

    html! {
        <div class="card datum-list-card" data-testid="datum-list">
            <h3 style="margin-bottom: 0.75rem;">{"Additional Data"}</h3>
            <div class="datum-list">
                { for props.data.iter().map(|d| render_datum_row(d, &lightbox_img)) }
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

fn render_datum_row(d: &DatumDto, lightbox_img: &UseStateHandle<Option<String>>) -> Html {
    let label = d.label.as_deref().unwrap_or("");
    let val = d.value.as_deref().unwrap_or("");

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
        "file" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value">
                    if let Some(ref file_path) = d.file {
                        <a
                            href={format!("/{file_path}")}
                            download={d.original_filename.clone().unwrap_or_else(|| "download".to_string())}
                            class="btn btn-secondary btn-sm"
                        >
                            { d.original_filename.as_deref().unwrap_or(file_path.as_str()) }
                        </a>
                    } else {
                        <span class="text-muted">{"No file uploaded"}</span>
                    }
                </div>
            </div>
        },
        "rating" => {
            let score = val.parse::<u8>().unwrap_or(0).min(10);
            let stars: String = (0..10).map(|i| if i < score { '★' } else { '☆' }).collect();
            html! {
                <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                    <div class="datum-label">{ label }</div>
                    <div class="datum-value">
                        <span class="datum-stars">{ stars }</span>
                        <span class="text-muted" style="margin-left: 0.4rem;">
                            { format!("{score}/10") }
                        </span>
                    </div>
                </div>
            }
        }
        "price" => {
            let formatted = match d.currency.as_deref().filter(|c| !c.is_empty()) {
                Some(curr) => format!("{val} {curr}"),
                None => val.to_string(),
            };
            html! {
                <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                    <div class="datum-label">{ label }</div>
                    <div class="datum-value"><strong>{ formatted }</strong></div>
                </div>
            }
        }
        "checkbox" => {
            let checked = val == "1";
            html! {
                <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                    <div class="datum-label">{ label }</div>
                    <div class="datum-value">
                        <span class={if checked { "badge badge-public" } else { "badge" }}>
                            { if checked { "Yes ✓" } else { "No ✗" } }
                        </span>
                    </div>
                </div>
            }
        }
        "link" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value">
                    if !val.is_empty() {
                        <a href={val.to_string()} target="_blank" rel="noopener noreferrer">
                            { val }
                        </a>
                    }
                </div>
            </div>
        },
        "country" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value">
                    <span class="badge">{ val }</span>
                </div>
            </div>
        },
        "list" | "choice-list" => {
            let items: Vec<String> =
                serde_json::from_str::<Vec<String>>(val).unwrap_or_else(|_| {
                    if val.is_empty() {
                        Vec::new()
                    } else {
                        vec![val.to_string()]
                    }
                });
            html! {
                <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                    <div class="datum-label">{ label }</div>
                    <div class="datum-value datum-chips">
                        { for items.iter().map(|item| html! {
                            <span class="badge">{ item }</span>
                        }) }
                    </div>
                </div>
            }
        }
        "textarea" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value" style="white-space: pre-wrap;">{ val }</div>
            </div>
        },
        "markdown" => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value datum-markdown">
                    { render_simple_markdown(val) }
                </div>
            </div>
        },
        _ => html! {
            <div class="datum-row" data-testid={format!("datum-{}", d.id)}>
                <div class="datum-label">{ label }</div>
                <div class="datum-value">{ val }</div>
            </div>
        },
    }
}

/// Safe, dependency-free Markdown line renderer (headings, bullet lists, paragraphs).
fn render_simple_markdown(src: &str) -> Html {
    html! {
        <>
            { for src.lines().map(|line| {
                let trimmed = line.trim();
                if let Some(h) = trimmed.strip_prefix("### ") {
                    html! { <h5>{ h }</h5> }
                } else if let Some(h) = trimmed.strip_prefix("## ") {
                    html! { <h4>{ h }</h4> }
                } else if let Some(h) = trimmed.strip_prefix("# ") {
                    html! { <h3>{ h }</h3> }
                } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
                    html! { <div class="md-li">{ format!("• {item}") }</div> }
                } else if trimmed.is_empty() {
                    html! { <br /> }
                } else {
                    html! { <p>{ line }</p> }
                }
            }) }
        </>
    }
}
