//! Login through an OpenID Connect provider: the settings, the exchange with the provider, and the
//! cookie that remembers a login while the browser is there.

use std::time::{Duration, Instant};

use anyhow::Context;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use http::header::{HeaderValue, SET_COOKIE};
use http::HeaderMap;
use koillection_shared::{OidcLoginDto, OidcProblem};
use openidconnect::core::{
    CoreAuthenticationFlow, CoreClient, CoreClientAuthMethod, CoreIdToken, CoreProviderMetadata,
};
use openidconnect::{
    AuthType, AuthorizationCode, ClaimsVerificationError, ClientId, ClientSecret, CsrfToken,
    EndpointMaybeSet, EndpointNotSet, EndpointSet, IssuerUrl, Nonce, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, SignatureVerificationError, TokenResponse,
};
use ring::aead::{self, Aad, LessSafeKey, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;

use crate::auth::cookie::cookie_value;
use crate::auth::jwt::LoginLifetime;

pub const LOGIN_PATH: &str = "/api/auth/oidc/login";
pub const CALLBACK_PATH: &str = "/api/auth/oidc/callback";

const DEFAULT_BUTTON_LABEL: &str = "Use single sign-on";

/// For each request to the provider.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the description of the provider and its keys are used without asking again.
const METADATA_LIFETIME: Duration = Duration::from_secs(60 * 60);

const PLAIN_FLOW_COOKIE: &str = "koi_oidc";
const SECURE_FLOW_COOKIE: &str = "__Host-koi_oidc";
/// How long someone may take to sign in at the provider.
const FLOW_SECONDS: i64 = 600;

// --- Settings ---

/// The environment variables as they are.
#[derive(Debug, Clone, Default)]
pub struct OidcVariables {
    pub issuer: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub public_url: Option<String>,
    pub button_label: Option<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum OidcSettingsError {
    #[error(
        "{0} is not set. Login with OpenID Connect needs OIDC_ISSUER, OIDC_CLIENT_ID, \
         OIDC_CLIENT_SECRET and OIDC_PUBLIC_URL. Set all of them, or none."
    )]
    Missing(&'static str),
    #[error(
        "OIDC_ISSUER is set to `{0}`. Use the issuer address of your provider, which starts with \
         `https://` or `http://` and has no `?` or `#`."
    )]
    Issuer(String),
    #[error(
        "OIDC_PUBLIC_URL is set to `{0}`. Use the address of the app in the browser without a \
         path, such as `https://collections.example.com`."
    )]
    PublicUrl(String),
}

/// The checked settings.
#[derive(Debug, Clone)]
pub struct OidcSettings {
    issuer: IssuerUrl,
    client_id: ClientId,
    client_secret: ClientSecret,
    public_url: Url,
    redirect_url: RedirectUrl,
    button_label: String,
}

