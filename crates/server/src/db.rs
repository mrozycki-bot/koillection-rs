use anyhow::Context;
use koillection_shared::LegacyDbIncompatibleDto;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

/// Minimum legacy Koillection Doctrine migration timestamp supported for direct upgrade (Koillection 1.7.0).
pub const MINIMUM_LEGACY_MIGRATION_TS: u64 = 20250824174425;
pub const MINIMUM_LEGACY_MIGRATION_LABEL: &str = "Version20250824174425";
pub const MINIMUM_LEGACY_VERSION: &str = "1.7.0";

/// Result of connecting to PostgreSQL and checking legacy Koillection schema compatibility.
pub enum DbConnectResult {
    /// Database is ready and all SQLx migrations have been applied.
    Ready(PgPool),
    /// An existing legacy Koillection database older than 1.7.0 was detected; no migrations were run.
    LegacyIncompatible(LegacyDbIncompatibleDto),
}

/// Connects to PostgreSQL, verifies legacy Koillection schema compatibility, and runs SQLx migrations.
///
/// If an existing pre-1.7.0 legacy Koillection database is detected, returns
/// `DbConnectResult::LegacyIncompatible` without running any migrations so the database is untouched.
pub async fn connect_and_migrate_checked(
    options: PgConnectOptions,
) -> anyhow::Result<DbConnectResult> {
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .connect_with(options)
        .await
        .context("Failed to connect to PostgreSQL")?;

    if let Some(info) = check_legacy_db_compatibility(&pool).await? {
        return Ok(DbConnectResult::LegacyIncompatible(info));
    }

    sqlx::migrate!("../../migrations")
        .run(&pool)
        .await
        .context("Failed to run PostgreSQL migrations")?;

    Ok(DbConnectResult::Ready(pool))
}

/// Connects to PostgreSQL and runs migrations, failing with an error if a pre-1.7.0 legacy DB is detected.
pub async fn connect_and_migrate(options: PgConnectOptions) -> anyhow::Result<PgPool> {
    match connect_and_migrate_checked(options).await? {
        DbConnectResult::Ready(pool) => Ok(pool),
        DbConnectResult::LegacyIncompatible(info) => anyhow::bail!("{}", info.message),
    }
}

/// Checks whether the connected database is an existing legacy Koillection database that has not yet
/// been migrated by `koillection-rs` and is older than Koillection 1.7.0 (`Version20250824174425`).
async fn check_legacy_db_compatibility(
    pool: &PgPool,
) -> anyhow::Result<Option<LegacyDbIncompatibleDto>> {
    let is_unmigrated_legacy: bool = sqlx::query_scalar(
        "SELECT (
            to_regclass('public.doctrine_migration_version') IS NOT NULL
            AND to_regclass('public._sqlx_migrations') IS NULL
            AND to_regclass('public.koi_user') IS NOT NULL
        )",
    )
    .fetch_one(pool)
    .await
    .context("Failed to inspect legacy Koillection migration state")?;

    if !is_unmigrated_legacy {
        return Ok(None);
    }

    let max_version: Option<String> =
        sqlx::query_scalar("SELECT MAX(version) FROM doctrine_migration_version")
            .fetch_one(pool)
            .await
            .context("Failed to read doctrine_migration_version table")?;

    Ok(check_legacy_migration_version(max_version.as_deref()))
}

/// Extracts the 14-digit Doctrine migration timestamp from a version string such as
/// `App\Migrations\Postgresql\Version20250824174425`, `DoctrineMigrations\Version20250824174425`,
/// or `Version20250824174425`.
pub fn parse_doctrine_migration_timestamp(version: &str) -> Option<u64> {
    let trimmed = version.trim();
    let class_name = trimmed.rsplit('\\').next()?;
    let digits = class_name.strip_prefix("Version")?;
    if digits.len() != 14 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()
}

/// Maps a Doctrine migration timestamp to the corresponding legacy Koillection release range.
pub fn map_migration_to_koillection_version(ts: u64) -> &'static str {
    if ts >= 20261115191923 {
        "1.9.0+"
    } else if ts >= 20260514195923 {
        "1.8.1–1.8.6"
    } else if ts >= MINIMUM_LEGACY_MIGRATION_TS {
        "1.7.0–1.8.0"
    } else if ts >= 20250722213515 {
        "1.6.16–1.6.18"
    } else if ts >= 20250203210811 {
        "1.6.8–1.6.15"
    } else if ts >= 20250201200906 {
        "1.6.7"
    } else if ts >= 20250120213359 {
        "1.6.3–1.6.6"
    } else if ts >= 20241227132820 {
        "1.6.0–1.6.2"
    } else if ts >= 20241029150732 {
        "1.5.14–1.5.15"
    } else if ts >= 20240105141323 {
        "1.5.x"
    } else {
        "< 1.5"
    }
}

