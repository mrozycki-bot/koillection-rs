use std::collections::BTreeSet;

use koillection_shared::{Feature, GitHubPagesVisibilityCheckResponse};
use yew::prelude::*;

use crate::api;
use crate::components::features::IfFeature;
use crate::components::field::Checkbox;
use crate::components::form_state::Edited;
use crate::components::marks::visibility_name;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Message, MessageKind};
use crate::logic::git_export_form::{ExportForm, Selection};
use crate::logic::github_pages_labels::{selection_warning, warning_label};

use super::{set, Choice, Lists};

/// Entries that the warning names.
const NAMED: usize = 10;

#[derive(Properties, PartialEq)]
pub struct ContentProps {
    pub form: Edited<ExportForm>,
    pub lists: Lists,
}

/// What the website contains.
#[function_component(Content)]
pub fn content(props: &ContentProps) -> Html {
    let ContentProps { form, lists } = props;
    let selection = &form.selection;
    let check = use_state(|| None::<GitHubPagesVisibilityCheckResponse>);
    {
        let check = check.clone();
        use_effect_with(selection.clone(), move |selection| {
            let request = selection.check_request();
            spawn_page_task(async move {
                if let Ok(result) = api::check_github_pages_visibility(&request).await {
                    check.set(Some(result));
                }
            })
        });
    }
    html! {
        <section>
            <h2>{"What to publish"}</h2>
            <Checkbox
                label="Only what is public"
                help="Internal and private entries, fields and tags are left out, whatever is ticked below. If this is off, Koillection asks you before it publishes any of them, and automatic exports wait for your answer."
                checked={selection.public_only}
                onchange={set(form, |form, on| form.selection.public_only = on)}
                test_id="gh-respect-public-only"
            />
            if let Some(check) = (*check).as_ref().filter(|check| check.has_warnings) {
                <Message
                    kind={MessageKind::Warning}
                    title={if selection.public_only {
                        "Some ticked entries are left out"
                    } else {
                        "This selection is not only public"
                    }}
                    test_id="gh-visibility-warning"
                >
                    <p>
                        { selection_warning(
                            check.non_public_root_count,
                            check.non_public_nested_count,
                            selection.public_only,
                        ) }
                    </p>
                    if !check.warnings.is_empty() {
                        <ul>
                            { for check.warnings.iter().take(NAMED).map(|entry| html! {
                                <li>{ warning_label(entry) }</li>
                            }) }
                            if let Some(more) = (check.non_public_root_count + check.non_public_nested_count)
                                .checked_sub(NAMED)
                                .filter(|more| *more > 0)
                            {
                                <li>{ format!("and {more} more") }</li>
                            }
                        </ul>
                    }
                </Message>
            }
            <p class="help">{"A ticked entry brings everything inside it: collections with their items, wishlists with their wishes, albums with their photos."}</p>
            <div class="picks">
                { view_choices(form, "Collections", &lists.collections, |selection| &mut selection.collections, &selection.collections) }
                <IfFeature feature={Feature::Wishlists}>
                    <div data-testid="github-pages-wishlists">
                        { view_choices(form, "Wishlists", &lists.wishlists, |selection| &mut selection.wishlists, &selection.wishlists) }
                    </div>
                </IfFeature>
                <IfFeature feature={Feature::Albums}>
                    <div data-testid="github-pages-albums">
                        { view_choices(form, "Albums", &lists.albums, |selection| &mut selection.albums, &selection.albums) }
                    </div>
                </IfFeature>
            </div>
        </section>
    }
}

fn view_choices(
    form: &Edited<ExportForm>,
    title: &'static str,
    choices: &[Choice],
    ids: fn(&mut Selection) -> &mut BTreeSet<String>,
    ticked: &BTreeSet<String>,
) -> Html {
    let count = choices.iter().filter(|c| ticked.contains(&c.id)).count();
    html! {
        <fieldset>
            <legend>
                { title }
                if !choices.is_empty() {
                    <span>{ format!(" {count} of {}", choices.len()) }</span>
                }
            </legend>
            if choices.is_empty() {
                <p class="help">{ format!("There are no {}.", title.to_lowercase()) }</p>
            } else {
                <ul class="plain">
                    { for choices.iter().map(|choice| {
                        let id = choice.id.clone();
                        let onchange = set(form, move |form, on| {
                            let ids = ids(&mut form.selection);
                            if on {
                                ids.insert(id.clone());
                            } else {
                                ids.remove(&id);
                            }
                        });
                        html! {
                            <li key={choice.id.clone()}>
                                <Checkbox
                                    label={choice.name.clone()}
                                    help={visibility_name(&choice.visibility)}
                                    checked={ticked.contains(&choice.id)}
                                    {onchange}
                                />
                            </li>
                        }
                    }) }
                </ul>
            }
        </fieldset>
    }
}
