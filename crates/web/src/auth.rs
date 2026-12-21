use std::rc::Rc;

use koillection_shared::UserSummary;
use yew::prelude::*;

use crate::api;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthState {
    pub loading: bool,
    pub has_users: bool,
    pub user: Option<UserSummary>,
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
            AuthAction::Logout => {
                api::clear_stored_token();
                Rc::new(Self {
                    loading: false,
                    has_users: self.has_users,
                    user: None,
                })
            }
        }
    }
}

pub type AuthContext = UseReducerHandle<AuthState>;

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
            wasm_bindgen_futures::spawn_local(async move {
                match api::fetch_auth_status().await {
                    Ok(status) => {
                        if !status.authenticated {
                            api::clear_stored_token();
                        }
                        state.dispatch(AuthAction::Loaded {
                            has_users: status.has_users,
                            user: status.user,
                        });
                    }
                    Err(_) => {
                        state.dispatch(AuthAction::Loaded {
                            has_users: true,
                            user: None,
                        });
                    }
                }
            });
            || ()
        });
    }

    html! {
        <ContextProvider<AuthContext> context={state}>
            { for props.children.iter() }
        </ContextProvider<AuthContext>>
    }
}
