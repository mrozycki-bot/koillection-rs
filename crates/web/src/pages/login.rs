use koillection_shared::LoginRequest;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::bare_page::BarePage;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{Checkbox, TextField};
use crate::components::form::{Form, SaveError};
use crate::router::{use_oidc_problem, Route};

#[function_component(LoginPage)]
pub fn login_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");

    let login = use_state(String::new);
    let password = use_state(String::new);
    let stay_signed_in = use_state(|| true);
    let oidc_problem = use_oidc_problem();
    let error = use_state(|| oidc_problem.map(|problem| problem.message().to_string()));
    let submitting = use_state(|| false);

    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    if !auth.has_users {
        return html! { <Redirect<Route> to={Route::FirstConnection} /> };
    }
    if auth.user.is_some() {
        return html! { <Redirect<Route> to={Route::Collections} /> };
    }

    // The button is outside of the form, so it takes over the choice in its address
    let oidc_login = auth.oidc.clone().map(|oidc| {
        let url = format!("{}?staySignedIn={}", oidc.login_url, *stay_signed_in);
        (url, oidc.button_label)
    });
    let on_submit = {
        let login = login.clone();
        let password = password.clone();
        let stay_signed_in = stay_signed_in.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        Callback::from(move |()| {
            error.set(None);
            submitting.set(true);
            let req = LoginRequest {
                login: (*login).clone(),
                password: (*password).clone(),
                stay_signed_in: *stay_signed_in,
            };
            let error = error.clone();
            let submitting = submitting.clone();
            let auth = auth.clone();
            let navigator = navigator.clone();
            spawn_local(async move {
                match api::submit_login(&req).await {
                    Ok(session) => {
                        auth.dispatch(AuthAction::SetUser(session.user));
                        navigator.push(&Route::Collections);
                    }
                    Err(msg) => {
                        error.set(Some(msg));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <BarePage title="Sign in">
            if let Some(ref msg) = *error {
                <SaveError text={msg.clone()} test_id="login-error" />
            }
            <Form onsubmit={on_submit} test_id="login-form">
                <TextField
                    id="login-identifier"
                    label="Username or email"
                    required=true
                    autocomplete="username"
                    verbatim=true
                    value={(*login).clone()}
                    oninput={Callback::from(move |text| login.set(text))}
                    test_id="login-identifier"
                />
                <TextField
                    id="login-password"
                    label="Password"
                    kind="password"
                    required=true
                    autocomplete="current-password"
                    value={(*password).clone()}
                    oninput={Callback::from(move |text| password.set(text))}
                    test_id="login-password"
                />
                <Checkbox
                    label="Stay signed in"
                    checked={*stay_signed_in}
                    onchange={Callback::from(move |on| stay_signed_in.set(on))}
                    test_id="login-stay-signed-in"
                />
                <Button
                    kind={ButtonKind::Main}
                    submit=true
                    busy={*submitting}
                    test_id="login-submit"
                >
                    { if *submitting { "Signing in..." } else { "Sign in" } }
                </Button>
            </Form>
            if let Some((url, label)) = oidc_login {
                <a class="btn" href={url} data-testid="login-oidc">{ label }</a>
            }
        </BarePage>
    }
}
