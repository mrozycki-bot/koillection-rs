use std::env;
use std::path::PathBuf;

use anyhow::Context;
use sqlx::postgres::PgConnectOptions;

use crate::api::client_address::{TrustedProxies, TrustedProxiesError};
use crate::api::request_security::{RequestSecurity, RequestSecurityError};
use crate::auth::oidc::{OidcSettings, OidcSettingsError, OidcVariables};
use crate::services::ssrf::AllowedLocalServers;

/// Default maximum upload body size (100 MiB) when `UPLOAD_MAX_FILESIZE` is not set.
pub const DEFAULT_UPLOAD_MAX_FILESIZE: usize = 100 * 1024 * 1024;

/// The value earlier versions used when `APP_SECRET` was not set. It is public, so it protects nothing.
pub const PUBLIC_DEFAULT_APP_SECRET: &str = "dev-app-secret";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppSecretError {
    #[error(
        "APP_SECRET is not set or is empty. Set it to a long random value, for example the output \
         of `openssl rand -hex 32`, and start the server again."
    )]
    Missing,
    #[error(
        "APP_SECRET is set to the publicly known default of earlier versions. Set it to a long \
         random value, for example the output of `openssl rand -hex 32`, and start the server again."
    )]
    PublicDefault,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url_override: Option<String>,
    pub db_driver: Option<String>,
    pub db_version: Option<String>,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub jwt_secret_key: PathBuf,
    pub jwt_public_key: PathBuf,
    pub jwt_passphrase: String,
    /// Empty when `APP_SECRET` is not set; `serve` refuses to start then, see
    /// [`AppConfig::check_app_secret`].
    pub app_secret: String,
    /// The secret used before `app_secret`, to re-encrypt stored credentials after a change.
    pub app_secret_previous: Option<String>,
    /// Checked by [`AppConfig::request_security`], like `cookie_secure`.
    pub cors_allow_origin: Option<String>,
    pub cookie_secure: Option<String>,
    /// Checked by [`AppConfig::trusted_proxies`].
    pub trusted_proxies: Option<String>,
    /// Checked by [`AppConfig::oidc_settings`].
    pub oidc: OidcVariables,
    pub upload_max_filesize: usize,
    pub allowed_local_servers: AllowedLocalServers,
    pub listen_addr: std::net::IpAddr,
    pub port: u16,
    pub uploads_dir: PathBuf,
    pub static_dir: PathBuf,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let project_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        let database_url_override = env::var("DATABASE_URL").ok().filter(|v| !v.is_empty());
        let db_driver = env::var("DB_DRIVER").ok().filter(|v| !v.is_empty());
        let db_version = env::var("DB_VERSION").ok().filter(|v| !v.is_empty());
        let db_host = env::var("DB_HOST").unwrap_or_else(|_| "localhost".to_string());
        let db_port = env::var("DB_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(5432);
        let db_name = env::var("DB_NAME").unwrap_or_else(|_| "koillection".to_string());
        let db_user = env::var("DB_USER").unwrap_or_else(|_| "postgres".to_string());
        let db_password = env::var("DB_PASSWORD").unwrap_or_else(|_| "password".to_string());

        let jwt_secret_raw = env::var("JWT_SECRET_KEY")
            .unwrap_or_else(|_| "%kernel.project_dir%/config/jwt/private.pem".to_string());
        let jwt_public_raw = env::var("JWT_PUBLIC_KEY")
            .unwrap_or_else(|_| "%kernel.project_dir%/config/jwt/public.pem".to_string());
        let jwt_passphrase = env::var("JWT_PASSPHRASE").unwrap_or_default();
        let app_secret = env::var("APP_SECRET").unwrap_or_default();
        let app_secret_previous = env::var("APP_SECRET_PREVIOUS")
            .ok()
            .filter(|v| !v.is_empty());
        let cors_allow_origin = env::var("CORS_ALLOW_ORIGIN").ok();
        let cookie_secure = env::var("COOKIE_SECURE").ok();
        let trusted_proxies = env::var("TRUSTED_PROXIES").ok();
        let oidc = OidcVariables {
            issuer: env::var("OIDC_ISSUER").ok(),
            client_id: env::var("OIDC_CLIENT_ID").ok(),
            client_secret: env::var("OIDC_CLIENT_SECRET").ok(),
            public_url: env::var("OIDC_PUBLIC_URL").ok(),
            button_label: env::var("OIDC_BUTTON_LABEL").ok(),
        };
        let upload_max_filesize =
            parse_upload_max_filesize(env::var("UPLOAD_MAX_FILESIZE").ok().as_deref());

        let allowed_local_servers =
            AllowedLocalServers::parse(&env::var("ALLOWED_LOCAL_SERVERS").unwrap_or_default());

        let listen_addr = env::var("LISTEN_ADDR")
            .ok()
            .and_then(|v| v.trim().parse::<std::net::IpAddr>().ok())
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));

        let port = parse_port(
            env::var("FRANKENPHP_SERVER_NAME").ok().as_deref(),
            env::var("PORT").ok().as_deref(),
        );

        let uploads_dir = env::var("UPLOADS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./uploads"));
        let static_dir = env::var("STATIC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./dist"));

        Self {
            database_url_override,
            db_driver,
            db_version,
            db_host,
            db_port,
            db_name,
            db_user,
            db_password,
            jwt_secret_key: resolve_project_path(&jwt_secret_raw, &project_dir),
            jwt_public_key: resolve_project_path(&jwt_public_raw, &project_dir),
            jwt_passphrase,
            app_secret,
            app_secret_previous,
            cors_allow_origin,
            cookie_secure,
            trusted_proxies,
            oidc,
            upload_max_filesize,
            allowed_local_servers,
            listen_addr,
            port,
            uploads_dir,
            static_dir,
        }
    }

    /// Checks that `APP_SECRET` can protect stored credentials. Only `serve` needs it.
    pub fn check_app_secret(&self) -> Result<(), AppSecretError> {
        validate_app_secret(&self.app_secret)
    }

    /// Checks the settings that protect against other websites. Only `serve` needs them.
    pub fn request_security(&self) -> Result<RequestSecurity, RequestSecurityError> {
        RequestSecurity::new(
            self.cors_allow_origin.as_deref(),
            self.cookie_secure.as_deref(),
        )
    }

    /// Checks which reverse proxies may tell the address of a client. Only `serve` needs them.
    pub fn trusted_proxies(&self) -> Result<TrustedProxies, TrustedProxiesError> {
        TrustedProxies::new(self.trusted_proxies.as_deref())
    }

    /// Checks the settings of the OpenID Connect provider, `None` without any. Only `serve` needs them.
    pub fn oidc_settings(&self) -> Result<Option<OidcSettings>, OidcSettingsError> {
        OidcSettings::new(&self.oidc)
    }

    /// `DATABASE_URL`, or else the separate settings. Those are used as they are, without a URL in
    /// between, in which characters such as `@` or `/` in a password would have a meaning.
    pub fn database_options(&self) -> anyhow::Result<PgConnectOptions> {
        if let Some(url) = &self.database_url_override {
            return url.parse().context("DATABASE_URL is not valid");
        }
        let mut options = PgConnectOptions::new()
            .host(&self.db_host)
            .port(self.db_port);
        // An empty setting leaves the choice to the standard variables of PostgreSQL, as in a URL
        if !self.db_user.is_empty() {
            options = options.username(&self.db_user);
        }
        if !self.db_password.is_empty() {
            options = options.password(&self.db_password);
        }
        if !self.db_name.is_empty() {
            options = options.database(&self.db_name);
        }
        Ok(options)
    }
}

