//! Protection against other websites: CORS, refused changes, and security headers.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use http::header::{self, HeaderValue};
use http::{HeaderMap, Method};
use koillection_shared::WEB_APP_HEADER;
use regex::{Regex, RegexBuilder};
use tower_http::cors::{AllowOrigin, CorsLayer};
use url::Url;

use crate::api::error::ApiError;
use crate::auth::cookie::login_cookie_token;
use crate::auth::extractor::authorization_token;

/// The default of Legacy PHP: only apps on the same computer.
const DEFAULT_CORS_ALLOW_ORIGIN: &str = r"^https?://(localhost|127\.0\.0\.1)(:[0-9]+)?$";

/// One year. Unlike Legacy PHP without `includeSubDomains` and `preload`, which would also force
/// https on other services of the domain.
const HSTS: HeaderValue = HeaderValue::from_static("max-age=31536000");

#[derive(Debug, thiserror::Error)]
pub enum RequestSecurityError {
    #[error(
        "CORS_ALLOW_ORIGIN is not a valid regular expression: {0}\n\
         Set it to a pattern such as `^https://app\\.example\\.com$`, or remove it to allow only \
         localhost. Lookahead, lookbehind and backreferences are not supported."
    )]
    CorsAllowOrigin(#[source] regex::Error),
    #[error("COOKIE_SECURE is set to `{0}`. Use `auto`, `always` or `never`.")]
    CookieSecure(String),
}

/// When the login cookie is marked `Secure`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CookieSecure {
    Auto,
    Always,
    Never,
}

/// The checked settings `CORS_ALLOW_ORIGIN` and `COOKIE_SECURE`.
#[derive(Debug)]
pub struct RequestSecurity {
    cors_allow_origin: Regex,
    cookie_secure: CookieSecure,
}

impl RequestSecurity {
    /// Empty settings count as unset.
    pub fn new(
        cors_allow_origin: Option<&str>,
        cookie_secure: Option<&str>,
    ) -> Result<Self, RequestSecurityError> {
        let pattern = cors_allow_origin
            .filter(|pattern| !pattern.trim().is_empty())
            .unwrap_or(DEFAULT_CORS_ALLOW_ORIGIN);
        // Legacy PHP ignores case, too
        let cors_allow_origin = RegexBuilder::new(pattern)
            .case_insensitive(true)
            .build()
            .map_err(RequestSecurityError::CorsAllowOrigin)?;

        let cookie_secure = cookie_secure.unwrap_or_default().trim();
        let cookie_secure = match cookie_secure.to_ascii_lowercase().as_str() {
            "" | "auto" => CookieSecure::Auto,
            "always" => CookieSecure::Always,
            "never" => CookieSecure::Never,
            _ => {
                return Err(RequestSecurityError::CookieSecure(
                    cookie_secure.to_string(),
                ))
            }
        };

        Ok(Self {
            cors_allow_origin,
            cookie_secure,
        })
    }

    /// Whether the browser reached the server over https.
    ///
    /// The server itself speaks only plain http, so this relies on what the client or a proxy says.
    /// A wrong answer affects only the client that gave it.
    pub fn is_https(&self, headers: &HeaderMap) -> bool {
        match self.cookie_secure {
            CookieSecure::Always => true,
            CookieSecure::Never => false,
            CookieSecure::Auto => {
                // Browsers send their own address with every change, which no proxy setup can break
                let origin = text(headers, header::ORIGIN.as_str()).unwrap_or_default();
                if origin.starts_with("https://") {
                    return true;
                }
                if origin.starts_with("http://") {
                    return false;
                }
                // The first of several proxies is the one that the browser talks to
                text(headers, "x-forwarded-proto")
                    .and_then(|protocols| protocols.split(',').next())
                    .is_some_and(|protocol| protocol.trim().eq_ignore_ascii_case("https"))
            }
        }
    }

