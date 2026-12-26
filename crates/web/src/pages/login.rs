use koillection_shared::LoginRequest;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::branding::use_document_title;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{Checkbox, TextField};
use crate::components::states::{Message, MessageKind};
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

    use_document_title(&AttrValue::Static("Sign in"));

    html! {
        <div class="auth-page">
            <div class="auth-card">
                <h1>{"Koillection"}</h1>
                <p class="subtitle">{"Sign in with your username or email."}</p>

                if let Some(ref msg) = *error {
                    <Message kind={MessageKind::Error} test_id="login-error">{ msg }</Message>
                }

                <form onsubmit={on_submit} data-testid="login-form">
                    <TextField
                        id="login-identifier"
                        label="Username or email"
                        kind="text"
                        required=true
                        autocomplete="username"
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
                </form>
            </div>
        </div>
    }
}
