use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url_override: Option<String>,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub jwt_secret_key: PathBuf,
    pub jwt_public_key: PathBuf,
    pub jwt_passphrase: String,
    pub app_secret: String,
    pub cors_allow_origin: Option<String>,
    pub port: u16,
    pub uploads_dir: PathBuf,
    pub static_dir: PathBuf,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let project_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        let database_url_override = env::var("DATABASE_URL").ok().filter(|v| !v.is_empty());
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
        let app_secret = env::var("APP_SECRET").unwrap_or_else(|_| "dev-app-secret".to_string());
        let cors_allow_origin = env::var("CORS_ALLOW_ORIGIN").ok().filter(|v| !v.is_empty());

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
            db_host,
            db_port,
            db_name,
            db_user,
            db_password,
            jwt_secret_key: resolve_project_path(&jwt_secret_raw, &project_dir),
            jwt_public_key: resolve_project_path(&jwt_public_raw, &project_dir),
            jwt_passphrase,
            app_secret,
            cors_allow_origin,
            port,
            uploads_dir,
            static_dir,
        }
    }

    pub fn database_url(&self) -> String {
        if let Some(ref url) = self.database_url_override {
            return url.clone();
        }
        format!(
            "postgresql://{}:{}@{}:{}/{}",
            self.db_user, self.db_password, self.db_host, self.db_port, self.db_name
        )
    }
}

/// Resolves legacy Symfony `%kernel.project_dir%` path placeholders.
pub fn resolve_project_path(raw: &str, project_dir: &std::path::Path) -> PathBuf {
    let base = project_dir.to_string_lossy();
    let replaced = raw.replace("%kernel.project_dir%", &base);
    PathBuf::from(replaced)
}

/// Parses the listening port from `FRANKENPHP_SERVER_NAME` (e.g. `:80`, `http://:80`, `localhost:8080`)
/// or `PORT`, defaulting to `8080`.
pub fn parse_port(frankenphp_server_name: Option<&str>, port_env: Option<&str>) -> u16 {
    if let Some(raw) = frankenphp_server_name {
        let trimmed = raw.trim();
        if let Some((_, port_str)) = trimmed.rsplit_once(':') {
            let digits: String = port_str
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(port) = digits.parse::<u16>() {
                return port;
            }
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

    #[test]
    fn parses_frankenphp_server_name_ports() {
        assert_eq!(parse_port(Some(":80"), None), 80);
        assert_eq!(parse_port(Some("http://:8080"), None), 8080);
        assert_eq!(parse_port(Some("localhost:3000"), None), 3000);
        assert_eq!(parse_port(None, Some("9000")), 9000);
        assert_eq!(parse_port(None, None), 8080);
    }

    #[test]
    fn resolves_kernel_project_dir_placeholder() {
        let dir = PathBuf::from("/app");
        let resolved = resolve_project_path("%kernel.project_dir%/config/jwt/private.pem", &dir);
        assert_eq!(resolved, PathBuf::from("/app/config/jwt/private.pem"));
    }
}