    /// Whether cookies for the app at `address` are for https. Unlike [`Self::is_https`], this also
    /// works for requests without `Origin`, such as a return from another website.
    pub fn uses_https(&self, address: &Url) -> bool {
        match self.cookie_secure {
            CookieSecure::Always => true,
            CookieSecure::Never => false,
            CookieSecure::Auto => address.scheme() == "https",
        }
    }

    /// Allows other origins to use the API with a token. They cannot use the login cookie, because
    /// `Access-Control-Allow-Credentials` is never sent, and [`WEB_APP_HEADER`] must not be allowed.
    fn cors_layer(&self) -> CorsLayer {
        let pattern = self.cors_allow_origin.clone();
        CorsLayer::new()
            .allow_origin(AllowOrigin::predicate(move |origin, _| {
                origin.to_str().is_ok_and(|origin| pattern.is_match(origin))
            }))
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
    }
}

/// Adds the protection that every response of the server needs.
pub fn protect<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    security: &Arc<RequestSecurity>,
) -> Router<S> {
    router
        .layer(middleware::from_fn(refuse_changes_from_other_origins))
        .layer(middleware::from_fn_with_state(
            Arc::clone(security),
            add_security_headers,
        ))
        .layer(security.cors_layer())
}

/// Keeps browsers and proxies from storing responses, for routes with private data.
pub async fn no_store(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

async fn add_security_headers(
    State(security): State<Arc<RequestSecurity>>,
    req: Request,
    next: Next,
) -> Response {
    let is_https = security.is_https(req.headers());
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    if is_https {
        headers.insert(header::STRICT_TRANSPORT_SECURITY, HSTS);
    }
    resp
}

async fn refuse_changes_from_other_origins(req: Request, next: Next) -> Response {
    let headers = req.headers();
    // Browsers add the cookie on their own, but never a token
    let uses_cookie =
        authorization_token(headers).is_none() && login_cookie_token(headers).is_some();
    if !req.method().is_safe() && uses_cookie && !is_from_own_origin(headers) {
        return ApiError::forbidden(
            "Changes from another origin are refused. Use an API token instead of the login cookie.",
        )
        .into_response();
    }
    next.run(req).await
}

/// Whether a request comes from the web app of this server, or not from a website at all.
fn is_from_own_origin(headers: &HeaderMap) -> bool {
    // The answer of the browser itself, but older ones and those on plain http do not send it
    if let Some(site) = text(headers, "sec-fetch-site") {
        return matches!(site, "same-origin" | "none");
    }
    // Other websites cannot send this header, because CORS never allows it. It keeps the web app
    // working behind proxies that replace the `Host` header.
    if headers.contains_key(WEB_APP_HEADER) {
        return true;
    }
    match headers.get(header::ORIGIN) {
        // Browsers always name the origin of a change, so this is a script or an app
        None => true,
        Some(origin) => origin
            .to_str()
            .is_ok_and(|origin| is_origin_of_host(origin, text(headers, header::HOST.as_str()))),
    }
}

fn is_origin_of_host(origin: &str, host: Option<&str>) -> bool {
    let (Ok(origin), Some(host)) = (Url::parse(origin), host) else {
        return false;
    };
    // The scheme only decides which port may be left out
    Url::parse(&format!("{}://{host}", origin.scheme()))
        .is_ok_and(|own| own.origin() == origin.origin())
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::routing::get;
    use http::StatusCode;
    use tower::ServiceExt;

    const COOKIE: (&str, &str) = ("cookie", "koi_token=abc");
    const HOST: (&str, &str) = ("host", "koi.lan:8080");
    const OTHER: (&str, &str) = ("origin", "http://koi.lan:3000");

    fn security(cors: Option<&str>, cookie: Option<&str>) -> RequestSecurity {
        RequestSecurity::new(cors, cookie).expect("valid settings")
    }

    async fn send(
        cors: Option<&str>,
        method: Method,
        headers: &[(&'static str, &'static str)],
    ) -> Response {
        let routes = Router::new()
            .route("/", get(|| async {}).post(|| async {}))
            .layer(middleware::from_fn(no_store));
        let mut request = Request::builder().method(method).uri("/");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        protect(routes, &Arc::new(security(cors, None)))
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("response")
    }

    async fn is_refused(method: Method, headers: &[(&'static str, &'static str)]) -> bool {
        send(None, method, headers).await.status() == StatusCode::FORBIDDEN
    }

    async fn allows_origin(cors: Option<&str>, origin: &'static str) -> bool {
        let resp = send(cors, Method::GET, &[("origin", origin)]).await;
        let allowed = resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
        assert!(allowed.is_none_or(|value| value == origin));
        allowed.is_some()
    }

    #[tokio::test]
    async fn cors_allows_only_localhost_when_unset() {
        for unset in [None, Some(""), Some(" ")] {
            assert!(allows_origin(unset, "http://localhost:3000").await);
            assert!(allows_origin(unset, "https://127.0.0.1").await);
            assert!(!allows_origin(unset, "https://example.com").await);
            assert!(!allows_origin(unset, "http://localhost.example.com").await);
        }
    }

    #[tokio::test]
    async fn cors_allows_what_the_pattern_matches() {
        let pattern = Some(r"^https://App\.example\.com$");
        assert!(allows_origin(pattern, "https://app.example.com").await);
        assert!(!allows_origin(pattern, "https://app.example.com.evil.org").await);
        assert!(!allows_origin(pattern, "http://localhost").await);
    }

    #[test]
    fn cookies_for_an_address_follow_its_scheme_unless_set() {
        let https = Url::parse("https://koi.example.com").expect("address");
        let http = Url::parse("http://nas.lan").expect("address");
        for (setting, for_https, for_http) in [
            (None, true, false),
            (Some("auto"), true, false),
            (Some("always"), true, true),
            (Some("never"), false, false),
        ] {
            let security = RequestSecurity::new(None, setting).expect("valid settings");
            assert_eq!(security.uses_https(&https), for_https, "{setting:?}");
            assert_eq!(security.uses_https(&http), for_http, "{setting:?}");
        }
    }

    #[test]
    fn wrong_settings_are_errors() {
        for pattern in ["*", "^https://(a", "^(?!evil)"] {
            let err = RequestSecurity::new(Some(pattern), None).expect_err(pattern);
            assert!(err.to_string().contains("CORS_ALLOW_ORIGIN"));
        }
        let err = RequestSecurity::new(None, Some("yes")).expect_err("wrong value");
        assert!(err.to_string().contains("COOKIE_SECURE is set to `yes`"));
    }

    /// The header that keeps the web app working must not become a way in for other origins.
    #[tokio::test]
    async fn cors_never_allows_the_cookie_or_the_web_app_header() {
        let resp = send(
            Some(".*"),
            Method::OPTIONS,
            &[
                ("origin", "https://example.com"),
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", WEB_APP_HEADER),
            ],
        )
        .await;
        let headers = resp.headers();
        assert!(headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS));
        let allowed = text(headers, "access-control-allow-headers").expect("allowed headers");
        assert!(allowed.contains("authorization"));
        assert!(!allowed.contains('*'));
        assert!(!allowed.contains(WEB_APP_HEADER));
    }

    #[test]
    fn detects_https() {
        let is_https = |mode, headers: &[(&'static str, &'static str)]| {
            let headers: HeaderMap = headers
                .iter()
                .map(|(name, value)| {
                    (
                        http::HeaderName::from_static(name),
                        HeaderValue::from_static(value),
                    )
                })
                .collect();
            security(None, mode).is_https(&headers)
        };
        let from_proxy = |value| [("x-forwarded-proto", value)];
        for auto in [None, Some(""), Some("auto"), Some(" AUTO ")] {
            assert!(!is_https(auto, &[]));
            assert!(is_https(auto, &from_proxy("https")));
            assert!(is_https(auto, &from_proxy("HTTPS, http")));
            assert!(!is_https(auto, &from_proxy("http")));
            assert!(!is_https(auto, &from_proxy("http, https")));
            // What the browser says wins over a proxy that says nothing or something wrong
            assert!(is_https(auto, &[("origin", "https://koi.lan")]));
            let wrong_proxy = ("x-forwarded-proto", "https");
            assert!(!is_https(
                auto,
                &[("origin", "http://koi.lan"), wrong_proxy]
            ));
            assert!(is_https(auto, &[("origin", "null"), wrong_proxy]));
        }
        assert!(is_https(Some("always"), &[("origin", "http://koi.lan")]));
        assert!(!is_https(Some("never"), &from_proxy("https")));
    }

    #[tokio::test]
    async fn refuses_changes_from_other_origins_with_the_cookie() {
        assert!(is_refused(Method::POST, &[COOKIE, HOST, OTHER]).await);
        assert!(is_refused(Method::POST, &[COOKIE, HOST, ("origin", "null")]).await);
        let secure = ("cookie", "__Host-koi_token=abc");
        assert!(is_refused(Method::POST, &[secure, HOST, OTHER]).await);
        for site in ["cross-site", "same-site"] {
            assert!(is_refused(Method::POST, &[COOKIE, HOST, ("sec-fetch-site", site)]).await);
        }
        // Without a token in it, the server falls back to the cookie
        let empty = ("authorization", "Bearer ");
        assert!(is_refused(Method::POST, &[COOKIE, HOST, OTHER, empty]).await);
    }

    #[tokio::test]
    async fn accepts_tokens_reads_and_requests_without_a_login_from_other_origins() {
        let token = ("authorization", "Bearer abc");
        assert!(!is_refused(Method::POST, &[token, HOST, OTHER]).await);
        assert!(!is_refused(Method::POST, &[token, COOKIE, HOST, OTHER]).await);
        assert!(!is_refused(Method::GET, &[COOKIE, HOST, OTHER]).await);
        assert!(!is_refused(Method::POST, &[HOST, OTHER]).await);
    }

    #[tokio::test]
    async fn accepts_changes_of_the_web_app_and_of_scripts() {
        for (origin, host) in [
            ("http://koi.lan:8080", "koi.lan:8080"),
            ("http://koi.lan", "KOI.lan"),
            ("https://koi.lan", "koi.lan:443"),
            ("http://192.168.1.5:8080", "192.168.1.5:8080"),
            ("http://[fd00::5]:8080", "[fd00::5]:8080"),
        ] {
            let headers = [COOKIE, ("origin", origin), ("host", host)];
            assert!(!is_refused(Method::POST, &headers).await, "{origin}");
        }
        // Behind a proxy that replaces the host
        let backend = ("host", "backend:80");
        let origin = ("origin", "http://koi.lan");
        assert!(
            !is_refused(
                Method::POST,
                &[COOKIE, backend, origin, (WEB_APP_HEADER, "1")]
            )
            .await
        );
        let same_origin = ("sec-fetch-site", "same-origin");
        assert!(!is_refused(Method::POST, &[COOKIE, backend, origin, same_origin]).await);
        // A script with the cookie
        assert!(!is_refused(Method::POST, &[COOKIE, HOST]).await);
    }

    #[tokio::test]
    async fn sends_hsts_only_over_https_and_no_store() {
        let plain = send(None, Method::GET, &[]).await;
        assert!(!plain
            .headers()
            .contains_key(header::STRICT_TRANSPORT_SECURITY));
        assert_eq!(plain.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(plain.headers()[header::X_FRAME_OPTIONS], "DENY");

        let https = send(None, Method::GET, &[("x-forwarded-proto", "https")]).await;
        assert_eq!(https.headers()[header::STRICT_TRANSPORT_SECURITY], HSTS);
    }
}
