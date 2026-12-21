use koillection_shared::FirstConnectionRequest;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::router::Route;

#[function_component(FirstConnectionPage)]
pub fn first_connection_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");

    let username = use_state(String::new);
    let email = use_state(String::new);
    let password = use_state(String::new);
    let confirm_password = use_state(String::new);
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

    let on_username_input = {
        let username = username.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            username.set(input.value());
        })
    };

    let on_email_input = {
        let email = email.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            email.set(input.value());
        })
    };

    let on_password_input = {
        let password = password.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            password.set(input.value());
        })
    };

    let on_confirm_input = {
        let confirm_password = confirm_password.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            confirm_password.set(input.value());
        })
    };

    let on_submit = {
        let username = username.clone();
        let email = email.clone();
        let password = password.clone();
        let confirm_password = confirm_password.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let auth = auth.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            error.set(None);

            if *password != *confirm_password {
                error.set(Some("Passwords do not match.".to_string()));
                return;
            }

            let req = FirstConnectionRequest {
                username: (*username).clone(),
                email: (*email).clone(),
                password: (*password).clone(),
            };
            let error = error.clone();
            let submitting = submitting.clone();
            let auth = auth.clone();
            let navigator = navigator.clone();

            submitting.set(true);
            wasm_bindgen_futures::spawn_local(async move {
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
        <div class="auth-page">
            <div class="auth-card">
                <h1>{"Welcome to Koillection"}</h1>
                <p class="subtitle">{"Create the initial administrator account."}</p>

                if let Some(ref msg) = *error {
                    <div class="alert-error" data-testid="fc-error">{ msg }</div>
                }

                <form onsubmit={on_submit} data-testid="first-connection-form">
                    <div class="form-group">
                        <label for="fc-username">{"Username"}</label>
                        <input
                            id="fc-username"
                            type="text"
                            required=true
                            value={(*username).clone()}
                            oninput={on_username_input}
                            data-testid="fc-username"
                        />
                    </div>
                    <div class="form-group">
                        <label for="fc-email">{"Email"}</label>
                        <input
                            id="fc-email"
                            type="email"
                            required=true
                            value={(*email).clone()}
                            oninput={on_email_input}
                            data-testid="fc-email"
                        />
                    </div>
                    <div class="form-group">
                        <label for="fc-password">{"Password"}</label>
                        <input
                            id="fc-password"
                            type="password"
                            required=true
                            value={(*password).clone()}
                            oninput={on_password_input}
                            data-testid="fc-password"
                        />
                    </div>
                    <div class="form-group">
                        <label for="fc-password-confirm">{"Confirm password"}</label>
                        <input
                            id="fc-password-confirm"
                            type="password"
                            required=true
                            value={(*confirm_password).clone()}
                            oninput={on_confirm_input}
                            data-testid="fc-password-confirm"
                        />
                    </div>
                    <button
                        type="submit"
                        class="btn btn-primary"
                        disabled={*submitting}
                        data-testid="fc-submit"
                    >
                        { if *submitting { "Creating..." } else { "Create admin account" } }
                    </button>
                </form>
            </div>
        </div>
    }
}
