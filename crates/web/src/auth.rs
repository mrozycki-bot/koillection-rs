use std::rc::Rc;

use koillection_shared::{AuthStatusResponse, Feature, MeDto, OidcLoginDto, UserSummary};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::page_task::spawn_page_task;

/// Settings of the signed-in user that are not in [`UserSummary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    /// Whether the grid of items shows their names.
    pub names_in_grid: bool,
    pub search_in_data_by_default: bool,
    /// `grid` or `list`
    pub search_results_display_mode: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            names_in_grid: true,
            search_in_data_by_default: false,
            search_results_display_mode: "grid".to_string(),
        }
    }
}

impl From<&MeDto> for Preferences {
    fn from(me: &MeDto) -> Self {
        Self {
            names_in_grid: me.display_items_name_in_grid_view,
            search_in_data_by_default: me.search_in_data_by_default_enabled,
            search_results_display_mode: me.search_results_display_mode.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthState {
    pub loading: bool,
    pub has_users: bool,
    pub user: Option<UserSummary>,
    pub preferences: Preferences,
    /// How to sign in without a password, if the server offers it.
    pub oidc: Option<OidcLoginDto>,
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
            preferences: Preferences::default(),
            oidc: None,
        }
    }
}

pub enum AuthAction {
    Loaded(AuthStatusResponse),
    SetUser(UserSummary),
    SetPreferences(Preferences),
    Logout,
}

impl Reducible for AuthState {
    type Action = AuthAction;

    fn reduce(self: Rc<Self>, action: Self::Action) -> Rc<Self> {
        match action {
            AuthAction::Loaded(status) => Rc::new(Self {
                loading: false,
                has_users: status.has_users,
                user: status.user,
                preferences: self.preferences.clone(),
                oidc: status.oidc,
            }),
            AuthAction::SetUser(user) => Rc::new(Self {
                loading: false,
                has_users: true,
                user: Some(user),
                preferences: self.preferences.clone(),
                oidc: self.oidc.clone(),
            }),
            AuthAction::SetPreferences(preferences) => Rc::new(Self {
                preferences,
                ..(*self).clone()
            }),
            AuthAction::Logout => Rc::new(Self {
                loading: false,
                has_users: self.has_users,
                user: None,
                preferences: Preferences::default(),
                oidc: self.oidc.clone(),
            }),
        }
    }
}

pub type AuthContext = UseReducerHandle<AuthState>;

/// The defaults until they are loaded.
#[hook]
pub fn use_preferences() -> Preferences {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    auth.preferences.clone()
}

async fn load_auth_status(state: AuthContext) {
    let status = api::fetch_auth_status()
        .await
        .unwrap_or(AuthStatusResponse {
            has_users: true,
            authenticated: false,
            user: None,
            oidc: None,
        });
    state.dispatch(AuthAction::Loaded(status));
}

/// Loads the signed-in user again after a change that affects them. Keeps the known one if that fails.
pub async fn refresh_user(state: AuthContext) {
    if let Ok(status) = api::fetch_auth_status().await {
        state.dispatch(AuthAction::Loaded(status));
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

    {
        let user_id = state.user.as_ref().map(|user| user.id.clone());
        let state = state.clone();
        use_effect_with(user_id, move |user_id| {
            let task = user_id.is_some().then(|| {
                spawn_page_task(async move {
                    if let Ok(me) = api::fetch_me().await {
                        state.dispatch(AuthAction::SetPreferences((&me).into()));
                    }
                })
            });
            move || {
                if let Some(cancel) = task {
                    cancel();
                }
            }
        });
    }

    html! {
        <ContextProvider<AuthContext> context={state}>
            { for props.children.iter() }
        </ContextProvider<AuthContext>>
    }
}
