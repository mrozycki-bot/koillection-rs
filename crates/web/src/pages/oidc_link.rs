//! The part of the profile that links the user to an account of the OpenID Connect provider.

use koillection_shared::{OidcLinkDto, OidcLinkRequest};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::TextField;
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_load, view_load_error};
use crate::components::toast::use_toaster;
use crate::router::use_oidc_problem;

/// Nothing if the server has no provider.
#[function_component(OidcLink)]
pub fn oidc_link() -> Html {
    let loader = use_load(api::fetch_oidc_link);
    // Without a placeholder, because most servers have no provider
    loader.view_with(Html::default(), view_load_error, |link| {
        if link.available {
            html! { <OidcLinkForm link={(*link).clone()} /> }
        } else {
            Html::default()
        }
    })
}

#[derive(Properties, PartialEq)]
struct OidcLinkFormProps {
    link: OidcLinkDto,
}

#[function_component(OidcLinkForm)]
fn oidc_link_form(props: &OidcLinkFormProps) -> Html {
    let toaster = use_toaster();
    let problem = use_oidc_problem();
    let linked = use_state(|| props.link.linked);
    let password = use_state(String::new);
    let error = use_state(|| problem.map(|problem| problem.message().to_string()));
    let busy = use_state(|| false);

    let on_submit = {
        let linked = linked.clone();
        let password = password.clone();
        let error = error.clone();
        let busy = busy.clone();
        Callback::from(move |()| {
            let request = OidcLinkRequest {
                current_password: (*password).clone(),
            };
            let toaster = toaster.clone();
            let linked = linked.clone();
            let password = password.clone();
            let error = error.clone();
            let busy = busy.clone();
            error.set(None);
            busy.set(true);
            spawn_local(async move {
                let result = if *linked {
                    api::unlink_oidc(&request).await.map(|()| {
                        linked.set(false);
                        password.set(String::new());
                        toaster.show("Single sign-on unlinked.");
                        busy.set(false);
                    })
                } else {
                    // Stays busy until the browser has left the page
                    api::start_oidc_link(&request)
                        .await
                        .and_then(|start| go_to(&start.provider_url))
                };
                if let Err(err) = result {
                    error.set(Some(err));
                    busy.set(false);
                }
            });
        })
    };

    html! {
        <Form onsubmit={on_submit} test_id="profile-oidc-form">
            <section>
                <h2>{"Single sign-on"}</h2>
                if let Some(ref err) = *error {
                    <SaveError text={err.clone()} test_id="profile-oidc-error" />
                }
                <p class="intro">
                    { if *linked {
                        "Your user is linked. You can sign in through the provider or with your password."
                    } else {
                        "Link your user to an account of the provider to sign in with that, too."
                    } }
                </p>
                <TextField
                    id="profile_oidc_password"
                    label="Current password"
                    kind="password"
                    required=true
                    autocomplete="current-password"
                    value={(*password).clone()}
                    oninput={Callback::from(move |text| password.set(text))}
                    test_id="profile-oidc-password"
                />
                <Button
                    kind={if *linked { ButtonKind::Delete } else { ButtonKind::Plain }}
                    submit=true
                    busy={*busy}
                    test_id="profile-oidc-submit"
                >
                    { if *linked { "Unlink" } else { "Link account" } }
                </Button>
            </section>
        </Form>
    }
}

fn go_to(url: &str) -> Result<(), String> {
    web_sys::window()
        .and_then(|window| window.location().set_href(url).ok())
        .ok_or_else(|| "The page of the provider could not be opened.".to_string())
}
