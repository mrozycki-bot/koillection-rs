use wasm_bindgen::JsCast;
use web_sys::{HtmlDocument, HtmlTextAreaElement};
use yew::prelude::*;

use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::ConfirmRequest;
use crate::components::field::{Radio, TextField};
use crate::components::icon::Icon;
use crate::components::marks::{view_status, StatusKind};
use crate::components::states::{Message, MessageKind};
use crate::components::toast::use_toaster;
use crate::logic::git_export_form::{ExportForm, Secret};
use crate::logic::github_pages_labels::sends_token_unencrypted;

use super::actions::Export;
use super::questions::Notice;
use super::set;

/// Where the website goes, and how to sign in there.
pub fn view_repository(export: &Export, confirm: &UseStateHandle<Option<ConfirmRequest>>) -> Html {
    let form = &export.form;
    let with_ssh = form.auth_method == "ssh";
    let choose = |method: &'static str| {
        set(form, move |form: &mut ExportForm, ()| {
            form.auth_method = method.to_string();
        })
    };
    let on_test = {
        let export = export.clone();
        Callback::from(move |_: MouseEvent| export.test_connection())
    };
    html! {
        <section>
            <h2>{"Repository"}</h2>
            <TextField
                id="gh-repo-url"
                label="Address"
                placeholder="https://github.com/name/repository.git"
                help="As its host shows it for cloning, with https:// or for SSH."
                value={form.repo_url.clone()}
                oninput={set(form, |form, text| form.repo_url = text)}
            />
            if sends_token_unencrypted(&form.repo_url, &form.auth_method) {
                <Message
                    kind={MessageKind::Warning}
                    title="The token is sent unencrypted"
                    test_id="gh-unencrypted-token"
                >
                    <p>{"This address starts with http://, so your access token is sent unencrypted and others on the network can read it. Use https:// or an SSH key if the server supports it. Such addresses work only for local servers that an admin has allowed."}</p>
                </Message>
            }
            <div class="g2">
                <TextField
                    id="gh-branch"
                    label="Branch"
                    placeholder="gh-pages"
                    value={form.branch.clone()}
                    oninput={set(form, |form, text| form.branch = text)}
                />
                <TextField
                    id="gh-subdir"
                    label="Folder in the repository"
                    optional=true
                    help="Leave empty for the top folder."
                    value={form.folder.clone()}
                    oninput={set(form, |form, text| form.folder = text)}
                />
            </div>
            <p class="help" data-testid="gh-existing-files-note">
                {"Files that are already in this folder stay, unless a file of the website has the same path: that one is overwritten. Exports delete only files that an earlier export created. If you change the folder or the branch, delete the website in the old place yourself."}
            </p>
            <fieldset id="gh-auth-method">
                <legend>{"Sign in to the repository with"}</legend>
                <Radio
                    name="gh-auth"
                    label="Access token"
                    checked={!with_ssh}
                    onchange={choose("pat")}
                />
                <Radio name="gh-auth" label="SSH key" checked={with_ssh} onchange={choose("ssh")} />
            </fieldset>
            <div class="box">
                if with_ssh {
                    { view_ssh_key(export, confirm) }
                } else {
                    { view_token(export) }
                }
            </div>
            <Button
                icon={Icon::Swap}
                busy={*export.testing}
                onclick={on_test}
                test_id="gh-test-conn-btn"
            >
                { if *export.testing { "Testing..." } else { "Test saved connection" } }
            </Button>
            if let Some(ref result) = *export.connection {
                { match result {
                    Ok(text) => html! {
                        <Notice key="ok" kind={MessageKind::Ok} focus=true>{ text }</Notice>
                    },
                    Err(text) => html! {
                        <Notice
                            key="bad"
                            kind={MessageKind::Error}
                            title="The connection does not work"
                            focus=true
                        >
                            { text }
                        </Notice>
                    },
                } }
            }
        </section>
    }
}

/// Says what happens to a secret that the server has. It never shows the secret itself.
fn view_saved(
    what: &'static str,
    secret: &Secret,
    on_change: Callback<Secret>,
    replace: &'static str,
) -> Html {
    let button = |label: &'static str, kind, secret: Secret| {
        html! {
            <Button {kind} small=true onclick={on_change.reform(move |_: MouseEvent| secret.clone())}>
                { label }
            </Button>
        }
    };
    html! {
        <div class="head-row">
            <p>
                { match secret {
                    Secret::Keep => view_status(StatusKind::Ok, &format!("{what} is saved")),
                    Secret::Replace(_) => {
                        view_status(StatusKind::Waiting, &format!("{what} is saved until you replace it"))
                    }
                    Secret::Remove => {
                        view_status(StatusKind::Bad, &format!("{what} is removed when you save"))
                    }
                } }
            </p>
            <div class="act">
                if *secret == Secret::Keep {
                    { button(replace, ButtonKind::Plain, Secret::Replace(String::new())) }
                    { button("Remove", ButtonKind::Text, Secret::Remove) }
                } else {
                    { button("Keep it", ButtonKind::Plain, Secret::Keep) }
                }
            </div>
        </div>
    }
}

