use koillection_shared::GitHostKeyDto;
use web_sys::Element;
use yew::prelude::*;

use crate::logic::github_pages_labels::host_key_file;

/// The key of an SSH server that the user has to confirm.
#[derive(Clone, PartialEq)]
pub struct UnconfirmedHostKey {
    pub message: String,
    pub key: GitHostKeyDto,
    pub previous_fingerprint: Option<String>,
}

#[derive(Properties, PartialEq)]
pub struct HostKeyCardProps {
    pub unconfirmed: UnconfirmedHostKey,
    pub busy: bool,
    pub on_confirm: Callback<MouseEvent>,
    pub on_cancel: Callback<MouseEvent>,
}

/// Asks the user to compare the fingerprint of an SSH server, and scrolls to the question.
#[function_component(HostKeyCard)]
pub fn host_key_card(props: &HostKeyCardProps) -> Html {
    let card = use_node_ref();
    {
        let card = card.clone();
        use_effect_with(props.unconfirmed.clone(), move |_| {
            if let Some(el) = card.cast::<Element>() {
                el.scroll_into_view();
            }
        });
    }

    let UnconfirmedHostKey {
        message,
        key,
        previous_fingerprint,
    } = &props.unconfirmed;
    let changed = previous_fingerprint.is_some();
    html! {
        <div
            ref={card}
            class="card"
            data-testid="gh-host-key"
            style="margin-bottom: 1.5rem; border: 2px solid #f59e0b; background: #fffbeb; color: #92400e;"
        >
            <h4>{ if changed { "The Server's Key Has Changed" } else { "Confirm the Server's Key" } }</h4>
            <p>{ message }</p>
            <dl style="display:grid;grid-template-columns:auto 1fr;gap:0.4rem 1rem;margin:0.75rem 0;">
                <dt>{"Server"}</dt>
                <dd><code data-testid="gh-host-key-server">{ &key.server }</code></dd>
                <dt>{"Key type"}</dt>
                <dd><code>{ &key.algorithm }</code></dd>
                <dt>{ if changed { "New fingerprint" } else { "Fingerprint" } }</dt>
                <dd><code data-testid="gh-host-key-fingerprint" style="overflow-wrap:anywhere;">{ &key.fingerprint }</code></dd>
                if let Some(previous) = previous_fingerprint {
                    <dt>{"Confirmed before"}</dt>
                    <dd><code data-testid="gh-host-key-previous" style="overflow-wrap:anywhere;">{ previous }</code></dd>
                }
            </dl>
            <p>
                {"Git hosting services publish their fingerprints in their documentation. On your own server, this command usually shows it: "}
                <code>{ format!("ssh-keygen -lf {}", host_key_file(&key.algorithm)) }</code>
            </p>
            <div class="page-actions">
                <button
                    type="button"
                    class="btn btn-primary"
                    disabled={props.busy}
                    onclick={props.on_confirm.clone()}
                    data-testid="gh-host-key-confirm-btn"
                >
                    { if changed { "Trust the New Key" } else { "The Fingerprint Is Correct" } }
                </button>
                <button
                    type="button"
                    class="btn btn-secondary"
                    disabled={props.busy}
                    onclick={props.on_cancel.clone()}
                    data-testid="gh-host-key-cancel-btn"
                >
                    {"Cancel"}
                </button>
            </div>
        </div>
    }
}
