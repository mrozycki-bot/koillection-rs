use koillection_shared::LoginRequest;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::router::Route;

#[function_component(LoginPage)]
pub fn login_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");

    let login = use_state(String::new);
    let password = use_state(String::new);
    let stay_signed_in = use_state(|| true);
    let error = use_state(|| Option::<String>::None);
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

    let on_login_input = {
        let login = login.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            login.set(input.value());
        })
    };

    let on_password_input = {
        let password = password.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            password.set(input.value());
        })
    };

    let on_stay_signed_in_change = {
        let stay_signed_in = stay_signed_in.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            stay_signed_in.set(input.checked());
        })
    };

    let on_submit = {
        let login = login.clone();
        let password = password.clone();
        let stay_signed_in = stay_signed_in.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let auth = auth.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            error.set(None);

            let req = LoginRequest {
                login: (*login).clone(),
                password: (*password).clone(),
                stay_signed_in: *stay_signed_in,
            };
            let error = error.clone();
            let submitting = submitting.clone();
            let auth = auth.clone();
            let navigator = navigator.clone();

            submitting.set(true);
            wasm_bindgen_futures::spawn_local(async move {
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
        <div class="auth-page">
            <div class="auth-card">
                <h1>{"Koillection"}</h1>
                <p class="subtitle">{"Sign in with your username or email."}</p>

                if let Some(ref msg) = *error {
                    <div class="alert-error" data-testid="login-error">{ msg }</div>
                }

                <form onsubmit={on_submit} data-testid="login-form">
                    <div class="form-group">
                        <label for="login-identifier">{"Username or email"}</label>
                        <input
                            id="login-identifier"
                            type="text"
                            required=true
                            value={(*login).clone()}
                            oninput={on_login_input}
                            data-testid="login-identifier"
                        />
                    </div>
                    <div class="form-group">
                        <label for="login-password">{"Password"}</label>
                        <input
                            id="login-password"
                            type="password"
                            required=true
                            value={(*password).clone()}
                            oninput={on_password_input}
                            data-testid="login-password"
                        />
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                type="checkbox"
                                checked={*stay_signed_in}
                                onchange={on_stay_signed_in_change}
                                data-testid="login-stay-signed-in"
                            />
                            {"Stay signed in"}
                        </label>
                    </div>
                    <button
                        type="submit"
                        class="btn btn-primary"
                        disabled={*submitting}
                        data-testid="login-submit"
                    >
                        { if *submitting { "Signing in..." } else { "Sign in" } }
                    </button>
                </form>
            </div>
        </div>
    }
}