fn view_token(export: &Export) -> Html {
    let form = &export.form;
    let saved = export.config.has_pat_token;
    html! {
        <>
            if saved {
                { view_saved("A token", &form.token, set(form, |form, token| form.token = token), "Replace") }
            }
            if !saved || matches!(form.token, Secret::Replace(_)) {
                <TextField
                    id="gh-pat"
                    kind="password"
                    label={if saved { "New token" } else { "Token" }}
                    autocomplete="off"
                    help="Stored encrypted. Nobody can read it here again."
                    value={form.token.text().to_string()}
                    oninput={set(form, |form, text| form.token = Secret::Replace(text))}
                />
            }
            <details>
                <summary>{"How to get a token"}</summary>
                <ol class="help">
                    <li>{"On GitHub, open Settings, Developer settings, Personal access tokens, Fine-grained tokens, and generate a new token."}</li>
                    <li>{"Under \"Repository access\", choose \"Only select repositories\" and your repository."}</li>
                    <li>
                        {"Under \"Repository permissions\", set "}<b>{"Contents: Read and write"}</b>
                        {". Metadata: Read-only is added by itself, and nothing else is needed."}
                    </li>
                    <li>{"Paste the token here, save, and test the connection."}</li>
                </ol>
                <p class="help">
                    {"A classic token needs "}<code>{"public_repo"}</code>{" for a public repository or "}
                    <code>{"repo"}</code>{" for a private one."}
                </p>
            </details>
        </>
    }
}

fn view_ssh_key(export: &Export, confirm: &UseStateHandle<Option<ConfirmRequest>>) -> Html {
    let form = &export.form;
    let config = &export.config;
    let saved = config.has_ssh_private_key;
    let on_new = {
        let export = export.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| export.new_ssh_key(&confirm))
    };
    html! {
        <>
            if saved {
                { view_saved("A key", &form.ssh_key, set(form, |form, key| form.ssh_key = key), "Paste another key") }
            }
            if let Some(ref key) = config.ssh_public_key {
                <PublicKey value={key.clone()} />
            } else if !saved {
                <p class="help">{"Make a key here, and add its public part to the repository as a deploy key with write access."}</p>
            }
            <div class="act">
                <Button
                    small=true
                    busy={*export.generating}
                    onclick={on_new}
                    test_id="gh-generate-ssh-btn"
                >
                    { if *export.generating { "Making a key..." } else { "Make a new key" } }
                </Button>
                if !saved && form.ssh_key == Secret::Keep {
                    <Button
                        small=true
                        kind={ButtonKind::Text}
                        onclick={set(form, |form, _: MouseEvent| form.ssh_key = Secret::Replace(String::new()))}
                    >
                        {"Paste my own key"}
                    </Button>
                }
            </div>
            if matches!(form.ssh_key, Secret::Replace(_)) {
                <TextField
                    id="gh-ssh-key"
                    kind="textarea"
                    label="Private key"
                    placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                    help="Stored encrypted. Nobody can read it here again."
                    value={form.ssh_key.text().to_string()}
                    oninput={set(form, |form, text| form.ssh_key = Secret::Replace(text))}
                />
            }
            if let Some(ref key) = config.ssh_host_key {
                <p data-testid="gh-confirmed-host-key">
                    {"You confirmed the key of "}<code>{ &key.server }</code>{": "}
                    <code>{ &key.fingerprint }</code>
                </p>
            }
        </>
    }
}

#[derive(Properties, PartialEq)]
struct PublicKeyProps {
    value: String,
}

#[function_component(PublicKey)]
fn public_key(props: &PublicKeyProps) -> Html {
    let field = use_node_ref();
    let toaster = use_toaster();
    let on_copy = {
        let field = field.clone();
        Callback::from(move |_: MouseEvent| {
            toaster.show(if copy_text(&field) {
                "Public key copied."
            } else {
                "The browser does not allow copying. The key is selected, so you can copy it yourself."
            });
        })
    };
    html! {
        <div class="f">
            <div class="lb"><label for="gh-public-key">{"Public key"}</label></div>
            <textarea
                ref={field}
                id="gh-public-key"
                class="code"
                readonly=true
                rows="3"
                aria-describedby="gh-public-key-help"
                data-testid="gh-ssh-public-key"
                value={props.value.clone()}
            />
            <p class="help" id="gh-public-key-help">
                {"Add it to the repository as a deploy key with write access. On GitHub: Settings of the repository, Deploy keys, \"Allow write access\"."}
            </p>
            <Button small=true icon={Icon::Copy} onclick={on_copy}>{"Copy public key"}</Button>
        </div>
    }
}

/// Copies the text of a field. The newer way to copy works only over https, which many servers at
/// home do not have.
fn copy_text(field: &NodeRef) -> bool {
    let Some(field) = field.cast::<HtmlTextAreaElement>() else {
        return false;
    };
    field.select();
    gloo_utils::document()
        .unchecked_into::<HtmlDocument>()
        .exec_command("copy")
        .unwrap_or(false)
}
