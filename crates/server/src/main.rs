use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use koillection_server::auth::jwt::JwtManager;
use koillection_server::config::AppConfig;
use koillection_server::db;
use koillection_server::routes;
use koillection_server::state::AppState;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("koillection_server=info,tower_http=info")),
        )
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

    let jwt = JwtManager::load_or_generate(
        &config.jwt_secret_key,
        &config.jwt_public_key,
        &config.jwt_passphrase,
    )?;

    let state = AppState {
        pool,
        jwt: Arc::new(jwt),
        config: Arc::new(config.clone()),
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
