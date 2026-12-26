use koillection_shared::{BatchTaggingRequest, CollectionDto, TagAutocompleteItem};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, KeyboardEvent};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct BatchTaggingProps {
    pub id: String,
}

#[function_component(BatchTaggingPage)]
pub fn batch_tagging_page(props: &BatchTaggingProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let collection = use_state(|| None::<CollectionDto>);
    let tag_input = use_state(String::new);
    let selected_tags = use_state(Vec::<String>::new);
    let suggestions = use_state(Vec::<TagAutocompleteItem>::new);
    let recursive = use_state(|| false);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let collection = collection.clone();
        let error = error.clone();
        use_effect_with(id, move |col_id| {
            let col_id = col_id.clone();
            spawn_local(async move {
                match api::fetch_collection(&col_id).await {
                    Ok(col) => collection.set(Some(col)),
                    Err(err) => error.set(Some(err)),
                }
            });
            || ()
        });
    }

    let add_tag_label = {
        let tag_input = tag_input.clone();
        let selected_tags = selected_tags.clone();
        let suggestions = suggestions.clone();
        Callback::from(move |label: String| {
            let trimmed = label.trim().to_string();
            if !trimmed.is_empty() {
                let mut next = (*selected_tags).clone();
                if !next.iter().any(|t| t.eq_ignore_ascii_case(&trimmed)) {
                    next.push(trimmed);
                    selected_tags.set(next);
                }
            }
            tag_input.set(String::new());
            suggestions.set(Vec::new());
        })
    };

    let on_input = {
        let tag_input = tag_input.clone();
        let suggestions = suggestions.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let val = input.value();
            tag_input.set(val.clone());
            let suggestions = suggestions.clone();
            if val.trim().is_empty() {
                suggestions.set(Vec::new());
            } else {
                spawn_local(async move {
                    if let Ok(found) = api::autocomplete_tags(val.trim()).await {
                        suggestions.set(found);
                    }
                });
            }
        })
    };

    let on_keydown = {
        let tag_input = tag_input.clone();
        let add_tag_label = add_tag_label.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                add_tag_label.emit((*tag_input).clone());
            }
        })
    };

    let on_submit = {
        let col_id = props.id.clone();
        let tag_input = tag_input.clone();
        let selected_tags = selected_tags.clone();
        let recursive = recursive.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let mut tags = (*selected_tags).clone();
            let pending = tag_input.trim().to_string();
            if !pending.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&pending)) {
                tags.push(pending);
            }
            if tags.is_empty() {
                error.set(Some("Please enter at least one tag.".to_string()));
                return;
            }

            submitting.set(true);
            error.set(None);
            let col_id = col_id.clone();
            let rec = *recursive;
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let req = BatchTaggingRequest {
                    tags,
                    recursive: rec,
                };
                match api::batch_tag_collection(&col_id, &req).await {
                    Ok(_) => {
                        submitting.set(false);
                        navigator.push(&Route::CollectionDetail { id: col_id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let title = collection
        .as_ref()
        .map(|c| format!("Batch Tagging: {}", c.title))
        .unwrap_or_else(|| "Batch Tagging".to_string());

    html! {
        <AppLayout title={title.clone()}>
            <div class="card" data-testid="batch-tagging-page">
                <h1>{ title }</h1>
                <p style="margin-bottom:1rem;color:var(--mute);">
                    {"Enter tag labels to attach to all items in this collection. New tags will be created automatically."}
                </p>

                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="batch-tagging-error">{ err }</div>
                }

                <form onsubmit={on_submit} data-testid="batch-tagging-form">
                    <div class="form-group">
                        <label for="batch-tag-input">{"Tags"}</label>
                        <div style="display:flex;gap:0.5rem;">
                            <input
                                id="batch-tag-input"
                                type="text"
                                placeholder="Type a tag name and press Enter..."
                                data-testid="batch-tag-input"
                                value={(*tag_input).clone()}
                                oninput={on_input}
                                onkeydown={on_keydown}
                            />
                            <button
                                type="button"
                                class="btn btn-secondary"
                                data-testid="batch-tag-add-btn"
                                onclick={{
                                    let tag_input = tag_input.clone();
                                    let add_tag_label = add_tag_label.clone();
                                    Callback::from(move |_| add_tag_label.emit((*tag_input).clone()))
                                }}
                            >
                                {"Add"}
                            </button>
                        </div>

                        if !suggestions.is_empty() {
                            <div
                                class="card"
                                style="margin-top:0.25rem;padding:0.25rem;display:flex;flex-wrap:wrap;gap:0.25rem;"
                                data-testid="batch-tag-suggestions"
                            >
                                { for suggestions.iter().map(|s| {
                                    let lbl = s.label.clone();
                                    let add_tag_label = add_tag_label.clone();
                                    html! {
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            onclick={Callback::from(move |_| add_tag_label.emit(lbl.clone()))}
                                        >
                                            { &s.label }
                                        </button>
                                    }
                                }) }
                            </div>
                        }
                    </div>

                    if !selected_tags.is_empty() {
                        <div
                            style="display:flex;flex-wrap:wrap;gap:0.5rem;margin-bottom:1rem;"
                            data-testid="batch-tag-selected"
                        >
                            { for selected_tags.iter().enumerate().map(|(idx, lbl)| {
                                let selected_tags = selected_tags.clone();
                                html! {
                                    <span class="badge" style="display:inline-flex;align-items:center;gap:0.35rem;">
                                        { lbl }
                                        <button
                                            type="button"
                                            style="background:none;border:none;cursor:pointer;font-weight:bold;padding:0;"
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*selected_tags).clone();
                                                if idx < next.len() {
                                                    next.remove(idx);
                                                    selected_tags.set(next);
                                                }
                                            })}
                                        >
                                            {"×"}
                                        </button>
                                    </span>
                                }
                            }) }
                        </div>
                    }

                    <div class="form-group">
                        <label style="display:flex;align-items:center;gap:0.5rem;cursor:pointer;">
                            <input
                                type="checkbox"
                                data-testid="batch-tag-recursive"
                                checked={*recursive}
                                onchange={{
                                    let recursive = recursive.clone();
                                    Callback::from(move |e: Event| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        recursive.set(input.checked());
                                    })
                                }}
                            />
                            {"Also tag items in subcollections (recursive)"}
                        </label>
                    </div>

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="batch-tag-submit"
                        >
                            { if *submitting { "Applying..." } else { "Apply Tags" } }
                        </button>
                        <Link<Route>
                            to={Route::CollectionDetail { id: props.id.clone() }}
                            classes="btn btn-secondary"
                        >
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
