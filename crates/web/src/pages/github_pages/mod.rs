//! The export of a static website to a git repository.

use std::rc::Rc;

use koillection_shared::GitHubPagesConfigDto;
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::field::{SaveBar, SavedMark};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{list_or_warning, use_load, view_warnings, Edited};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::states::{Message, MessageKind};
use crate::formats::use_formats;
use crate::logic::git_export_form::ExportForm;
use crate::logic::github_pages_labels::{site_address, waits_for_confirmation};

mod actions;
mod content;
mod questions;
mod repository;
mod site;
mod status;

use actions::use_export;
use content::Content;
use questions::ExportQuestions;
use repository::view_repository;
use site::view_site_options;
use status::ExportStatus;

const TITLE: &str = "Website in a git repository";

/// A callback that changes the form.
fn set<T: 'static>(
    form: &Edited<ExportForm>,
    change: impl Fn(&mut ExportForm, T) + 'static,
) -> Callback<T> {
    let form = form.clone();
    let change = Rc::new(change);
    Callback::from(move |value| {
        let change = change.clone();
        form.edit(move |form| change(form, value));
    })
}

/// An entry that can be published with everything inside it.
#[derive(Clone, PartialEq)]
struct Choice {
    id: String,
    name: String,
    visibility: String,
}

#[derive(Clone, Default, PartialEq)]
struct Lists {
    collections: Vec<Choice>,
    wishlists: Vec<Choice>,
    albums: Vec<Choice>,
}

#[derive(PartialEq)]
struct Loaded {
    config: GitHubPagesConfigDto,
    lists: Lists,
    warnings: Vec<String>,
}

async fn load() -> Result<Loaded, String> {
    let config = api::fetch_github_pages_config().await?;
    // What is selected stays selected, also if its name is not known
    let mut warnings = Vec::new();
    let choice = |id, name, visibility| Choice {
        id,
        name,
        visibility,
    };
    let collections = list_or_warning(
        api::fetch_all_collections().await,
        "collections",
        &mut warnings,
    );
    let wishlists = list_or_warning(api::fetch_all_wishlists().await, "wishlists", &mut warnings);
    let albums = list_or_warning(api::fetch_all_albums().await, "albums", &mut warnings);
    let lists = Lists {
        collections: collections
            .into_iter()
            .map(|c| choice(c.id, c.title, c.final_visibility))
            .collect(),
        wishlists: wishlists
            .into_iter()
            .map(|w| choice(w.id, w.name, w.final_visibility))
            .collect(),
        albums: albums
            .into_iter()
            .map(|a| choice(a.id, a.title, a.final_visibility))
            .collect(),
    };
    Ok(Loaded {
        config,
        lists,
        warnings,
    })
}

#[function_component(GitHubPagesExportPage)]
pub fn github_pages_export_page() -> Html {
    let loader = use_load(load);
    html! {
        <AppLayout title={TITLE}>
            <div class="narrow" data-testid="github-pages-page">
                <PageHead title={TITLE} />
                <p class="intro">{"Publishes your collections as a website that works without Koillection. Nobody needs access to this server to see it."}</p>
                { loader.view(|loaded| html! { <ExportPage {loaded} /> }) }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ExportPageProps {
    loaded: Rc<Loaded>,
}

#[function_component(ExportPage)]
fn export_page(props: &ExportPageProps) -> Html {
    let formats = use_formats();
    let confirm = use_state(|| None::<ConfirmRequest>);
    let export = use_export(&props.loaded.config);
    let config = &export.config;
    let unsaved = export.form.has_changes(config);

    let on_export = {
        let export = export.clone();
        Callback::from(move |confirmed| export.start(confirmed))
    };
    let act = |action: fn(&actions::Export)| {
        let export = export.clone();
        Callback::from(move |()| action(&export))
    };

    html! {
        <>
            if !config.git_available {
                <Message kind={MessageKind::Error} title="Git is not installed on the server">
                    <p>{"Without it nothing can be exported. Ask the administrator to install git, and openssh-client for SSH keys, then open this page again."}</p>
                </Message>
            }
            if let Some(ref err) = *export.error {
                <SaveError text={err.clone()} />
            }
            <ExportQuestions
                questions={(*export.questions).clone()}
                needs_confirmation={waits_for_confirmation(config)}
                needs_host_key={config.needs_host_key}
                can_connect={config.git_available && !config.repo_url.is_empty()}
                on_export={on_export.clone()}
                exporting={export.is_exporting()}
                on_test={act(actions::Export::test_connection)}
                testing={*export.testing}
                on_trust={act(actions::Export::trust_host_key)}
                on_cancel={act(|export| {
                    export.questions.edit(|questions| *questions = Default::default());
                })}
            />
            <ExportStatus
                config={(**config).clone()}
                {formats}
                exporting={export.is_exporting()}
                {unsaved}
                {on_export}
                on_refresh={act(actions::Export::refresh)}
            />
            { view_warnings(&props.loaded.warnings) }
            <Form onsubmit={act(actions::Export::save)} test_id="gh-pages-form">
                { view_repository(&export, &confirm) }
                <Content form={export.form.clone()} lists={props.loaded.lists.clone()} />
                { view_site_options(&export.form) }
                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*export.saving}
                        test_id="gh-save-btn"
                    >
                        { if *export.saving { "Saving..." } else { "Save" } }
                    </Button>
                    <SavedMark
                        shown={*export.has_saved && !unsaved}
                        test_id="gh-saved"
                    />
                    if let Some(address) = site_address(config) {
                        <a
                            class="btn"
                            href={address}
                            target="_blank"
                            rel="noopener noreferrer"
                            data-testid="gh-open-site"
                        >
                            { Icon::Public }{"Look at the website"}
                        </a>
                    }
                </SaveBar>
            </Form>
            <ConfirmDialog request={confirm} />
        </>
    }
}
