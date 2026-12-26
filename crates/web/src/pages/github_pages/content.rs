use koillection_shared::Feature;
use web_sys::HtmlInputElement;
use yew::prelude::*;

use super::actions::Actions;
use super::state::PageState;
use crate::components::features::IfFeature;
use crate::components::marks::view_visibility;
use crate::logic::github_pages_labels::warning_label;

/// What the site contains.
pub fn view_content(state: &PageState, actions: &Actions) -> Html {
    let PageState {
        collections,
        wishlists,
        albums,
        selected_collections,
        selected_wishlists,
        selected_albums,
        respect_public_only,
        vis_check,
        ..
    } = state.clone();
    let Actions { run_vis_check, .. } = actions.clone();
    let warning_total = vis_check
        .as_ref()
        .map(|vc| vc.non_public_root_count + vc.non_public_nested_count)
        .unwrap_or(0);

    html! {
        <section class="card" style="margin-bottom: 1.5rem;">
            <h2>{"Content to Export"}</h2>
            <p class="text-muted" style="margin-bottom: 1rem;">
                {"Select collections, wishlists, or albums to include. Selecting a parent automatically includes its nested sub-collections, items, wishes, and photos."}
            </p>

            <div class="form-group" style="margin-bottom: 1rem; padding: 0.75rem; border-radius: 6px; border: 1px solid var(--line);">
                <label style="display:flex;align-items:center;gap:0.5rem;cursor:pointer;">
                    <input
                        type="checkbox"
                        checked={*respect_public_only}
                        data-testid="gh-respect-public-only"
                        onchange={
                            let respect_public_only = respect_public_only.clone();
                            let selected_collections = selected_collections.clone();
                            let selected_wishlists = selected_wishlists.clone();
                            let selected_albums = selected_albums.clone();
                            let run_vis_check = run_vis_check.clone();
                            Callback::from(move |ev: Event| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                let val = input.checked();
                                respect_public_only.set(val);
                                run_vis_check.emit((
                                    (*selected_collections).clone(),
                                    (*selected_wishlists).clone(),
                                    (*selected_albums).clone(),
                                    val,
                                ));
                            })
                        }
                    />
                    <strong>{"Respect public visibility only"}</strong>
                </label>
                <small class="text-muted">
                    {"When checked, any internal or private items, sub-collections, custom fields, tags, wishes, or photos are automatically skipped during export. When unchecked, you are asked to confirm non-public content before it is published, and automated exports stop until you confirm if new non-public content appears."}
                </small>
            </div>

            // Non-public visibility warning banner
            if let Some(ref vc) = *vis_check {
                if vc.has_warnings {
                    <div
                        data-testid="gh-visibility-warning"
                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: var(--warn-soft);"
                    >
                        <strong>{"Visibility Warning: "}</strong>
                        {
                            if *respect_public_only {
                                format!(
                                    "{} selected root item(s) are not public (they will be skipped while 'Respect public visibility only' is enabled).",
                                    vc.non_public_root_count
                                )
                            } else {
                                format!(
                                    "Your current selection includes {} non-public selected root(s) and {} non-public nested element(s) that will be published publicly to GitHub Pages unless you enable 'Respect public visibility only'.",
                                    vc.non_public_root_count,
                                    vc.non_public_nested_count
                                )
                            }
                        }
                        if !vc.warnings.is_empty() {
                            <ul style="margin: 0.5rem 0 0 1.2rem; font-size: 0.88rem;">
                                { for vc.warnings.iter().take(10).map(|w| {
                                    html! {
                                        <li>{ warning_label(w) }</li>
                                    }
                                }) }
                                if warning_total > 10 {
                                    <li>{ format!("...and {} more", warning_total - 10) }</li>
                                }
                            </ul>
                        }
                    </div>
                }
            }

            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(260px, 1fr));gap:1.25rem;">
                // Collections list
                <div>
                    <h3>{ format!("Collections ({})", collections.len()) }</h3>
                    if collections.is_empty() {
                        <p class="text-muted">{"No collections found."}</p>
                    } else {
                        <div style="max-height:260px;overflow-y:auto;border:1px solid var(--line);border-radius:6px;padding:0.5rem;">
                            { for collections.iter().map(|col| {
                                let id = col.id.clone();
                                let checked = selected_collections.contains(&id);
                                let selected_collections = selected_collections.clone();
                                let selected_wishlists = selected_wishlists.clone();
                                let selected_albums = selected_albums.clone();
                                let respect_public_only = respect_public_only.clone();
                                let run_vis_check = run_vis_check.clone();
                                let onchange = Callback::from(move |ev: Event| {
                                    let input: HtmlInputElement = ev.target_unchecked_into();
                                    let mut next = (*selected_collections).clone();
                                    if input.checked() {
                                        next.insert(id.clone());
                                    } else {
                                        next.remove(&id);
                                    }
                                    run_vis_check.emit((
                                        next.clone(),
                                        (*selected_wishlists).clone(),
                                        (*selected_albums).clone(),
                                        *respect_public_only,
                                    ));
                                    selected_collections.set(next);
                                });
                                html! {
                                    <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                        <span style="display:flex;align-items:center;gap:0.45rem;">
                                            <input type="checkbox" {checked} {onchange} />
                                            <span>{ &col.title }</span>
                                        </span>
                                        { view_visibility(&col.final_visibility) }
                                    </label>
                                }
                            }) }
                        </div>
                    }
                </div>

                // Wishlists list
                <IfFeature feature={Feature::Wishlists}>
                    <div data-testid="github-pages-wishlists">
                        <h3>{ format!("Wishlists ({})", wishlists.len()) }</h3>
                        if wishlists.is_empty() {
                            <p class="text-muted">{"No wishlists found."}</p>
                        } else {
                            <div style="max-height:260px;overflow-y:auto;border:1px solid var(--line);border-radius:6px;padding:0.5rem;">
                                { for wishlists.iter().map(|wl| {
                                    let id = wl.id.clone();
                                    let checked = selected_wishlists.contains(&id);
                                    let selected_collections = selected_collections.clone();
                                    let selected_wishlists = selected_wishlists.clone();
                                    let selected_albums = selected_albums.clone();
                                    let respect_public_only = respect_public_only.clone();
                                    let run_vis_check = run_vis_check.clone();
                                    let onchange = Callback::from(move |ev: Event| {
                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                        let mut next = (*selected_wishlists).clone();
                                        if input.checked() {
                                            next.insert(id.clone());
                                        } else {
                                            next.remove(&id);
                                        }
                                        run_vis_check.emit((
                                            (*selected_collections).clone(),
                                            next.clone(),
                                            (*selected_albums).clone(),
                                            *respect_public_only,
                                        ));
                                        selected_wishlists.set(next);
                                    });
                                    html! {
                                        <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                            <span style="display:flex;align-items:center;gap:0.45rem;">
                                                <input type="checkbox" {checked} {onchange} />
                                                <span>{ &wl.name }</span>
                                            </span>
                                            { view_visibility(&wl.final_visibility) }
                                        </label>
                                    }
                                }) }
                            </div>
                        }
                    </div>
                </IfFeature>

                // Albums list
                <IfFeature feature={Feature::Albums}>
                    <div data-testid="github-pages-albums">
                        <h3>{ format!("Albums ({})", albums.len()) }</h3>
                        if albums.is_empty() {
                            <p class="text-muted">{"No albums found."}</p>
                        } else {
                            <div style="max-height:260px;overflow-y:auto;border:1px solid var(--line);border-radius:6px;padding:0.5rem;">
                                { for albums.iter().map(|alb| {
                                    let id = alb.id.clone();
                                    let checked = selected_albums.contains(&id);
                                    let selected_collections = selected_collections.clone();
                                    let selected_wishlists = selected_wishlists.clone();
                                    let selected_albums = selected_albums.clone();
                                    let respect_public_only = respect_public_only.clone();
                                    let run_vis_check = run_vis_check.clone();
                                    let onchange = Callback::from(move |ev: Event| {
                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                        let mut next = (*selected_albums).clone();
                                        if input.checked() {
                                            next.insert(id.clone());
                                        } else {
                                            next.remove(&id);
                                        }
                                        run_vis_check.emit((
                                            (*selected_collections).clone(),
                                            (*selected_wishlists).clone(),
                                            next.clone(),
                                            *respect_public_only,
                                        ));
                                        selected_albums.set(next);
                                    });
                                    html! {
                                        <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                            <span style="display:flex;align-items:center;gap:0.45rem;">
                                                <input type="checkbox" {checked} {onchange} />
                                                <span>{ &alb.title }</span>
                                            </span>
                                            { view_visibility(&alb.final_visibility) }
                                        </label>
                                    }
                                }) }
                            </div>
                        }
                    </div>
                </IfFeature>
            </div>
        </section>
    }
}
