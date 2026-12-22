pub mod clean_up;
pub mod migrate_from_mysql;
pub mod refresh_cached_values;
pub mod regenerate_logs;
pub mod regenerate_thumbnails;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "koillection-rs",
    version,
    about = "Koillection Rust server and maintenance CLI"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand, PartialEq, Eq)]
pub enum Commands {
    /// Run migrations, refresh cached values, and start the HTTP server + background workers (default)
    Serve,
    /// Recompute cached_values JSON for all users' collections, albums, and wishlists
    RefreshCachedValues,
    /// Regenerate _small (300px) and _large (600px) thumbnails in the configured thumbnails-format
    RegenerateThumbnails,
    /// Rebuild missing create koi_log entries with App\Entity\* object_class and update delete flags
    RegenerateLogs,
    /// Remove orphaned files in uploads/ not referenced in the database
    CleanUp {
        /// Report orphaned files without deleting them
        #[arg(long)]
        dry_run: bool,
    },
    /// Migrate all Koillection data from a MySQL/MariaDB database into PostgreSQL
    MigrateFromMysql {
        /// Source MySQL/MariaDB connection URL (e.g. mysql://user:pass@host:3306/koillection)
        mysql_url: String,
        /// Target PostgreSQL connection URL (e.g. postgresql://user:pass@host:5432/koillection)
        postgres_url: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_all_subcommands() {
        let default_cli = Cli::try_parse_from(["koillection-rs"]).unwrap();
        assert_eq!(default_cli.command, None);

        let serve_cli = Cli::try_parse_from(["koillection-rs", "serve"]).unwrap();
        assert_eq!(serve_cli.command, Some(Commands::Serve));

        let refresh_cli = Cli::try_parse_from(["koillection-rs", "refresh-cached-values"]).unwrap();
        assert_eq!(refresh_cli.command, Some(Commands::RefreshCachedValues));

        let thumbs_cli = Cli::try_parse_from(["koillection-rs", "regenerate-thumbnails"]).unwrap();
        assert_eq!(thumbs_cli.command, Some(Commands::RegenerateThumbnails));

        let logs_cli = Cli::try_parse_from(["koillection-rs", "regenerate-logs"]).unwrap();
        assert_eq!(logs_cli.command, Some(Commands::RegenerateLogs));

        let cleanup_cli = Cli::try_parse_from(["koillection-rs", "clean-up"]).unwrap();
        assert_eq!(
            cleanup_cli.command,
            Some(Commands::CleanUp { dry_run: false })
        );

        let cleanup_dry = Cli::try_parse_from(["koillection-rs", "clean-up", "--dry-run"]).unwrap();
        assert_eq!(
            cleanup_dry.command,
            Some(Commands::CleanUp { dry_run: true })
        );

        let migrate_cli = Cli::try_parse_from([
            "koillection-rs",
            "migrate-from-mysql",
            "mysql://root:pass@localhost:3306/koi",
            "postgresql://postgres:pass@localhost:5432/koi",
        ])
        .unwrap();
        assert_eq!(
            migrate_cli.command,
            Some(Commands::MigrateFromMysql {
                mysql_url: "mysql://root:pass@localhost:3306/koi".to_string(),
                postgres_url: "postgresql://postgres:pass@localhost:5432/koi".to_string(),
            })
        );
    }

    #[test]
    fn rejects_migrate_from_mysql_missing_args() {
        assert!(Cli::try_parse_from(["koillection-rs", "migrate-from-mysql"]).is_err());
        assert!(Cli::try_parse_from([
            "koillection-rs",
            "migrate-from-mysql",
            "mysql://root:pass@localhost:3306/koi",
        ])
        .is_err());
    }
}
