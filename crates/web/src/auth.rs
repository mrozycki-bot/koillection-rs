use std::rc::Rc;

use koillection_shared::{Feature, UserSummary};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthState {
    pub loading: bool,
    pub has_users: bool,
    pub user: Option<UserSummary>,
}

impl AuthState {
    /// Whether there is a signed-in user who has the feature switched on.
    pub fn has_feature(&self, feature: Feature) -> bool {
        self.user
            .as_ref()
            .is_some_and(|user| user.features.is_enabled(feature))
    }
}

impl Default for AuthState {
    fn default() -> Self {
        Self {
            loading: true,
            has_users: true,
            user: None,
        }
    }
}

pub enum AuthAction {
    Loaded {
        has_users: bool,
        user: Option<UserSummary>,
    },
    SetUser(UserSummary),
    Logout,
}

impl Reducible for AuthState {
    type Action = AuthAction;

    fn reduce(self: Rc<Self>, action: Self::Action) -> Rc<Self> {
        match action {
            AuthAction::Loaded { has_users, user } => Rc::new(Self {
                loading: false,
                has_users,
                user,
            }),
            AuthAction::SetUser(user) => Rc::new(Self {
                loading: false,
                has_users: true,
                user: Some(user),
            }),
            AuthAction::Logout => Rc::new(Self {
                loading: false,
                has_users: self.has_users,
                user: None,
            }),
        }
    }
}

pub type AuthContext = UseReducerHandle<AuthState>;

async fn load_auth_status(state: AuthContext) {
    let (has_users, user) = match api::fetch_auth_status().await {
        Ok(status) => (status.has_users, status.user),
        Err(_) => (true, None),
    };
    state.dispatch(AuthAction::Loaded { has_users, user });
}

/// Loads the signed-in user again after a change that affects them. Keeps the known one if that fails.
pub async fn refresh_user(state: AuthContext) {
    if let Ok(status) = api::fetch_auth_status().await {
        state.dispatch(AuthAction::Loaded {
            has_users: status.has_users,
            user: status.user,
        });
    }
}

#[derive(Properties, PartialEq)]
pub struct AuthProviderProps {
    pub children: Children,
}

#[function_component(AuthProvider)]
pub fn auth_provider(props: &AuthProviderProps) -> Html {
    let state = use_reducer(AuthState::default);

    {
        let state = state.clone();
        use_effect_with((), move |()| {
            api::remove_legacy_stored_token();
            // Pages of a signed-in user redirect to the login page once there is no user. Ask the
            // server first: the 401 may belong to a request sent just before a new login.
            api::set_on_unauthorized({
                let state = state.clone();
                Callback::from(move |()| spawn_local(load_auth_status(state.clone())))
            });
            spawn_local(load_auth_status(state));
            || ()
        });
    }

    html! {
        <ContextProvider<AuthContext> context={state}>
            { for props.children.iter() }
        </ContextProvider<AuthContext>>
    }
}
