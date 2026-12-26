use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use super::states::{Message, MessageKind};
use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::router::Route;

pub struct SignOut {
    pub onclick: Callback<MouseEvent>,
    error: Option<String>,
}

#[hook]
pub fn use_sign_out() -> SignOut {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");
    let error = use_state(|| None::<String>);

    let onclick = {
        let error = error.clone();
        Callback::from(move |_: MouseEvent| {
            let auth = auth.clone();
            let navigator = navigator.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::logout().await {
                    Ok(()) => {
                        auth.dispatch(AuthAction::Logout);
                        navigator.push(&Route::Login);
                    }
                    // Only the server can remove the cookie, so the user is still signed in
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };
    SignOut {
        onclick,
        error: (*error).clone(),
    }
}

impl SignOut {
    /// Says why the user is still signed in, if signing out failed.
    pub fn view_error(&self) -> Html {
        html! {
            if let Some(ref err) = self.error {
                <Message kind={MessageKind::Error} test_id="logout-error">
                    { format!("Could not sign out, you are still signed in. {err}") }
                </Message>
            }
        }
    }
}