impl OidcSettings {
    /// `None` if nothing is set. Empty settings count as unset.
    pub fn new(variables: &OidcVariables) -> Result<Option<Self>, OidcSettingsError> {
        let text = |value: &Option<String>| {
            let value = value.as_deref().unwrap_or_default().trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        let issuer = text(&variables.issuer);
        let client_id = text(&variables.client_id);
        let client_secret = text(&variables.client_secret);
        let public_url = text(&variables.public_url);
        let button_label = text(&variables.button_label);
        if [
            &issuer,
            &client_id,
            &client_secret,
            &public_url,
            &button_label,
        ]
        .iter()
        .all(|value| value.is_none())
        {
            return Ok(None);
        }

        let issuer = issuer.ok_or(OidcSettingsError::Missing("OIDC_ISSUER"))?;
        let client_id = client_id.ok_or(OidcSettingsError::Missing("OIDC_CLIENT_ID"))?;
        let client_secret =
            client_secret.ok_or(OidcSettingsError::Missing("OIDC_CLIENT_SECRET"))?;
        let public_url = public_url.ok_or(OidcSettingsError::Missing("OIDC_PUBLIC_URL"))?;

        // Kept as written, because it must be equal to what the provider calls itself
        let issuer = web_address(&issuer)
            .and_then(|_| IssuerUrl::new(issuer.clone()).ok())
            .ok_or(OidcSettingsError::Issuer(issuer))?;
        let public_url = web_address(&public_url)
            .filter(|url| url.path() == "/")
            .ok_or(OidcSettingsError::PublicUrl(public_url))?;
        let redirect_url = RedirectUrl::from_url(with_path(&public_url, CALLBACK_PATH));

        Ok(Some(Self {
            issuer,
            client_id: ClientId::new(client_id),
            client_secret: ClientSecret::new(client_secret),
            public_url,
            redirect_url,
            button_label: button_label.unwrap_or_else(|| DEFAULT_BUTTON_LABEL.to_string()),
        }))
    }
}

fn web_address(text: &str) -> Option<Url> {
    Url::parse(text).ok().filter(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn with_path(url: &Url, path: &str) -> Url {
    let mut url = url.clone();
    url.set_path(path);
    url
}

// --- A login while the browser is at the provider ---

/// What to do when the browser returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlowPurpose {
    Login { stay_signed_in: bool },
    Link { user_id: String },
}

impl FlowPurpose {
    pub fn lifetime(stay_signed_in: bool) -> LoginLifetime {
        if stay_signed_in {
            LoginLifetime::Month
        } else {
            LoginLifetime::Day
        }
    }
}

/// Kept in an encrypted cookie, so only the browser that started a login can finish it. The cookie
/// is deleted at the return, and the provider accepts each code only once.
#[derive(Debug, Serialize, Deserialize)]
pub struct Flow {
    pub purpose: FlowPurpose,
    state: String,
    nonce: String,
    pkce_verifier: String,
    expires_at: i64,
}

impl Flow {
    /// Whether the return with this `state` belongs to the login.
    pub fn matches(&self, state: &str) -> bool {
        self.state == state && Utc::now().timestamp() < self.expires_at
    }
}

struct FlowCookies {
    key: LessSafeKey,
}

impl FlowCookies {
    fn new(app_secret: &str) -> Self {
        // The prefix keeps this key apart from other uses of the secret
        let hashed = digest(
            &SHA256,
            format!("koillection-oidc-flow-v1:{app_secret}").as_bytes(),
        );
        let key = UnboundKey::new(&AES_256_GCM, hashed.as_ref())
            .expect("SHA-256 digest length always matches AES-256-GCM key length");
        Self {
            key: LessSafeKey::new(key),
        }
    }

    fn seal(&self, flow: &Flow) -> anyhow::Result<String> {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .ok()
            .context("no random numbers")?;
        let mut sealed = serde_json::to_vec(flow)?;
        self.key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut sealed,
            )
            .ok()
            .context("cannot encrypt the login")?;
        Ok(URL_SAFE_NO_PAD.encode([nonce.as_slice(), &sealed].concat()))
    }

    fn open(&self, value: &str) -> Option<Flow> {
        let mut payload = URL_SAFE_NO_PAD.decode(value).ok()?;
        let (nonce, sealed) = payload.split_at_mut_checked(NONCE_LEN)?;
        let nonce = aead::Nonce::try_assume_unique_for_key(nonce).ok()?;
        let json = self.key.open_in_place(nonce, Aad::empty(), sealed).ok()?;
        serde_json::from_slice(json).ok()
    }
}

fn set_flow_cookie(value: &str, max_age: i64, https: bool) -> HeaderMap {
    let (name, secure) = if https {
        (SECURE_FLOW_COOKIE, "; Secure")
    } else {
        (PLAIN_FLOW_COOKIE, "")
    };
    // `Lax`, because the browser returns from another website
    let cookie =
        format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}");
    HeaderValue::from_str(&cookie)
        .map(|cookie| HeaderMap::from_iter([(SET_COOKIE, cookie)]))
        .unwrap_or_default()
}

// --- The provider ---

type Client = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// The start of a login.
#[derive(Debug)]
pub struct FlowStart {
    /// The page of the provider where the browser has to go.
    pub provider_url: Url,
    pub cookie: HeaderMap,
}

/// An account of the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub issuer: String,
    pub subject: String,
}

pub struct OidcProvider {
    settings: OidcSettings,
    http: reqwest::Client,
    flow_cookies: FlowCookies,
    /// Loaded when it is first needed, so that the server also starts while the provider is down.
    metadata: Mutex<Option<(Instant, CoreProviderMetadata)>>,
}

