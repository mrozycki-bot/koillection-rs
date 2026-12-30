use serde::{Deserialize, Serialize};

use crate::dto::{FeaturesDto, MeDto, OidcLoginDto};

/// Legacy API Platform JWT login request (`POST /api/authentication_token`, username only).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthTokenRequest {
    pub username: String,
    pub password: String,
}

/// Legacy API Platform JWT login response (`POST /api/authentication_token`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthTokenResponse {
    pub token: String,
}

/// SPA login request (`POST /api/auth/login`, accepts username or email).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub login: String,
    pub password: String,
    /// Makes the login last a month instead of 24 hours.
    #[serde(default)]
    pub stay_signed_in: bool,
}

/// First-connection admin bootstrap request (`POST /api/auth/first-connection`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirstConnectionRequest {
    pub username: String,
    pub email: String,
    pub password: String,
}

/// Lightweight user summary returned by SPA auth endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSummary {
    pub id: String,
    pub username: String,
    pub email: String,
    pub roles: Vec<String>,
    pub avatar: Option<String>,
    pub theme: String,
    pub locale: String,
    pub timezone: String,
    pub date_format: String,
    pub currency: String,
    pub visibility: String,
    pub features: FeaturesDto,
}

impl From<&MeDto> for UserSummary {
    fn from(me: &MeDto) -> Self {
        Self {
            id: me.id.clone(),
            username: me.username.clone(),
            email: me.email.clone(),
            roles: me.roles.clone(),
            avatar: me.avatar.clone(),
            theme: me.theme.clone(),
            locale: me.locale.clone(),
            timezone: me.timezone.clone(),
            date_format: me.date_format.clone(),
            currency: me.currency.clone(),
            visibility: me.visibility.clone(),
            features: me.features(),
        }
    }
}

/// Response returned by `/api/auth/login`, `/api/auth/first-connection`, and `/api/auth/refresh`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSessionResponse {
    pub token: String,
    pub user: UserSummary,
}

/// Response returned by `GET /api/auth/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatusResponse {
    pub has_users: bool,
    pub authenticated: bool,
    pub user: Option<UserSummary>,
    /// `None` if the server has no OpenID Connect provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oidc: Option<OidcLoginDto>,
}