fn validate_app_secret(secret: &str) -> Result<(), AppSecretError> {
    match secret.trim() {
        "" => Err(AppSecretError::Missing),
        PUBLIC_DEFAULT_APP_SECRET => Err(AppSecretError::PublicDefault),
        _ => Ok(()),
    }
}

/// Resolves legacy Symfony `%kernel.project_dir%` path placeholders.
pub fn resolve_project_path(raw: &str, project_dir: &std::path::Path) -> PathBuf {
    let base = project_dir.to_string_lossy();
    let replaced = raw.replace("%kernel.project_dir%", &base);
    PathBuf::from(replaced)
}

/// Parses PHP-style `UPLOAD_MAX_FILESIZE` values (e.g. `20M`, `100MB`, `1G`, `512K`, or plain bytes).
pub fn parse_upload_max_filesize(raw: Option<&str>) -> usize {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return DEFAULT_UPLOAD_MAX_FILESIZE;
    };

    let lower = s.to_ascii_lowercase();
    let (num_part, multiplier): (&str, usize) = if let Some(n) = lower.strip_suffix("gb") {
        (n, 1024 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix('g') {
        (n, 1024 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("mb") {
        (n, 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("kb") {
        (n, 1024)
    } else if let Some(n) = lower.strip_suffix('k') {
        (n, 1024)
    } else if let Some(n) = lower.strip_suffix('b') {
        (n, 1)
    } else {
        (lower.as_str(), 1)
    };

    match num_part.trim().parse::<usize>() {
        Ok(val) if val > 0 => val.saturating_mul(multiplier),
        _ => DEFAULT_UPLOAD_MAX_FILESIZE,
    }
}

/// Parses the listening port from `FRANKENPHP_SERVER_NAME` (e.g. `:80`, `http://:80`, `localhost:8080`)
/// or `PORT`, defaulting to `80` when `FRANKENPHP_SERVER_NAME` is set without an explicit port,
/// or `8080` when neither is set.
pub fn parse_port(frankenphp_server_name: Option<&str>, port_env: Option<&str>) -> u16 {
    if let Some(raw) = frankenphp_server_name {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if let Some((_, port_str)) = trimmed.rsplit_once(':') {
                let digits: String = port_str
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(port) = digits.parse::<u16>() {
                    return port;
                }
            }
            return 80;
        }
    }
    if let Some(raw) = port_env {
        if let Ok(port) = raw.trim().parse::<u16>() {
            return port;
        }
    }
    8080
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::ConnectOptions;

    #[test]
    fn database_settings_may_contain_special_characters() {
        let mut config = AppConfig::from_env();
        config.database_url_override = None;
        config.db_host = "db.example".to_string();
        config.db_port = 5433;
        config.db_name = "my/data?base".to_string();
        config.db_user = "ko:i@home".to_string();
        for (password, encoded) in [
            ("p@ss", "p%40ss"),
            ("p/ss", "p%2Fss"),
            ("p:ss", "p%3Ass"),
            ("p#ss", "p%23ss"),
            ("p%ss", "p%25ss"),
            ("p%40ss", "p%2540ss"),
            ("p ss ", "p%20ss%20"),
            ("p?ss", "p%3Fss"),
        ] {
            config.db_password = password.to_string();
            let options = config.database_options().expect(password);
            assert_eq!(options.get_host(), "db.example");
            assert_eq!(options.get_port(), 5433);
            assert_eq!(options.get_database(), Some("my/data?base"));
            assert_eq!(options.get_username(), "ko:i@home");

            // The options show the password only as a part of a URL, which needs a plain user
            let url = options.username("koi").to_url_lossy();
            assert_eq!(url.password(), Some(encoded), "{password}");
        }
    }

    #[test]
    fn database_url_replaces_the_separate_settings() {
        let mut config = AppConfig::from_env();
        config.db_host = "ignored".to_string();
        config.database_url_override = Some("postgresql://koi:p%40ss@db.example/books".to_string());
        let options = config.database_options().expect("valid URL");
        assert_eq!(options.get_host(), "db.example");
        assert_eq!(options.get_username(), "koi");
        assert_eq!(options.get_database(), Some("books"));
        assert_eq!(options.to_url_lossy().password(), Some("p%40ss"));

        config.database_url_override = Some("no-database".to_string());
        assert!(config.database_options().is_err());
    }

    #[test]
    fn accepts_only_an_app_secret_that_is_not_public() {
        assert_eq!(validate_app_secret("a-value-only-i-know"), Ok(()));
        assert_eq!(validate_app_secret(""), Err(AppSecretError::Missing));
        assert_eq!(validate_app_secret(" \n"), Err(AppSecretError::Missing));
        assert_eq!(
            validate_app_secret("dev-app-secret"),
            Err(AppSecretError::PublicDefault)
        );
        assert_eq!(
            validate_app_secret("dev-app-secret\n"),
            Err(AppSecretError::PublicDefault)
        );
    }

    #[test]
    fn parses_frankenphp_server_name_ports() {
        assert_eq!(parse_port(Some(":80"), None), 80);
        assert_eq!(parse_port(Some("http://:8080"), None), 8080);
        assert_eq!(parse_port(Some("localhost:3000"), None), 3000);
        assert_eq!(parse_port(Some("collections.example.com"), None), 80);
        assert_eq!(parse_port(None, Some("9000")), 9000);
        assert_eq!(parse_port(None, None), 8080);
    }

    #[test]
    fn parses_upload_max_filesize_values() {
        assert_eq!(parse_upload_max_filesize(None), DEFAULT_UPLOAD_MAX_FILESIZE);
        assert_eq!(parse_upload_max_filesize(Some("20M")), 20 * 1024 * 1024);
        assert_eq!(parse_upload_max_filesize(Some("64MB")), 64 * 1024 * 1024);
        assert_eq!(parse_upload_max_filesize(Some("512K")), 512 * 1024);
        assert_eq!(parse_upload_max_filesize(Some("1G")), 1024 * 1024 * 1024);
        assert_eq!(parse_upload_max_filesize(Some("1048576")), 1_048_576);
        assert_eq!(
            parse_upload_max_filesize(Some("invalid")),
            DEFAULT_UPLOAD_MAX_FILESIZE
        );
    }

    #[test]
    fn resolves_kernel_project_dir_placeholder() {
        let dir = PathBuf::from("/app");
        let resolved = resolve_project_path("%kernel.project_dir%/config/jwt/private.pem", &dir);
        assert_eq!(resolved, PathBuf::from("/app/config/jwt/private.pem"));
    }
}