impl OidcProvider {
    pub fn new(settings: OidcSettings, app_secret: &str) -> anyhow::Result<Self> {
        // Without the address checks of `services::ssrf`: the administrator chose the provider, and
        // it is often on the local network
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("Failed to prepare requests to the OpenID Connect provider")?;
        Ok(Self {
            settings,
            http,
            flow_cookies: FlowCookies::new(app_secret),
            metadata: Mutex::new(None),
        })
    }

    pub fn issuer(&self) -> &str {
        self.settings.issuer.as_str()
    }

    /// The address of the app in the browser.
    pub fn public_url(&self) -> &Url {
        &self.settings.public_url
    }

    pub fn login_dto(&self) -> OidcLoginDto {
        OidcLoginDto {
            button_label: self.settings.button_label.clone(),
            // Absolute, because the browser returns to this host and has to find its cookie there
            login_url: with_path(&self.settings.public_url, LOGIN_PATH).into(),
        }
    }

    pub async fn start(&self, purpose: FlowPurpose, https: bool) -> Result<FlowStart, OidcProblem> {
        let client = client(&self.settings, self.metadata(false).await?);
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let (provider_url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(pkce_challenge)
            .url();
        let flow = Flow {
            purpose,
            state: state.into_secret(),
            nonce: nonce.secret().clone(),
            pkce_verifier: pkce_verifier.into_secret(),
            expires_at: Utc::now().timestamp() + FLOW_SECONDS,
        };
        let value = self.flow_cookies.seal(&flow).map_err(|err| {
            tracing::error!(error = %err, "Failed to start a login with OpenID Connect");
            OidcProblem::Failed
        })?;
        Ok(FlowStart {
            provider_url,
            cookie: set_flow_cookie(&value, FLOW_SECONDS, https),
        })
    }

    /// The login that this browser has started.
    pub fn flow(&self, headers: &HeaderMap, https: bool) -> Option<Flow> {
        let name = if https {
            SECURE_FLOW_COOKIE
        } else {
            PLAIN_FLOW_COOKIE
        };
        self.flow_cookies.open(cookie_value(headers, name)?)
    }

    /// Header that makes the browser forget the login.
    pub fn end_flow(&self, https: bool) -> HeaderMap {
        set_flow_cookie("", 0, https)
    }

    /// Asks the provider who signed in.
    pub async fn finish(&self, flow: Flow, code: String) -> Result<Identity, OidcProblem> {
        let metadata = self.metadata(false).await?;
        let response = client(&self.settings, metadata.clone())
            .exchange_code(AuthorizationCode::new(code))
            .map_err(|err| failed("The provider has no address for tokens", &err))?
            .set_pkce_verifier(PkceCodeVerifier::new(flow.pkce_verifier))
            .request_async(&self.http)
            .await
            .map_err(|err| match err {
                openidconnect::RequestTokenError::Request(err) => unavailable(&err),
                // Only the code: the description and the response could contain anything
                openidconnect::RequestTokenError::ServerResponse(response) => {
                    failed("The provider refused the code", response.error())
                }
                openidconnect::RequestTokenError::Parse(err, _) => {
                    failed("The provider sent an unexpected response", &err)
                }
                openidconnect::RequestTokenError::Other(err) => {
                    failed("The provider sent an unexpected response", &err)
                }
            })?;
        let Some(id_token) = response.id_token() else {
            return Err(failed("The login failed", &"there is no ID token"));
        };

        let nonce = Nonce::new(flow.nonce);
        let mut result = verified_subject(&self.settings, metadata, id_token, &nonce);
        if result.as_ref().is_err_and(may_have_new_keys) {
            let metadata = self.metadata(true).await?;
            result = verified_subject(&self.settings, metadata, id_token, &nonce);
        }
        let subject =
            result.map_err(|err| failed("The ID token is not valid", &error_text(&err)))?;
        Ok(Identity {
            issuer: self.issuer().to_string(),
            subject,
        })
    }

    /// The description of the provider with its keys.
    async fn metadata(&self, reload: bool) -> Result<CoreProviderMetadata, OidcProblem> {
        // Held during the request, so that several logins at once cause only one
        let mut cached = self.metadata.lock().await;
        if let Some((loaded_at, metadata)) = &*cached {
            if !reload && loaded_at.elapsed() < METADATA_LIFETIME {
                return Ok(metadata.clone());
            }
        }
        let metadata =
            CoreProviderMetadata::discover_async(self.settings.issuer.clone(), &self.http)
                .await
                .map_err(|err| unavailable(&err))?;
        *cached = Some((Instant::now(), metadata.clone()));
        Ok(metadata)
    }
}

fn client(settings: &OidcSettings, metadata: CoreProviderMetadata) -> Client {
    // `client_secret_basic` is the default when the provider does not list any
    let auth_type = match metadata.token_endpoint_auth_methods_supported() {
        Some(methods)
            if !methods.contains(&CoreClientAuthMethod::ClientSecretBasic)
                && methods.contains(&CoreClientAuthMethod::ClientSecretPost) =>
        {
            AuthType::RequestBody
        }
        _ => AuthType::BasicAuth,
    };
    CoreClient::from_provider_metadata(
        metadata,
        settings.client_id.clone(),
        Some(settings.client_secret.clone()),
    )
    .set_redirect_uri(settings.redirect_url.clone())
    .set_auth_type(auth_type)
}

/// Checks signature, issuer, audience, expiry and nonce of an ID token, and returns whom it names.
fn verified_subject(
    settings: &OidcSettings,
    metadata: CoreProviderMetadata,
    id_token: &CoreIdToken,
    nonce: &Nonce,
) -> Result<String, ClaimsVerificationError> {
    let client = client(settings, metadata);
    let claims = id_token.claims(&client.id_token_verifier(), nonce)?;
    Ok(claims.subject().to_string())
}

/// Whether the signature may be right, but made with a key that is not known yet.
fn may_have_new_keys(err: &ClaimsVerificationError) -> bool {
    matches!(
        err,
        ClaimsVerificationError::SignatureVerification(
            SignatureVerificationError::NoMatchingKey | SignatureVerificationError::CryptoError(_)
        )
    )
}

fn failed(what: &str, err: &dyn std::fmt::Display) -> OidcProblem {
    tracing::warn!(error = %err, "OpenID Connect: {what}");
    OidcProblem::Failed
}

fn unavailable(err: &dyn std::error::Error) -> OidcProblem {
    tracing::warn!(error = %error_text(err), "The OpenID Connect provider cannot be used");
    OidcProblem::Unavailable
}

/// An error with its causes, which name the actual problem.
fn error_text(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut cause = err.source();
    while let Some(err) = cause {
        text.push_str(": ");
        text.push_str(&err.to_string());
        cause = err.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
    use openidconnect::core::CoreJsonWebKeySet;
    use rand::rngs::OsRng;
    use rsa::pkcs1::EncodeRsaPrivateKey;
    use rsa::traits::PublicKeyParts;
    use rsa::RsaPrivateKey;
    use serde_json::{json, Value};

    const ISSUER: &str = "https://id.example.com/realm/";

    fn variables() -> OidcVariables {
        OidcVariables {
            issuer: Some(ISSUER.to_string()),
            client_id: Some("koillection".to_string()),
            client_secret: Some("client-secret".to_string()),
            public_url: Some("https://koi.example.com".to_string()),
            button_label: None,
        }
    }

    fn settings() -> OidcSettings {
        OidcSettings::new(&variables())
            .expect("valid settings")
            .expect("settings are set")
    }

    #[test]
    fn nothing_set_means_no_provider() {
        let empty = OidcVariables {
            issuer: Some(" ".to_string()),
            client_secret: Some(String::new()),
            ..OidcVariables::default()
        };
        for variables in [OidcVariables::default(), empty] {
            assert!(OidcSettings::new(&variables).expect("valid").is_none());
        }
    }

    #[test]
    fn incomplete_settings_are_refused() {
        type Setting = fn(&mut OidcVariables) -> &mut Option<String>;
        let settings: [(&str, Setting); 4] = [
            ("OIDC_ISSUER", |v| &mut v.issuer),
            ("OIDC_CLIENT_ID", |v| &mut v.client_id),
            ("OIDC_CLIENT_SECRET", |v| &mut v.client_secret),
            ("OIDC_PUBLIC_URL", |v| &mut v.public_url),
        ];
        for (name, setting) in settings {
            let mut variables = variables();
            *setting(&mut variables) = None;
            let err = OidcSettings::new(&variables).expect_err(name);
            assert_eq!(err, OidcSettingsError::Missing(name));
        }
        let only_label = OidcVariables {
            button_label: Some("Company login".to_string()),
            ..OidcVariables::default()
        };
        assert!(OidcSettings::new(&only_label).is_err());
    }

    #[test]
    fn wrong_addresses_are_refused() {
        for address in [
            "id.example.com",
            "ftp://id.example.com",
            "https://id.example.com/?a=b",
            "https://id.example.com/#a",
            "https://user:pw@id.example.com",
        ] {
            let mut issuer = variables();
            issuer.issuer = Some(address.to_string());
            assert!(OidcSettings::new(&issuer).is_err(), "{address}");
            let mut public_url = variables();
            public_url.public_url = Some(address.to_string());
            assert!(OidcSettings::new(&public_url).is_err(), "{address}");
        }
        let mut with_path = variables();
        with_path.public_url = Some("https://example.com/koi".to_string());
        assert!(OidcSettings::new(&with_path).is_err());
    }

    #[test]
    fn addresses_are_derived_from_the_public_url() {
        for public_url in ["http://nas.lan:8080", "http://nas.lan:8080/"] {
            let mut variables = variables();
            variables.public_url = Some(public_url.to_string());
            let settings = OidcSettings::new(&variables).expect("valid").expect("set");
            assert_eq!(
                settings.redirect_url.as_str(),
                "http://nas.lan:8080/api/auth/oidc/callback"
            );
            let provider = OidcProvider::new(settings, "secret").expect("provider");
            let login = provider.login_dto();
            assert_eq!(login.login_url, "http://nas.lan:8080/api/auth/oidc/login");
            assert_eq!(login.button_label, DEFAULT_BUTTON_LABEL);
            // Providers compare it exactly
            assert_eq!(provider.issuer(), ISSUER);
        }
    }

    fn flow(expires_in: i64) -> Flow {
        Flow {
            purpose: FlowPurpose::Link {
                user_id: "alice".to_string(),
            },
            state: "the-state".to_string(),
            nonce: "the-nonce".to_string(),
            pkce_verifier: "the-verifier".to_string(),
            expires_at: Utc::now().timestamp() + expires_in,
        }
    }

    #[test]
    fn a_flow_needs_its_state_and_ends_after_a_while() {
        assert!(flow(60).matches("the-state"));
        assert!(!flow(60).matches("another-state"));
        assert!(!flow(60).matches(""));
        assert!(!flow(0).matches("the-state"));
    }

    #[test]
    fn flow_cookies_cannot_be_read_or_changed() {
        let cookies = FlowCookies::new("secret");
        let value = cookies.seal(&flow(60)).expect("seal");
        let opened = cookies.open(&value).expect("open");
        assert!(opened.matches("the-state"));
        assert_eq!(opened.purpose, flow(60).purpose);
        assert_eq!(opened.pkce_verifier, "the-verifier");

        let bytes = URL_SAFE_NO_PAD.decode(&value).expect("base64");
        assert!(!String::from_utf8_lossy(&bytes).contains("the-verifier"));
        for changed in [0, NONCE_LEN, bytes.len() - 1] {
            let mut bytes = bytes.clone();
            bytes[changed] ^= 1;
            assert!(cookies.open(&URL_SAFE_NO_PAD.encode(bytes)).is_none());
        }
        assert!(FlowCookies::new("other").open(&value).is_none());
        for wrong in ["", "!", "AAAA", r#"{"state":"the-state"}"#] {
            assert!(cookies.open(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn the_flow_cookie_is_secure_only_over_https() {
        let header = |https| set_flow_cookie("value", 600, https)[SET_COOKIE].clone();
        assert_eq!(
            header(true),
            "__Host-koi_oidc=value; Path=/; HttpOnly; SameSite=Lax; Max-Age=600; Secure"
        );
        assert_eq!(
            header(false),
            "koi_oidc=value; Path=/; HttpOnly; SameSite=Lax; Max-Age=600"
        );
    }

    struct Signer {
        key: EncodingKey,
        metadata: CoreProviderMetadata,
    }

    fn signer(kid: &str) -> Signer {
        let key = RsaPrivateKey::new(&mut OsRng, 2048).expect("generate rsa key");
        let jwks: CoreJsonWebKeySet = serde_json::from_value(json!({ "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": kid,
            "n": URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),
            "e": URL_SAFE_NO_PAD.encode(key.e().to_bytes_be()),
        }]}))
        .expect("key set");
        let metadata: CoreProviderMetadata = serde_json::from_value(json!({
            "issuer": ISSUER,
            "authorization_endpoint": "https://id.example.com/authorize",
            "token_endpoint": "https://id.example.com/token",
            "jwks_uri": "https://id.example.com/jwks",
            "response_types_supported": ["code"],
            "subject_types_supported": ["public"],
            "id_token_signing_alg_values_supported": ["RS256"],
        }))
        .expect("metadata");
        let der = key.to_pkcs1_der().expect("encode key");
        Signer {
            key: EncodingKey::from_rsa_der(der.as_bytes()),
            metadata: metadata.set_jwks(jwks),
        }
    }

    fn sign(signer: &Signer, kid: &str, change: impl FnOnce(&mut Value)) -> CoreIdToken {
        let now = Utc::now().timestamp();
        let mut claims = json!({
            "iss": ISSUER,
            "aud": "koillection",
            "sub": "user-1",
            "nonce": "the-nonce",
            "iat": now,
            "exp": now + 300,
        });
        change(&mut claims);
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(kid.to_string());
        let token = encode(&header, &claims, &signer.key).expect("sign");
        serde_json::from_value(Value::String(token)).expect("parse token")
    }

    fn verify(signer: &Signer, token: &CoreIdToken) -> Result<String, ClaimsVerificationError> {
        let nonce = Nonce::new("the-nonce".to_string());
        verified_subject(&settings(), signer.metadata.clone(), token, &nonce)
    }

    #[test]
    fn accepts_only_id_tokens_for_this_login() {
        let signer = signer("key-1");
        let subject = verify(&signer, &sign(&signer, "key-1", |_| ())).expect("valid token");
        assert_eq!(subject, "user-1");

        let past = Utc::now().timestamp() - 60;
        for (claim, value) in [
            ("iss", json!("https://evil.example.com")),
            ("aud", json!("another-app")),
            ("aud", json!(["koillection", "another-app"])),
            ("nonce", json!("another-nonce")),
            ("nonce", Value::Null),
            ("exp", json!(past)),
        ] {
            let token = sign(&signer, "key-1", |claims| claims[claim] = value.clone());
            let err = verify(&signer, &token).expect_err(claim);
            assert!(!may_have_new_keys(&err), "{claim}: {err}");
        }
    }

    #[test]
    fn refuses_wrong_signatures_and_asks_for_new_keys() {
        let known = signer("key-1");
        let other = signer("key-2");
        for kid in ["key-1", "key-2"] {
            let token = sign(&other, kid, |_| ());
            let err = verify(&known, &token).expect_err(kid);
            assert!(may_have_new_keys(&err), "{kid}: {err}");
        }
    }

    #[test]
    fn refuses_unsigned_tokens_and_unexpected_algorithms() {
        let signer = signer("key-1");
        let signed = sign(&signer, "key-1", |_| ()).to_string();
        let payload = signed.split('.').nth(1).expect("payload");
        let none = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
        let token: CoreIdToken =
            serde_json::from_value(json!(format!("{none}.{payload}."))).expect("parse token");
        assert!(verify(&signer, &token).is_err());

        // The provider does not list HS256, although this is signed with the right secret
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).expect("base64"))
                .expect("claims");
        let key = EncodingKey::from_secret(b"client-secret");
        let token = encode(&Header::new(Algorithm::HS256), &claims, &key).expect("sign");
        let token: CoreIdToken = serde_json::from_value(json!(token)).expect("parse token");
        assert!(verify(&signer, &token).is_err());
    }
}
