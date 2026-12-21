use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::auth::jwt::JwtManager;
use crate::config::AppConfig;
use crate::services::import_service::{ImportDraftStore, ImportJobMessage};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt: Arc<JwtManager>,
    pub config: Arc<AppConfig>,
    pub import_drafts: Arc<ImportDraftStore>,
    pub import_tx: mpsc::Sender<ImportJobMessage>,
}
