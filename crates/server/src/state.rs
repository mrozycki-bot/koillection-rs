use std::sync::Arc;

use sqlx::PgPool;

use crate::auth::jwt::JwtManager;
use crate::config::AppConfig;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt: Arc<JwtManager>,
    pub config: Arc<AppConfig>,
}
