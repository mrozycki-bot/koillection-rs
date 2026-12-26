use koillection_shared::VisibilityWarningItemDto;
use web_sys::HtmlElement;
use yew::prelude::*;

use crate::components::button::{Button, ButtonKind};
use crate::components::states::{Message, MessageKind};
use crate::logic::github_pages_labels::{host_key_file, warning_label};

use super::actions::{Questions, UnconfirmedHostKey};

#[derive(Properties, PartialEq)]
pub struct NoticeProps {
    #[prop_or(MessageKind::Warning)]
    pub kind: MessageKind,
    #[prop_or_default]
    pub title: Option<AttrValue>,
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
    /// The page goes to it when it appears, because it answers something that the user did.
    #[prop_or_default]
    pub focus: bool,
}

/// A message that can be far away from the button that brings it up.
#[function_component(Notice)]
pub fn notice(props: &NoticeProps) -> Html {
    let place = use_node_ref();
    {
        let place = place.clone();
        use_effect_with(props.focus, move |&focus| {
            if let Some(place) = place.cast::<HtmlElement>().filter(|_| focus) {
                let _ = place.focus();
                // A tall message starts at its title
                place.scroll_into_view_with_bool(true);
            }
        });
    }
    html! {
        <div ref={place} class="save-error" tabindex="-1">
            <Message
                kind={props.kind}
                title={props.title.clone()}
                test_id={props.test_id.clone()}
            >
                { props.children.clone() }
            </Message>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ExportQuestionsProps {
    pub questions: Questions,
    /// The last export stopped, because it contains entries that nobody has confirmed.
    pub needs_confirmation: bool,
    pub needs_host_key: bool,
    pub can_connect: bool,
    /// Publishes; `true` confirms the entries that are shown.
    pub on_export: Callback<bool>,
    pub exporting: bool,
    pub on_test: Callback<()>,
    pub testing: bool,
    /// Trusts exactly the key that is shown.
    pub on_trust: Callback<()>,
    pub on_cancel: Callback<()>,
}

/// What an export waits for. Nothing is published or sent before the user has answered.
#[function_component(ExportQuestions)]
pub fn export_questions(props: &ExportQuestionsProps) -> Html {
    let on_cancel = props.on_cancel.reform(|_: MouseEvent| ());
    html! {
        <>
            if let Some(ref entries) = props.questions.entries {
                <Notice
                    key="confirm"
                    title="Publish entries that are not public?"
                    test_id="gh-confirm-non-public"
                    focus=true
                >
                    <p>
                        { if entries.len() == 1 {
                            "This entry is not public. On the website, everybody can see it:"
                        } else {
                            "These entries are not public. On the website, everybody can see them:"
                        } }
                    </p>
                    { view_entries(entries) }
                    <p>
                        {"Koillection remembers your answer for these entries, so automatic exports publish them too. To leave them out, turn on \"Only what is public\" below and save."}
                    </p>
                    <div class="act">
                        <Button
                            kind={ButtonKind::Delete}
                            busy={props.exporting}
                            onclick={props.on_export.reform(|_: MouseEvent| true)}
                            test_id="gh-confirm-export-anyway-btn"
                        >
                            { if entries.len() == 1 { "Publish it too" } else { "Publish them too" } }
                        </Button>
                        <Button onclick={on_cancel.clone()}>{"Cancel"}</Button>
                    </div>
                </Notice>
            } else if props.needs_confirmation {
                <Notice key="review" title="The export waits for your answer" test_id="gh-needs-confirmation">
                    <p>{"It contains entries that are not public and that you have not confirmed, so nothing was published."}</p>
                    <div class="act">
                        <Button
                            busy={props.exporting}
                            disabled={!props.can_connect}
                            onclick={props.on_export.reform(|_: MouseEvent| false)}
                            test_id="gh-review-non-public-btn"
                        >
                            {"Show these entries"}
                        </Button>
                    </div>
                </Notice>
            }
            if let Some(ref shown) = props.questions.host_key {
                { view_host_key(shown, props, on_cancel) }
            } else if props.needs_host_key {
                <Notice
                    title="Exports wait until you confirm the key of your git server"
                    test_id="gh-needs-host-key"
                >
                    <p>{"The key proves that Koillection sends your export to the right server. Without your confirmation, nothing is published."}</p>
                    <div class="act">
                        <Button
                            busy={props.testing}
                            disabled={!props.can_connect}
                            onclick={props.on_test.reform(|_: MouseEvent| ())}
                            test_id="gh-check-host-key-btn"
                        >
                            { if props.testing { "Checking..." } else { "Check the key" } }
                        </Button>
                    </div>
                </Notice>
            }
        </>
    }
}

fn view_entries(entries: &[VisibilityWarningItemDto]) -> Html {
    html! {
        <ul class="long-list" tabindex="0" aria-label="Entries that are not public">
            { for entries.iter().map(|entry| html! { <li>{ warning_label(entry) }</li> }) }
        </ul>
    }
}

/// Asks the user to compare the fingerprint of an SSH server.
fn view_host_key(
    shown: &UnconfirmedHostKey,
    props: &ExportQuestionsProps,
    on_cancel: Callback<MouseEvent>,
) -> Html {
    let UnconfirmedHostKey {
        message,
        key,
        previous_fingerprint,
    } = shown;
    let changed = previous_fingerprint.is_some();
    html! {
        <Notice
            key={key.fingerprint.clone()}
            title={if changed { "The key of the server has changed" } else { "Is this the right server?" }}
            test_id="gh-host-key"
            focus=true
        >
            <p>{ message }</p>
            <dl class="pairs">
                <dt>{"Server"}</dt>
                <dd><code data-testid="gh-host-key-server">{ &key.server }</code></dd>
                <dt>{"Kind of key"}</dt>
                <dd><code>{ &key.algorithm }</code></dd>
                <dt>{ if changed { "New fingerprint" } else { "Fingerprint" } }</dt>
                <dd><code data-testid="gh-host-key-fingerprint">{ &key.fingerprint }</code></dd>
                if let Some(previous) = previous_fingerprint {
                    <dt>{"Confirmed before"}</dt>
                    <dd><code data-testid="gh-host-key-previous">{ previous }</code></dd>
                }
            </dl>
            <p>
                {"Compare the fingerprint with the one that the owner of the server publishes. On your own server, this command usually shows it: "}
                <code>{ format!("ssh-keygen -lf {}", host_key_file(&key.algorithm)) }</code>
            </p>
            <div class="act">
                <Button
                    kind={if changed { ButtonKind::Delete } else { ButtonKind::Main }}
                    busy={props.testing}
                    onclick={props.on_trust.reform(|_: MouseEvent| ())}
                    test_id="gh-host-key-confirm-btn"
                >
                    { if changed { "Trust the new key" } else { "The fingerprint is correct" } }
                </Button>
                <Button
                    disabled={props.testing}
                    onclick={on_cancel}
                    test_id="gh-host-key-cancel-btn"
                >
                    {"Cancel"}
                </Button>
            </div>
        </Notice>
    }
}
