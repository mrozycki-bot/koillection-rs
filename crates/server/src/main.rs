use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use koillection_server::auth::jwt::JwtManager;
use koillection_server::config::AppConfig;
use koillection_server::db;
use koillection_server::routes;
use koillection_server::services::error_logger::{run_error_logger_worker, DatabaseErrorLayer};
use koillection_server::services::import_service::{
    run_draft_cleanup_task, run_import_worker, ImportDraftStore,
};
use koillection_server::services::latest_release::LatestReleaseChecker;
use koillection_server::state::AppState;
use tokio::sync::mpsc;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (error_tx, error_rx) = mpsc::channel(256);

    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("koillection_server=info,tower_http=info")),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(DatabaseErrorLayer::new(error_tx))
        .init();

    let config = AppConfig::from_env();
    tracing::info!(
        port = config.port,
        uploads_dir = %config.uploads_dir.display(),
        static_dir = %config.static_dir.display(),
        "Starting koillection-server"
    );

    std::fs::create_dir_all(&config.uploads_dir).with_context(|| {
        format!(
            "Failed to create uploads directory {}",
            config.uploads_dir.display()
        )
    })?;

    let pool = db::connect_and_migrate(&config.database_url()).await?;

    tokio::spawn(run_error_logger_worker(pool.clone(), error_rx));

    let jwt = JwtManager::load_or_generate(
        &config.jwt_secret_key,
        &config.jwt_public_key,
        &config.jwt_passphrase,
    )?;

    let import_drafts = Arc::new(ImportDraftStore::new());
    let (import_tx, import_rx) = mpsc::channel(64);
    let release_checker = Arc::new(LatestReleaseChecker::new(
        env!("CARGO_PKG_VERSION").to_string(),
    ));

    tokio::spawn(run_import_worker(
        pool.clone(),
        config.uploads_dir.clone(),
        import_rx,
    ));
    tokio::spawn(run_draft_cleanup_task(
        Arc::clone(&import_drafts),
        config.uploads_dir.clone(),
    ));

    let state = AppState {
        pool,
        jwt: Arc::new(jwt),
        config: Arc::new(config.clone()),
        import_drafts,
        import_tx,
        release_checker,
    };

    let app = routes::build_router(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind to {addr}"))?;

    tracing::info!("Listening on http://{addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