/// Evaluates the highest recorded Doctrine migration version and returns incompatibility details
/// when the database is older than Koillection 1.7.0 (`Version20250824174425`).
pub fn check_legacy_migration_version(
    max_version: Option<&str>,
) -> Option<LegacyDbIncompatibleDto> {
    let build_dto = |detected_version: String, detected_migration: Option<String>| {
        let migration_suffix = detected_migration
            .as_deref()
            .map(|m| format!(" (migration {m})"))
            .unwrap_or_default();
        let message = format!(
            "Detected legacy Koillection database version {detected_version}{migration_suffix}, \
             which is older than the minimum supported version {MINIMUM_LEGACY_VERSION} \
             ({MINIMUM_LEGACY_MIGRATION_LABEL}). Please upgrade your existing Koillection \
             installation to {MINIMUM_LEGACY_VERSION}+ (or latest) and let it run its database \
             migrations before switching to koillection-rs. Your database was not modified."
        );
        LegacyDbIncompatibleDto {
            detected_version,
            detected_migration,
            minimum_version: MINIMUM_LEGACY_VERSION.to_string(),
            minimum_migration: MINIMUM_LEGACY_MIGRATION_LABEL.to_string(),
            message,
        }
    };

    match max_version.map(str::trim).filter(|s| !s.is_empty()) {
        None => Some(build_dto(
            "< 1.5 (no recorded migrations)".to_string(),
            None,
        )),
        Some(ver) => match parse_doctrine_migration_timestamp(ver) {
            Some(ts) if ts >= MINIMUM_LEGACY_MIGRATION_TS => None,
            Some(ts) => Some(build_dto(
                map_migration_to_koillection_version(ts).to_string(),
                Some(ver.to_string()),
            )),
            None => Some(build_dto("unknown".to_string(), Some(ver.to_string()))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_doctrine_migration_timestamp_handles_fqcn_and_bare_versions() {
        assert_eq!(
            parse_doctrine_migration_timestamp(r"App\Migrations\Postgresql\Version20250824174425"),
            Some(20250824174425)
        );
        assert_eq!(
            parse_doctrine_migration_timestamp(r"DoctrineMigrations\Version20250722213515"),
            Some(20250722213515)
        );
        assert_eq!(
            parse_doctrine_migration_timestamp("Version20241227132820"),
            Some(20241227132820)
        );
        assert_eq!(
            parse_doctrine_migration_timestamp("  Version20261115191923  "),
            Some(20261115191923)
        );
    }

    #[test]
    fn parse_doctrine_migration_timestamp_rejects_malformed_values() {
        assert_eq!(parse_doctrine_migration_timestamp(""), None);
        assert_eq!(parse_doctrine_migration_timestamp("20250824174425"), None);
        assert_eq!(parse_doctrine_migration_timestamp("Version2025"), None);
        assert_eq!(
            parse_doctrine_migration_timestamp("Version2025082417442599"),
            None
        );
        assert_eq!(
            parse_doctrine_migration_timestamp("Version2025082417442a"),
            None
        );
    }

    #[test]
    fn map_migration_to_koillection_version_covers_release_ranges() {
        assert_eq!(
            map_migration_to_koillection_version(20261118220628),
            "1.9.0+"
        );
        assert_eq!(
            map_migration_to_koillection_version(20260514195923),
            "1.8.1–1.8.6"
        );
        assert_eq!(
            map_migration_to_koillection_version(20250824174425),
            "1.7.0–1.8.0"
        );
        assert_eq!(
            map_migration_to_koillection_version(20250722213515),
            "1.6.16–1.6.18"
        );
        assert_eq!(
            map_migration_to_koillection_version(20250203210811),
            "1.6.8–1.6.15"
        );
        assert_eq!(
            map_migration_to_koillection_version(20250201200906),
            "1.6.7"
        );
        assert_eq!(
            map_migration_to_koillection_version(20250120213359),
            "1.6.3–1.6.6"
        );
        assert_eq!(
            map_migration_to_koillection_version(20241227132820),
            "1.6.0–1.6.2"
        );
        assert_eq!(
            map_migration_to_koillection_version(20241029150732),
            "1.5.14–1.5.15"
        );
        assert_eq!(
            map_migration_to_koillection_version(20240105141323),
            "1.5.x"
        );
        assert_eq!(
            map_migration_to_koillection_version(20231201000000),
            "< 1.5"
        );
    }

    #[test]
    fn check_legacy_migration_version_accepts_1_7_0_and_newer() {
        assert!(check_legacy_migration_version(Some(
            r"App\Migrations\Postgresql\Version20250824174425"
        ))
        .is_none());
        assert!(check_legacy_migration_version(Some(
            r"App\Migrations\Postgresql\Version20261118220628"
        ))
        .is_none());
    }

    #[test]
    fn check_legacy_migration_version_rejects_pre_1_7_0_and_empty() {
        let dto = check_legacy_migration_version(Some(
            r"App\Migrations\Postgresql\Version20250722213515",
        ))
        .expect("1.6.16–1.6.18 should be flagged as incompatible");
        assert_eq!(dto.detected_version, "1.6.16–1.6.18");
        assert_eq!(
            dto.detected_migration.as_deref(),
            Some(r"App\Migrations\Postgresql\Version20250722213515")
        );
        assert_eq!(dto.minimum_version, "1.7.0");
        assert_eq!(dto.minimum_migration, "Version20250824174425");
        assert!(dto.message.contains("1.7.0"));

        let empty_dto = check_legacy_migration_version(None)
            .expect("empty migration table should be flagged as incompatible");
        assert_eq!(empty_dto.detected_version, "< 1.5 (no recorded migrations)");
        assert!(empty_dto.detected_migration.is_none());

        let unknown_dto = check_legacy_migration_version(Some("corrupted_version"))
            .expect("malformed migration string should be flagged as incompatible");
        assert_eq!(unknown_dto.detected_version, "unknown");
        assert_eq!(
            unknown_dto.detected_migration.as_deref(),
            Some("corrupted_version")
        );
    }
}
