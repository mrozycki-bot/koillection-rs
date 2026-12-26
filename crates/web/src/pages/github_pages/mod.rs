//! The export of a static website to a git repository.

use web_sys::Element;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::components::confirm_dialog::ConfirmDialog;
use crate::components::form_state::{view_load_error, view_loading, view_warnings};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::formats::use_formats;
use crate::router::Route;
use actions::{page_actions, Actions};
use content::view_content;
use questions::{view_confirmation, view_waiting};
use repository::view_repository;
use site::view_site_options;
use state::{use_initial_load, use_page_state, PageState};
use status::view_status;

mod actions;
mod content;
mod questions;
mod repository;
mod site;
mod state;
mod status;

#[function_component(GitHubPagesExportPage)]
pub fn github_pages_export_page() -> Html {
    let formats = use_formats();
    let state = use_page_state();
    use_initial_load(&state);
    let actions = page_actions(&state);
    let PageState {
        loading,
        load_error,
        load_attempt,
        load_warnings,
        saving,
        triggering,
        confirm,
        error,
        notice,
        config,
        pending_confirm_msg,
        ..
    } = state.clone();
    let Actions {
        on_save,
        on_trigger_click,
        ..
    } = actions.clone();

    let confirm_box = use_node_ref();
    {
        // The review button is at the top of the page, far from the confirmation box
        let confirm_box = confirm_box.clone();
        use_effect_with(pending_confirm_msg.is_some(), move |shown| {
            if let Some(el) = confirm_box.cast::<Element>().filter(|_| *shown) {
                el.scroll_into_view();
            }
        });
    }

    let git_available = config.as_ref().map(|c| c.git_available).unwrap_or(true);

    html! {
        <AppLayout title="Export to GitHub Pages">
            <div data-testid="github-pages-page">
                <div class="page-header">
                    <h1>{"Export to GitHub Pages"}</h1>
                    <div class="page-actions">
                        <Link<Route> to={Route::Tools} classes="btn btn-secondary">
                            {"Back to Tools"}
                        </Link<Route>>
                    </div>
                </div>

                <p class="text-muted" style="margin-bottom: 1.25rem;">
                    {"Automatically build and push selected collections, wishlists, and albums as a static HTML site to a GitHub repository so others can browse them without exposing your Koillection server."}
                </p>

                if !git_available {
                    <Message kind={MessageKind::Error}>
                        {"The git CLI binary was not found on the server PATH. Install git (and openssh-client for SSH deploy keys) to enable pushing to GitHub."}
                    </Message>
                }

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }
                if let Some(ref msg) = *notice {
                    <Message kind={MessageKind::Ok}>
                        { msg }
                    </Message>
                }
                { view_waiting(&state, &actions) }

                if *loading {
                    { view_loading() }
                } else if let Some(ref err) = *load_error {
                    { view_load_error(err, {
                        let load_attempt = load_attempt.clone();
                        Callback::from(move |()| load_attempt.set(*load_attempt + 1))
                    }) }
                } else {
                    { view_warnings(&load_warnings) }
                    <form onsubmit={on_save} data-testid="gh-pages-form">
                        { view_repository(&state, &actions) }
                        { view_content(&state, &actions) }
                        { view_site_options(&state) }

                        // Save & Manual Export Actions
                        <div class="page-actions" style="margin-bottom: 1.5rem;">
                            <button
                                type="submit"
                                class="btn btn-primary"
                                disabled={*saving}
                                data-testid="gh-save-btn"
                            >
                                { if *saving { "Saving..." } else { "Save Configuration" } }
                            </button>
                            <button
                                type="button"
                                class="btn btn-secondary"
                                disabled={*triggering || !git_available}
                                onclick={on_trigger_click}
                                data-testid="gh-export-now-btn"
                            >
                                { if *triggering { "Exporting..." } else { "Export Now" } }
                            </button>
                        </div>
                    </form>

                    { view_confirmation(&state, &actions, &confirm_box) }
                    { view_status(&state, &actions, &formats) }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
