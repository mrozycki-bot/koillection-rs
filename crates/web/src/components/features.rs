//! Hides what a user has switched off in their settings.

use std::cell::RefCell;

use koillection_shared::{Feature, SharedFeaturesDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::layout::AppLayout;

/// Whether the signed-in user has the feature switched on.
#[hook]
pub fn use_feature(feature: Feature) -> bool {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    auth.has_feature(feature)
}

#[derive(Properties, PartialEq)]
pub struct FeatureProps {
    pub feature: Feature,
    pub children: Html,
}

/// Shows its content only while the signed-in user has the feature switched on.
#[function_component(IfFeature)]
pub fn if_feature(props: &FeatureProps) -> Html {
    if use_feature(props.feature) {
        props.children.clone()
    } else {
        Html::default()
    }
}

/// A page of the signed-in user, or a 404 page if they have switched its feature off.
#[function_component(FeaturePage)]
pub fn feature_page(props: &FeatureProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    // Without a user, the page redirects to the login
    if auth.user.is_none() || auth.has_feature(props.feature) {
        return props.children.clone();
    }
    html! {
        <AppLayout title="Not Found">
            { view_not_found("not-found", "Not Found") }
        </AppLayout>
    }
}

pub fn view_not_found(test_id: &'static str, message: &str) -> Html {
    html! {
        <div class="card" data-testid={test_id}>
            <h2>{"404 — Not Found"}</h2>
            <p style="margin-top:0.5rem;opacity:0.8;">{ message }</p>
        </div>
    }
}

thread_local! {
    /// The last answer with its username. Every shared page has its own menu, which would
    /// otherwise lose its entries for a moment on each navigation.
    static SHARED_FEATURES: RefCell<Option<(String, SharedFeaturesDto)>> = const { RefCell::new(None) };
}

/// The features of the user whose shared pages are shown. All are off until they are known, and
/// for users that the visitor cannot see.
#[hook]
pub fn use_shared_features(username: &str) -> SharedFeaturesDto {
    let known = use_state(|| SHARED_FEATURES.with_borrow(Clone::clone));
    {
        let known = known.clone();
        use_effect_with(username.to_string(), move |username| {
            let username = username.clone();
            spawn_local(async move {
                let features = api::fetch_shared_features(&username)
                    .await
                    .unwrap_or_default();
                let answer = Some((username, features));
                SHARED_FEATURES.set(answer.clone());
                known.set(answer);
            });
        });
    }
    match &*known {
        Some((name, features)) if name == username => *features,
        _ => SharedFeaturesDto::default(),
    }
}
