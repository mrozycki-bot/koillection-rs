use koillection_shared::FirstConnectionRequest;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::bare_page::BarePage;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{TextField, PASSWORD_RULE};
use crate::components::form::{Form, SaveError};
use crate::router::Route;

#[function_component(FirstConnectionPage)]
pub fn first_connection_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");

    let username = use_state(String::new);
    let email = use_state(String::new);
    let password = use_state(String::new);
    let confirm_password = use_state(String::new);
    let mismatch = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let submitting = use_state(|| false);

    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    if auth.user.is_some() {
        return html! { <Redirect<Route> to={Route::Collections} /> };
    }
    if auth.has_users {
        return html! { <Redirect<Route> to={Route::Login} /> };
    }

    let on_submit = {
        let mismatch = mismatch.clone();
        let username = username.clone();
        let email = email.clone();
        let password = password.clone();
        let confirm_password = confirm_password.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        Callback::from(move |()| {
            error.set(None);
            let differs = *password != *confirm_password;
            mismatch.set(differs);
            if differs {
                return;
            }

            submitting.set(true);
            let req = FirstConnectionRequest {
                username: (*username).clone(),
                email: (*email).clone(),
                password: (*password).clone(),
            };
            let error = error.clone();
            let submitting = submitting.clone();
            let auth = auth.clone();
            let navigator = navigator.clone();
            spawn_local(async move {
                match api::submit_first_connection(&req).await {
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
        <BarePage title="Create the first account">
            <p class="intro">{"It administers this Koillection."}</p>
            if let Some(ref msg) = *error {
                <SaveError text={msg.clone()} test_id="fc-error" />
            }
            <Form onsubmit={on_submit} test_id="first-connection-form">
                <TextField
                    id="fc-username"
                    label="Username"
                    required=true
                    autocomplete="username"
                    verbatim=true
                    value={(*username).clone()}
                    oninput={Callback::from(move |text| username.set(text))}
                    test_id="fc-username"
                />
                <TextField
                    id="fc-email"
                    label="Email"
                    kind="email"
                    required=true
                    autocomplete="email"
                    value={(*email).clone()}
                    oninput={Callback::from(move |text| email.set(text))}
                    test_id="fc-email"
                />
                <TextField
                    id="fc-password"
                    label="Password"
                    kind="password"
                    required=true
                    autocomplete="new-password"
                    help={PASSWORD_RULE}
                    value={(*password).clone()}
                    oninput={Callback::from(move |text| password.set(text))}
                    test_id="fc-password"
                />
                <TextField
                    id="fc-password-confirm"
                    label="Password again"
                    kind="password"
                    required=true
                    autocomplete="new-password"
                    error={mismatch.then_some("The passwords do not match.")}
                    value={(*confirm_password).clone()}
                    oninput={Callback::from(move |text| confirm_password.set(text))}
                    test_id="fc-password-confirm"
                />
                <Button
                    kind={ButtonKind::Main}
                    submit=true
                    busy={*submitting}
                    test_id="fc-submit"
                >
                    { if *submitting { "Creating..." } else { "Create account" } }
                </Button>
            </Form>
        </BarePage>
    }
}
