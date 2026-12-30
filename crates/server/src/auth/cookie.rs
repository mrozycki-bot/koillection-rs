//! The login cookie of the web app.
//!
//! Browsers share cookies between all ports of a host and between http and https, but plain http
//! cannot replace a `Secure` cookie. The secure cookie therefore has its own name, so that a login
//! over https never blocks one over plain http on the same host.

use std::convert::Infallible;

use axum::extract::FromRequestParts;
use http::header::{HeaderValue, COOKIE, SET_COOKIE};
use http::request::Parts;
use http::HeaderMap;

use crate::auth::jwt::LoginToken;
use crate::state::AppState;

const PLAIN_COOKIE: &str = "koi_token";
/// Browsers accept the `__Host-` prefix only with `Secure`, `Path=/` and no `Domain`.
const SECURE_COOKIE: &str = "__Host-koi_token";

/// Creates the `Set-Cookie` headers that fit how the browser reached the server.
#[derive(Debug, Clone, Copy)]
pub struct LoginCookies {
    https: bool,
}

impl LoginCookies {
    /// For a browser that reaches the server over https, or not, independent of the request.
    pub fn new(https: bool) -> Self {
        Self { https }
    }

    /// Headers that sign the browser in with `login`, for as long as its token is valid.
    pub fn issue(self, login: &LoginToken) -> HeaderMap {
        let token = &login.token;
        let max_age = login.lifetime.seconds();
        if self.https {
            set_cookies([secure_cookie(token, max_age)])
        } else {
            // A left over secure cookie would be preferred to the new one
            set_cookies([plain_cookie(token, max_age), secure_cookie("", 0)])
        }
    }

    /// Headers that sign the browser out.
    pub fn clear(self) -> HeaderMap {
        set_cookies([plain_cookie("", 0), secure_cookie("", 0)])
    }
}

impl FromRequestParts<AppState> for LoginCookies {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self {
            https: state.security.is_https(&parts.headers),
        })
    }
}

fn plain_cookie(token: &str, max_age: u32) -> String {
    format!("{PLAIN_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}")
}

fn secure_cookie(token: &str, max_age: u32) -> String {
    format!("{SECURE_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}; Secure")
}

fn set_cookies<const N: usize>(cookies: [String; N]) -> HeaderMap {
    cookies
        .iter()
        .filter_map(|cookie| HeaderValue::from_str(cookie).ok())
        .map(|value| (SET_COOKIE, value))
        .collect()
}

/// The token in the login cookie of a request.
pub fn login_cookie_token(headers: &HeaderMap) -> Option<&str> {
    cookie_value(headers, SECURE_COOKIE).or_else(|| cookie_value(headers, PLAIN_COOKIE))
}

pub(super) fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|header| header.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(key, _)| *key == name)
        .map(|(_, value)| value.trim())
        .find(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::jwt::LoginLifetime;

    fn lines(headers: &HeaderMap) -> Vec<&str> {
        headers
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().expect("text"))
            .collect()
    }

    fn login(lifetime: LoginLifetime) -> LoginToken {
        LoginToken {
            token: "abc".to_string(),
            lifetime,
        }
    }

    fn request(cookies: &[&'static str]) -> HeaderMap {
        cookies
            .iter()
            .map(|cookie| (COOKIE, HeaderValue::from_static(cookie)))
            .collect()
    }

    #[test]
    fn https_gets_a_secure_cookie() {
        let headers = LoginCookies { https: true }.issue(&login(LoginLifetime::Month));
        assert_eq!(
            lines(&headers),
            ["__Host-koi_token=abc; Path=/; HttpOnly; SameSite=Lax; Max-Age=2628000; Secure"]
        );
    }

    #[test]
    fn plain_http_gets_a_cookie_that_browsers_accept_there() {
        let headers = LoginCookies { https: false }.issue(&login(LoginLifetime::Day));
        assert_eq!(
            lines(&headers),
            [
                "koi_token=abc; Path=/; HttpOnly; SameSite=Lax; Max-Age=86400",
                "__Host-koi_token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure",
            ]
        );
    }

    #[test]
    fn signing_out_removes_both_cookies() {
        for https in [true, false] {
            let headers = LoginCookies { https }.clear();
            let lines = lines(&headers);
            assert!(lines[0].starts_with("koi_token=;"));
            assert!(lines[1].starts_with("__Host-koi_token=;"));
            assert!(lines.iter().all(|line| line.contains("Max-Age=0")));
        }
    }

    #[test]
    fn reads_either_cookie_and_prefers_the_secure_one() {
        let token = |cookies| login_cookie_token(&request(cookies)).map(str::to_string);
        assert_eq!(token(&["a=b; koi_token=plain"]).as_deref(), Some("plain"));
        assert_eq!(
            token(&["koi_token=plain", "__Host-koi_token=secure"]).as_deref(),
            Some("secure")
        );
        assert_eq!(
            token(&["__Host-koi_token=; koi_token=plain"]).as_deref(),
            Some("plain")
        );
        assert_eq!(token(&["koi_token=; other_koi_token=x"]), None);
        assert_eq!(token(&[]), None);
    }
}
