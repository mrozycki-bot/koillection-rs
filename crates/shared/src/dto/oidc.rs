use serde::{Deserialize, Serialize};

/// The parameter with an [`OidcProblem`] in the address of the page that the browser returns to.
pub const OIDC_PROBLEM_PARAMETER: &str = "oidcProblem";

/// How to sign in through the OpenID Connect provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcLoginDto {
    pub button_label: String,
    /// Where the browser has to go. It takes the parameter `staySignedIn`.
    pub login_url: String,
}

/// Response of `GET /api/me/oidc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcLinkDto {
    /// Whether the server has a provider.
    pub available: bool,
    /// Whether the user can sign in through it.
    pub linked: bool,
}

/// Request to link or unlink the account of the provider.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OidcLinkRequest {
    pub current_password: String,
}

/// Response of `POST /api/me/oidc/link`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcLinkStartDto {
    /// The page of the provider where the browser has to go.
    pub provider_url: String,
}

/// Why signing in through the provider, or linking an account, did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OidcProblem {
    Cancelled,
    /// Took too long, was started in another browser or tab, or was already used
    Expired,
    NotLinked,
    Disabled,
    LinkedElsewhere,
    /// The user has linked another account in the meantime
    AlreadyLinked,
    SignedOut,
    Unavailable,
    Failed,
}

impl OidcProblem {
    pub const ALL: [Self; 9] = [
        Self::Cancelled,
        Self::Expired,
        Self::NotLinked,
        Self::Disabled,
        Self::LinkedElsewhere,
        Self::AlreadyLinked,
        Self::SignedOut,
        Self::Unavailable,
        Self::Failed,
    ];

    /// The value of [`OIDC_PROBLEM_PARAMETER`].
    pub fn code(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
            Self::NotLinked => "not-linked",
            Self::Disabled => "disabled",
            Self::LinkedElsewhere => "linked-elsewhere",
            Self::AlreadyLinked => "already-linked",
            Self::SignedOut => "signed-out",
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "The sign-in at the provider was cancelled.",
            Self::Expired => "The sign-in at the provider is no longer valid. Try again.",
            Self::NotLinked => {
                "This account of the provider is not linked to a user. Sign in with your password \
                 and link it in your profile."
            }
            Self::Disabled => "This account is disabled.",
            Self::LinkedElsewhere => {
                "This account of the provider is already linked to another user."
            }
            Self::AlreadyLinked => "Your user is already linked to an account of the provider.",
            Self::SignedOut => {
                "Your login ended before the account was linked. Sign in and try again."
            }
            Self::Unavailable => "The provider cannot be reached. Try again later.",
            Self::Failed => "The sign-in at the provider failed. The log of the server says why.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_those_of_the_serialized_form() {
        for problem in OidcProblem::ALL {
            let json = serde_json::to_value(problem).expect("serialize");
            assert_eq!(json, problem.code());
        }
    }
}
