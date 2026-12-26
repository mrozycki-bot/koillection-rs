//! Hides what a user has switched off in their settings.

use std::cell::RefCell;

use koillection_shared::{Feature, SharedFeaturesDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::router::Route;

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
        <AppLayout title="Page not found">
            { view_not_found(
                "not-found",
                "You have switched this feature off in the settings, or the administrator has.",
                html! {
                    <LinkButton to={Route::Collections} kind={ButtonKind::Main}>
                        {"Go to collections"}
                    </LinkButton>
                },
            ) }
        </AppLayout>
    }
}

/// `reason` says why, as a sentence.
pub fn view_not_found(test_id: &'static str, reason: &str, action: Html) -> Html {
    html! {
        <div class="empty missing" data-testid={test_id}>
            { Icon::Search }
            <h1>{"There is no such page"}</h1>
            <p>{ reason.to_string() }</p>
            if action != Html::default() {
                <div class="act">{ action }</div>
            }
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
