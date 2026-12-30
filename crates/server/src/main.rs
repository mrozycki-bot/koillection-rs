use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use clap::Parser;
use koillection_server::auth::jwt::JwtManager;
use koillection_server::auth::oidc::OidcProvider;
use koillection_server::cli::clean_up::run_clean_up;
use koillection_server::cli::migrate_from_mysql::run_migrate_from_mysql;
use koillection_server::cli::refresh_cached_values::run_refresh_cached_values;
use koillection_server::cli::regenerate_logs::run_regenerate_logs;
use koillection_server::cli::regenerate_thumbnails::run_regenerate_thumbnails;
use koillection_server::cli::{Cli, Commands};
use koillection_server::config::AppConfig;
use koillection_server::db;
use koillection_server::routes;
use koillection_server::services::error_logger::{run_error_logger_worker, DatabaseErrorLayer};
use koillection_server::services::github_pages::credential_rotation::reencrypt_stored_credentials;
use koillection_server::services::github_pages::run_github_pages_worker;
use koillection_server::services::import_service::{
    fail_interrupted_imports, run_draft_cleanup_task, ImportDraftStore, ImportWorker,
};
use koillection_server::services::search_columns::fill_search_columns_once;
use koillection_server::state::AppState;
use tokio::sync::mpsc;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Commands::Serve);

    match command {
        Commands::Serve => run_serve().await,
        Commands::RefreshCachedValues => {
            init_cli_tracing();
            let config = AppConfig::from_env();
            let pool = db::connect_and_migrate(config.database_options()?).await?;
            let report = run_refresh_cached_values(&pool).await?;
            tracing::info!(
                users = report.users_refreshed,
                collections = report.collections_refreshed,
                wishlists = report.wishlists_refreshed,
                albums = report.albums_refreshed,
                "Refreshed cached values"
            );
            Ok(())
        }
        Commands::RegenerateThumbnails => {
            init_cli_tracing();
            let config = AppConfig::from_env();
            let pool = db::connect_and_migrate(config.database_options()?).await?;
            let report = run_regenerate_thumbnails(&pool, &config.uploads_dir).await?;
            tracing::info!(
                processed = report.processed,
                updated = report.updated,
                skipped_missing = report.skipped_missing,
                skipped_invalid = report.skipped_invalid,
                "Regenerated thumbnails"
            );
            Ok(())
        }
        Commands::RegenerateLogs => {
            init_cli_tracing();
            let config = AppConfig::from_env();
            let pool = db::connect_and_migrate(config.database_options()?).await?;
            let report = run_regenerate_logs(&pool).await?;
            tracing::info!(
                created_logs = report.created_logs,
                updated_delete_logs = report.updated_delete_logs,
                "Regenerated logs"
            );
            Ok(())
        }
        Commands::CleanUp { dry_run } => {
            init_cli_tracing();
            let config = AppConfig::from_env();
            let pool = db::connect_and_migrate(config.database_options()?).await?;
            let report = run_clean_up(&pool, &config.uploads_dir, dry_run).await?;
            tracing::info!(
                db_referenced = report.db_referenced_count,
                disk_scanned = report.disk_scanned_count,
                orphaned = report.orphaned_files.len(),
                deleted = report.deleted_count,
                dry_run,
                "Clean-up complete"
            );
            Ok(())
        }
        Commands::MigrateFromMysql {
            mysql_url,
            postgres_url,
        } => {
            init_cli_tracing();
            let report = run_migrate_from_mysql(&mysql_url, &postgres_url).await?;
            let total_rows: i64 = report.tables.iter().map(|t| t.rows).sum();
            tracing::info!(
                tables = report.tables.len(),
                total_rows,
                foreign_keys_recreated = report.foreign_keys_recreated,
                sequences_reset = report.sequences_reset,
                "MySQL to PostgreSQL migration completed successfully"
            );
            Ok(())
        }
    }
}

fn init_cli_tracing() {
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("koillection_server=info")),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
}

