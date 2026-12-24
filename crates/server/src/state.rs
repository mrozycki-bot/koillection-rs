use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::api::client_address::TrustedProxies;
use crate::api::request_security::RequestSecurity;
use crate::auth::jwt::JwtManager;
use crate::auth::login_limit::LoginLimiter;
use crate::config::AppConfig;
use crate::services::github_pages::GitHubPagesJobMessage;
use crate::services::import_service::{ImportDraftStore, ImportJobMessage};
use crate::services::latest_release::LatestReleaseChecker;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt: Arc<JwtManager>,
    pub config: Arc<AppConfig>,
    pub security: Arc<RequestSecurity>,
    pub trusted_proxies: Arc<TrustedProxies>,
    pub login_limiter: Arc<LoginLimiter>,
    pub import_drafts: Arc<ImportDraftStore>,
    pub import_tx: mpsc::Sender<ImportJobMessage>,
    pub github_pages_tx: mpsc::Sender<GitHubPagesJobMessage>,
    pub release_checker: Arc<LatestReleaseChecker>,
}
