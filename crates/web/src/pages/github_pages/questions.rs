use koillection_shared::GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION;
use yew::prelude::*;

use super::actions::Actions;
use super::state::PageState;
use crate::components::host_key_card::HostKeyCard;
use crate::logic::github_pages_labels::warning_label;

/// Why exports wait for the user, or the key that the user has to compare.
pub fn view_waiting(state: &PageState, actions: &Actions) -> Html {
    let PageState {
        testing,
        triggering,
        config,
        pending_confirm_msg,
        host_key,
        ..
    } = state.clone();
    let Actions {
        on_test_connection,
        on_confirm_host_key,
        on_cancel_host_key,
        on_trigger_click,
        ..
    } = actions.clone();
    let needs_confirmation = config.as_ref().is_some_and(|c| {
        c.last_export_status.as_deref() == Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION)
            && !c.respect_public_visibility_only
    });
    let needs_host_key = config.as_ref().is_some_and(|c| c.needs_host_key);
    let git_available = config.as_ref().map(|c| c.git_available).unwrap_or(true);

    html! {
        <>
                if needs_confirmation && pending_confirm_msg.is_none() {
                    <div
                        data-testid="gh-needs-confirmation"
                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: var(--warn-soft);"
                    >
                        <strong>{"The last export was stopped and needs your confirmation. "}</strong>
                        {"It contains non-public content you have not confirmed, so nothing was published. See the details under Export Status."}
                        <div class="page-actions" style="margin-top: 0.6rem;">
                            <button
                                type="button"
                                class="btn btn-primary btn-sm"
                                disabled={*triggering || !git_available}
                                onclick={on_trigger_click.clone()}
                                data-testid="gh-review-non-public-btn"
                            >
                                {"Review Non-Public Content"}
                            </button>
                        </div>
                    </div>
                }

                if let Some(ref unconfirmed) = *host_key {
                    <HostKeyCard
                        unconfirmed={unconfirmed.clone()}
                        busy={*testing}
                        on_confirm={on_confirm_host_key}
                        on_cancel={on_cancel_host_key}
                    />
                } else if needs_host_key {
                    <div
                        data-testid="gh-needs-host-key"
                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: var(--warn-soft);"
                    >
                        <strong>{"Exports wait until you confirm the key of your git server. "}</strong>
                        {"The key proves that Koillection sends your export to the right server. Without your confirmation, nothing is published."}
                        <div class="page-actions" style="margin-top: 0.6rem;">
                            <button
                                type="button"
                                class="btn btn-primary btn-sm"
                                disabled={*testing || !git_available}
                                onclick={on_test_connection.clone()}
                                data-testid="gh-check-host-key-btn"
                            >
                                { if *testing { "Checking..." } else { "Check the Server's Key" } }
                            </button>
                        </div>
                    </div>
                }
        </>
    }
}

/// The non-public elements that an export would publish.
pub fn view_confirmation(state: &PageState, actions: &Actions, confirm_box: &NodeRef) -> Html {
    let PageState {
        triggering,
        pending_confirm_warnings,
        pending_confirm_msg,
        ..
    } = state.clone();
    let Actions {
        on_confirm_trigger_click,
        ..
    } = actions.clone();

    html! {
        <>
            if let Some(ref confirm_msg) = *pending_confirm_msg {
                <div
                    ref={confirm_box.clone()}
                    class="card"
                    data-testid="gh-confirm-non-public"
                    style="margin-bottom: 1.5rem; background: var(--warn-soft);"
                >
                    <h3>{"Confirm Non-Public Export"}</h3>
                    <p>{ confirm_msg }</p>
                    <p>{"Your confirmation is remembered for these elements, so automated exports can publish them too."}</p>
                    if let Some(ref list) = *pending_confirm_warnings {
                        if !list.is_empty() {
                            <ul style="margin: 0.5rem 0 1rem 0; padding-left: 1.2rem; font-size: 0.9rem; max-height: 260px; overflow-y: auto;">
                                { for list.iter().map(|w| html! { <li>{ warning_label(w) }</li> }) }
                            </ul>
                        }
                    }
                    <div class="page-actions">
                        <button
                            type="button"
                            class="btn btn-primary"
                            disabled={*triggering}
                            onclick={on_confirm_trigger_click}
                            data-testid="gh-confirm-export-anyway-btn"
                        >
                            {"Export Anyway"}
                        </button>
                        <button
                            type="button"
                            class="btn btn-secondary"
                            onclick={
                                let pending_confirm_warnings = pending_confirm_warnings.clone();
                                let pending_confirm_msg = pending_confirm_msg.clone();
                                Callback::from(move |_: MouseEvent| {
                                    pending_confirm_warnings.set(None);
                                    pending_confirm_msg.set(None);
                                })
                            }
                        >
                            {"Cancel"}
                        </button>
                    </div>
                </div>
            }
        </>
    }
}