async fn run_serve() -> anyhow::Result<()> {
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
    config.check_app_secret()?;
    let security = Arc::new(config.request_security()?);
    let trusted_proxies = Arc::new(config.trusted_proxies()?);
    let oidc = match config.oidc_settings()? {
        Some(settings) => Some(Arc::new(OidcProvider::new(settings, &config.app_secret)?)),
        None => None,
    };
    if let Some(ref driver) = config.db_driver {
        if driver.contains("mysql") {
            tracing::warn!(
                db_driver = %driver,
                "koillection-rs uses PostgreSQL natively; ignoring legacy DB_DRIVER. \
                 Use `koillection-rs migrate-from-mysql <mysql-url> <postgres-url>` to migrate from MySQL."
            );
        }
    }

    tracing::info!(
        listen_addr = %config.listen_addr,
        port = config.port,
        uploads_dir = %config.uploads_dir.display(),
        static_dir = %config.static_dir.display(),
        upload_max_filesize = config.upload_max_filesize,
        "Starting koillection-server"
    );

    std::fs::create_dir_all(&config.uploads_dir).with_context(|| {
        format!(
            "Failed to create uploads directory {}",
            config.uploads_dir.display()
        )
    })?;

    let pool = match db::connect_and_migrate_checked(config.database_options()?).await? {
        db::DbConnectResult::Ready(pool) => pool,
        db::DbConnectResult::LegacyIncompatible(info) => {
            tracing::error!(
                detected_version = %info.detected_version,
                detected_migration = ?info.detected_migration,
                minimum_version = %info.minimum_version,
                minimum_migration = %info.minimum_migration,
                "{}",
                info.message
            );
            let app = routes::build_legacy_incompatible_router(&config.static_dir, &security, info);
            let addr = SocketAddr::new(config.listen_addr, config.port);
            let listener = tokio::net::TcpListener::bind(addr)
                .await
                .with_context(|| format!("Failed to bind to {addr}"))?;
            tracing::warn!(
                "Running in safe upgrade-required mode on http://{addr} (database was not modified)"
            );
            axum::serve(listener, app).await?;
            return Ok(());
        }
    };

    tokio::spawn(run_error_logger_worker(pool.clone(), error_rx));

    if let Err(err) = reencrypt_stored_credentials(
        &pool,
        &config.app_secret,
        config.app_secret_previous.as_deref(),
    )
    .await
    {
        tracing::warn!(error = %err, "Failed to re-encrypt stored GitHub credentials");
    }

    let jwt = JwtManager::load_or_generate(
        &config.jwt_secret_key,
        &config.jwt_public_key,
        &config.jwt_passphrase,
    )?;

    // Refresh cached values on startup (matching Legacy PHP docker/entrypoint.sh)
    match run_refresh_cached_values(&pool).await {
        Ok(report) => {
            tracing::info!(
                users = report.users_refreshed,
                collections = report.collections_refreshed,
                wishlists = report.wishlists_refreshed,
                albums = report.albums_refreshed,
                "Startup refresh-cached-values complete"
            );
        }
        Err(err) => {
            tracing::warn!(error = %err, "Startup refresh-cached-values failed");
        }
    }

    // Not awaited, because a large database can take a while
    tokio::spawn(fill_search_columns_once(pool.clone()));

    let import_drafts = Arc::new(ImportDraftStore::new());
    let (import_tx, import_rx) = mpsc::channel(64);
    let (github_pages_tx, github_pages_rx) = mpsc::channel(256);

    let shared_config = Arc::new(config.clone());

    match fail_interrupted_imports(&pool).await {
        Ok(0) => {}
        Ok(imports) => tracing::warn!(imports, "Marked interrupted imports as failed"),
        Err(err) => tracing::error!(error = %err, "Failed to mark interrupted imports as failed"),
    }
    let import_worker = ImportWorker {
        pool: pool.clone(),
        uploads_dir: config.uploads_dir.clone(),
        allowed_local_servers: config.allowed_local_servers.clone(),
        drafts: Arc::clone(&import_drafts),
        github_pages_tx: github_pages_tx.clone(),
    };
    tokio::spawn(import_worker.run(import_rx));
    tokio::spawn(run_draft_cleanup_task(
        Arc::clone(&import_drafts),
        config.uploads_dir.clone(),
    ));
    tokio::spawn(run_github_pages_worker(
        pool.clone(),
        Arc::clone(&shared_config),
        github_pages_rx,
    ));

    let state = AppState {
        pool,
        jwt: Arc::new(jwt),
        config: shared_config,
        security,
        trusted_proxies,
        login_limiter: Arc::default(),
        oidc,
        import_drafts,
        import_tx,
        github_pages_tx,
    };

    let app = routes::build_router(state);

    let addr = SocketAddr::new(config.listen_addr, config.port);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind to {addr}"))?;

    tracing::info!("Listening on http://{addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}
