use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

use super::actions::Actions;
use super::state::PageState;
use crate::components::states::{Message, MessageKind};
use crate::logic::github_pages_labels::sends_token_unencrypted;

/// Where the site goes, and how to sign in there.
pub fn view_repository(state: &PageState, actions: &Actions) -> Html {
    let PageState {
        testing,
        generating_key,
        config,
        enabled,
        repo_url,
        branch,
        target_subdir,
        auth_method,
        pat_token,
        clear_pat,
        ssh_private_key,
        clear_ssh,
        ssh_public_key,
        debounce_seconds,
        ..
    } = state.clone();
    let Actions {
        on_generate_ssh_key,
        on_test_connection,
        ..
    } = actions.clone();
    let has_pat_token = config.as_ref().map(|c| c.has_pat_token).unwrap_or(false);
    let has_ssh_key = config
        .as_ref()
        .map(|c| c.has_ssh_private_key)
        .unwrap_or(false);

    html! {
        <section class="card" style="margin-bottom: 1.5rem;">
            <h2>{"Repository & Authentication"}</h2>

            <div class="form-group" style="margin-top: 1rem;">
                <label style="display:flex;align-items:center;gap:0.5rem;cursor:pointer;">
                    <input
                        type="checkbox"
                        checked={*enabled}
                        data-testid="gh-pages-enabled"
                        onchange={
                            let enabled = enabled.clone();
                            Callback::from(move |ev: Event| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                enabled.set(input.checked());
                            })
                        }
                    />
                    <strong>{"Enable automated export on change"}</strong>
                </label>
                <small class="text-muted">
                    {"When enabled, changes to your collections, items, wishlists, or albums will automatically rebuild and push the static site after the debounce delay."}
                </small>
            </div>

            <div class="form-group">
                <label for="gh-repo-url">{"GitHub Repository URL"}</label>
                <input
                    id="gh-repo-url"
                    type="text"
                    class="form-control"
                    placeholder="https://github.com/username/my-collection.git or git@github.com:username/my-collection.git"
                    value={(*repo_url).clone()}
                    oninput={
                        let repo_url = repo_url.clone();
                        Callback::from(move |ev: InputEvent| {
                            let input: HtmlInputElement = ev.target_unchecked_into();
                            repo_url.set(input.value());
                        })
                    }
                />
                if sends_token_unencrypted(&repo_url, &auth_method) {
                    <Message kind={MessageKind::Warning} test_id="gh-unencrypted-token">
                        {"This address starts with http://, so your access token is sent unencrypted and others on the network can read it. Use https:// or an SSH key if the server supports it. Such addresses work only for local servers that an admin has allowed."}
                    </Message>
                }
            </div>

            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(200px, 1fr));gap:1rem;">
                <div class="form-group">
                    <label for="gh-branch">{"Target Branch"}</label>
                    <input
                        id="gh-branch"
                        type="text"
                        class="form-control"
                        placeholder="gh-pages"
                        value={(*branch).clone()}
                        oninput={
                            let branch = branch.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                branch.set(input.value());
                            })
                        }
                    />
                </div>

                <div class="form-group">
                    <label for="gh-subdir">{"Target Subdirectory (optional)"}</label>
                    <input
                        id="gh-subdir"
                        type="text"
                        class="form-control"
                        placeholder="Leave blank for repo root, or e.g. docs"
                        value={(*target_subdir).clone()}
                        oninput={
                            let target_subdir = target_subdir.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                target_subdir.set(input.value());
                            })
                        }
                    />
                    <small class="text-muted" data-testid="gh-existing-files-note">
                        {"Files that are already in this folder stay, unless a file of the exported site has the same path: that one is overwritten. Exports delete only files that an earlier export created. If you change the folder or the branch, delete the site in the old place yourself."}
                    </small>
                </div>

                <div class="form-group">
                    <label for="gh-debounce">{"Auto-export Debounce (seconds)"}</label>
                    <input
                        id="gh-debounce"
                        type="number"
                        min="5"
                        max="3600"
                        class="form-control"
                        value={debounce_seconds.to_string()}
                        oninput={
                            let debounce_seconds = debounce_seconds.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                if let Ok(v) = input.value().parse::<i32>() {
                                    debounce_seconds.set(v);
                                }
                            })
                        }
                    />
                </div>
            </div>

            <div class="form-group">
                <label for="gh-auth-method">{"Authentication Method"}</label>
                <select
                    id="gh-auth-method"
                    class="form-control"
                    value={(*auth_method).clone()}
                    onchange={
                        let auth_method = auth_method.clone();
                        Callback::from(move |ev: Event| {
                            let sel: HtmlSelectElement = ev.target_unchecked_into();
                            auth_method.set(sel.value());
                        })
                    }
                >
                    <option value="pat" selected={*auth_method == "pat"}>
                        {"Personal Access Token (PAT over HTTPS)"}
                    </option>
                    <option value="ssh" selected={*auth_method == "ssh"}>
                        {"SSH Deploy Key"}
                    </option>
                </select>
            </div>

            if *auth_method == "pat" {
                <div class="form-group">
                    <label for="gh-pat">
                        {"GitHub Personal Access Token (PAT) "}
                        if has_pat_token && !*clear_pat {
                            <span class="badge" style="margin-left:0.4rem;">{"Saved"}</span>
                        }
                    </label>
                    <input
                        id="gh-pat"
                        type="password"
                        class="form-control"
                        placeholder={if has_pat_token { "Leave blank to keep existing token" } else { "github_pat_... or ghp_..." }}
                        value={(*pat_token).clone()}
                        oninput={
                            let pat_token = pat_token.clone();
                            let clear_pat = clear_pat.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                pat_token.set(input.value());
                                clear_pat.set(false);
                            })
                        }
                    />
                    if has_pat_token {
                        <label style="display:inline-flex;align-items:center;gap:0.4rem;margin-top:0.35rem;font-size:0.85rem;">
                            <input
                                type="checkbox"
                                checked={*clear_pat}
                                onchange={
                                    let clear_pat = clear_pat.clone();
                                    Callback::from(move |ev: Event| {
                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                        clear_pat.set(input.checked());
                                    })
                                }
                            />
                            {"Clear stored token on save"}
                        </label>
                    }
                    <div style="margin-top:0.4rem;">
                        <small class="text-muted">
                            <strong>{"Required permissions: "}</strong>
                            {"Fine-grained PAT (recommended): "}
                            <code>{"Contents: Read and write"}</code>
                            {" on the target repository (Metadata: Read-only is added automatically). Classic PAT: "}
                            <code>{"public_repo"}</code>
                            {" (public repo) or "}
                            <code>{"repo"}</code>
                            {" (private repo). Stored encrypted at rest."}
                        </small>
                        <details style="margin-top:0.5rem;font-size:0.85rem;">
                            <summary style="cursor:pointer;font-weight:500;">
                                {"How to generate a GitHub Personal Access Token"}
                            </summary>
                            <ol style="margin:0.5rem 0 0 1.25rem;padding:0;line-height:1.5;">
                                <li>{"On GitHub, open "}<strong>{"Settings → Developer settings → Personal access tokens → Fine-grained tokens"}</strong>{" and click "}<strong>{"Generate new token"}</strong>{"."}</li>
                                <li>{"Enter a token name (e.g. "}<code>{"Koillection Pages Export"}</code>{") and select an expiration."}</li>
                                <li>{"Under "}<strong>{"Repository access"}</strong>{", choose "}<strong>{"Only select repositories"}</strong>{" and select your target GitHub Pages repository."}</li>
                                <li>{"Expand "}<strong>{"Repository permissions"}</strong>{", locate "}<strong>{"Contents"}</strong>{", and set it to "}<strong>{"Read and write"}</strong>{" (no other permissions such as Administration or Pages are needed)."}</li>
                                <li>{"Click "}<strong>{"Generate token"}</strong>{", paste the resulting "}<code>{"github_pat_..."}</code>{" token above, click "}<strong>{"Save Configuration"}</strong>{", and verify with "}<strong>{"Test Connection"}</strong>{"."}</li>
                            </ol>
                        </details>
                    </div>
                </div>
            } else {
                <div class="form-group">
                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.5rem;">
                        <label>
                            {"SSH Deploy Key "}
                            if has_ssh_key && !*clear_ssh {
                                <span class="badge" style="margin-left:0.4rem;">{"Configured"}</span>
                            }
                        </label>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            disabled={*generating_key}
                            onclick={on_generate_ssh_key}
                            data-testid="gh-generate-ssh-btn"
                        >
                            { if *generating_key { "Generating..." } else { "Generate SSH Deploy Keypair" } }
                        </button>
                    </div>

                    if let Some(ref pub_key) = *ssh_public_key {
                        <div style="margin-bottom:0.75rem;padding:0.75rem;border-radius:6px;background:var(--soft);border:1px solid var(--line);">
                            <div style="font-size:0.85rem;font-weight:600;margin-bottom:0.35rem;">
                                {"Public Deploy Key (add to GitHub Repo -> Settings -> Deploy keys with 'Allow write access'):"}
                            </div>
                            <textarea
                                readonly=true
                                rows="2"
                                class="form-control"
                                data-testid="gh-ssh-public-key"
                                style="font-family:monospace;font-size:0.8rem;"
                                value={pub_key.clone()}
                            />
                        </div>
                    }

                    if let Some(key) = config.as_ref().and_then(|c| c.ssh_host_key.as_ref()) {
                        <p data-testid="gh-confirmed-host-key" style="font-size:0.85rem;overflow-wrap:anywhere;">
                            {"Confirmed key of "}<code>{ &key.server }</code>{": "}<code>{ &key.fingerprint }</code>
                        </p>
                    }

                    <label for="gh-ssh-key" style="font-size:0.9rem;">{"Or paste an existing SSH Private Key (optional)"}</label>
                    <textarea
                        id="gh-ssh-key"
                        rows="4"
                        class="form-control"
                        style="font-family:monospace;font-size:0.8rem;"
                        placeholder={if has_ssh_key { "Leave blank to keep existing private key" } else { "-----BEGIN OPENSSH PRIVATE KEY-----\n..." }}
                        value={(*ssh_private_key).clone()}
                        oninput={
                            let ssh_private_key = ssh_private_key.clone();
                            let clear_ssh = clear_ssh.clone();
                            Callback::from(move |ev: InputEvent| {
                                let ta: HtmlTextAreaElement = ev.target_unchecked_into();
                                ssh_private_key.set(ta.value());
                                clear_ssh.set(false);
                            })
                        }
                    />
                    if has_ssh_key {
                        <label style="display:inline-flex;align-items:center;gap:0.4rem;margin-top:0.35rem;font-size:0.85rem;">
                            <input
                                type="checkbox"
                                checked={*clear_ssh}
                                onchange={
                                    let clear_ssh = clear_ssh.clone();
                                    Callback::from(move |ev: Event| {
                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                        clear_ssh.set(input.checked());
                                    })
                                }
                            />
                            {"Clear stored SSH key on save"}
                        </label>
                    }
                </div>
            }

            <div class="page-actions" style="margin-top: 0.75rem;">
                <button
                    type="button"
                    class="btn btn-secondary"
                    disabled={*testing}
                    onclick={on_test_connection}
                    data-testid="gh-test-conn-btn"
                >
                    { if *testing { "Testing..." } else { "Test Saved Connection" } }
                </button>
            </div>
        </section>
    }
}
