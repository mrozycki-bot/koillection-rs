use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

use chrono::Utc;
use image::imageops::FilterType;
use image::ImageFormat;
use koillection_shared::{AdminConfigurationDto, PublicConfigDto};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::services::github_pages::git_server_rules::GitServerRules;
use crate::services::upload::{
    apply_exif_orientation, generate_random_stem, read_exif_orientation, resolve_upload_disk_path,
    safe_extension,
};

pub const CONFIG_APP_NAME: &str = "app-name";
pub const CONFIG_APP_LOGO: &str = "app-logo";
pub const CONFIG_THUMBNAILS_FORMAT: &str = "thumbnails-format";
pub const CONFIG_CUSTOM_LIGHT_THEME_CSS: &str = "custom-light-theme-css";
pub const CONFIG_CUSTOM_DARK_THEME_CSS: &str = "custom-dark-theme-css";
pub const CONFIG_ENABLE_METRICS: &str = "enable-metrics";
pub const CONFIG_ENABLE_SCRAPING: &str = "enable-scraping";
pub const CONFIG_ENABLE_IMPORT: &str = "enable-import";

/// JSON of a [`koillection_shared::GitExportServersDto`]. The PHP version does not know this key
/// and ignores it.
pub const CONFIG_GIT_EXPORT_SERVERS: &str = "git-export-servers";

pub const DEFAULT_APP_NAME: &str = "Koillection";

/// Logo icon sizes generated on upload (matching `ConfigurationEnum::APP_LOGO_SIZES`).
pub const APP_LOGO_SIZES: [u32; 11] = [16, 32, 48, 72, 96, 128, 144, 168, 192, 256, 512];

/// Default PWA icon sizes when no custom app logo is configured (`ManifestController::DEFAULT_ICON_SIZES`).
pub const DEFAULT_PWA_ICON_SIZES: [u32; 9] = [48, 72, 96, 144, 168, 192, 256, 512, 1024];

pub const ALLOWED_THUMBNAIL_FORMATS: [&str; 4] = ["jpeg", "png", "webp", "avif"];

/// Resolves whether a feature (such as scraping or import) is effectively enabled for a user.
/// Instance-level flags always override per-user toggles when turned off.
pub fn resolve_effective_feature(instance_enabled: bool, user_enabled: bool) -> bool {
    instance_enabled && user_enabled
}

/// Parses the JSON map stored in `koi_configuration` for `app-logo`.
pub fn parse_logo_paths(raw: Option<&str>) -> Option<BTreeMap<String, String>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(map) = serde_json::from_str::<BTreeMap<String, String>>(raw) {
        if !map.is_empty() {
            return Some(map);
        }
    }
    // Fallback if a plain path string was stored directly
    let mut map = BTreeMap::new();
    map.insert("original".to_string(), raw.to_string());
    Some(map)
}

/// Returns the primary display path for an app logo (preferring `"192"` or `"original"`).
pub fn primary_logo_path(paths: Option<&BTreeMap<String, String>>) -> Option<String> {
    let map = paths?;
    map.get("original")
        .or_else(|| map.get("192"))
        .or_else(|| map.values().next())
        .cloned()
}

/// Builds the PWA `/manifest.json` payload matching Legacy PHP `ManifestController`.
pub fn build_pwa_manifest(app_name: &str, logo_paths: Option<&BTreeMap<String, String>>) -> Value {
    let effective_name = if app_name.trim().is_empty() {
        DEFAULT_APP_NAME
    } else {
        app_name.trim()
    };

    let mut icons = Vec::new();
    if let Some(paths) = logo_paths {
        for size in APP_LOGO_SIZES {
            if size >= 48 {
                if let Some(path) = paths
                    .get(&size.to_string())
                    .or_else(|| paths.get("original"))
                {
                    let src = if path.starts_with('/') {
                        path.clone()
                    } else {
                        format!("/{path}")
                    };
                    icons.push(json!({
                        "src": src,
                        "sizes": format!("{size}x{size}"),
                        "type": mime_type_for_path(path),
                    }));
                }
            }
        }
    } else {
        for size in DEFAULT_PWA_ICON_SIZES {
            icons.push(json!({
                "src": format!("/icons/square/{size}.png"),
                "sizes": format!("{size}x{size}"),
                "type": "image/png",
            }));
        }
        icons.push(json!({
            "src": "/icons/maskable.png",
            "sizes": "1024x1024",
            "type": "image/png",
            "purpose": "maskable",
        }));
    }

    json!({
        "name": effective_name,
        "short_name": effective_name,
        "description": "A single place to manage all your collections",
        "start_url": "/",
        "icons": icons,
        "theme_color": "#009688",
        "background_color": "#009688",
        "display": "standalone",
    })
}

fn mime_type_for_path(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        _ => "image/png",
    }
}

pub async fn load_all_configuration(
    pool: &PgPool,
) -> Result<HashMap<String, Option<String>>, ApiError> {
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT label, value FROM koi_configuration")
            .fetch_all(pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(rows.into_iter().collect())
}

pub fn config_bool(map: &HashMap<String, Option<String>>, key: &str, default: bool) -> bool {
    match map.get(key).and_then(|v| v.as_deref()) {
        Some("1") => true,
        Some("0") => false,
        Some(_) => false,
        None => default,
    }
}

pub fn config_string(map: &HashMap<String, Option<String>>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(|v| v.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

pub fn build_public_config(map: &HashMap<String, Option<String>>) -> PublicConfigDto {
    let raw_app_name = config_string(map, CONFIG_APP_NAME);
    let app_name = raw_app_name
        .clone()
        .unwrap_or_else(|| DEFAULT_APP_NAME.to_string());
    let logo_paths = parse_logo_paths(map.get(CONFIG_APP_LOGO).and_then(|v| v.as_deref()));
    let app_logo = primary_logo_path(logo_paths.as_ref());

    PublicConfigDto {
        app_name,
        raw_app_name,
        app_logo,
        app_logo_paths: logo_paths,
        custom_light_theme_css: config_string(map, CONFIG_CUSTOM_LIGHT_THEME_CSS),
        custom_dark_theme_css: config_string(map, CONFIG_CUSTOM_DARK_THEME_CSS),
        enable_scraping: config_bool(map, CONFIG_ENABLE_SCRAPING, true),
        enable_import: config_bool(map, CONFIG_ENABLE_IMPORT, true),
        enable_metrics: config_bool(map, CONFIG_ENABLE_METRICS, false),
        legacy_db_incompatible: None,
    }
}

pub fn build_admin_config(map: &HashMap<String, Option<String>>) -> AdminConfigurationDto {
    let logo_paths = parse_logo_paths(map.get(CONFIG_APP_LOGO).and_then(|v| v.as_deref()));
    let app_logo = primary_logo_path(logo_paths.as_ref());

    AdminConfigurationDto {
        app_name: config_string(map, CONFIG_APP_NAME),
        app_logo,
        thumbnails_format: config_string(map, CONFIG_THUMBNAILS_FORMAT),
        custom_light_theme_css: config_string(map, CONFIG_CUSTOM_LIGHT_THEME_CSS),
        custom_dark_theme_css: config_string(map, CONFIG_CUSTOM_DARK_THEME_CSS),
        enable_metrics: config_bool(map, CONFIG_ENABLE_METRICS, false),
        enable_scraping: config_bool(map, CONFIG_ENABLE_SCRAPING, true),
        enable_import: config_bool(map, CONFIG_ENABLE_IMPORT, true),
        git_export_servers: GitServerRules::from_stored(
            map.get(CONFIG_GIT_EXPORT_SERVERS)
                .and_then(|v| v.as_deref()),
        )
        .to_dto(),
    }
}

pub async fn upsert_configuration(
    pool: &PgPool,
    label: &str,
    value: Option<&str>,
) -> Result<(), ApiError> {
    let now = Utc::now().naive_utc();
    let id = Uuid::now_v7().to_string();

    sqlx::query(
        "INSERT INTO koi_configuration (id, label, value, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4) \
         ON CONFLICT (label) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at",
    )
    .bind(&id)
    .bind(label)
    .bind(value)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(())
}

/// Uploads a custom app logo to `uploads/branding/{20-char}.{ext}` and generates PWA sizes,
/// returning the JSON-encoded map matching Legacy PHP `AppLogoHandler`.
pub fn save_app_logo_files(
    uploads_dir: &Path,
    bytes: &[u8],
    filename: Option<&str>,
    content_type: Option<&str>,
) -> Result<String, ApiError> {
    let orientation = read_exif_orientation(bytes);
    let decoded = image::load_from_memory(bytes)
        .map_err(|_| ApiError::unprocessable("Invalid or unsupported logo image file.", vec![]))?;
    let oriented = apply_exif_orientation(decoded, orientation);

    let ext = safe_extension(filename, content_type);
    let stem = generate_random_stem();
    let branding_dir = uploads_dir.join("branding");
    fs::create_dir_all(&branding_dir)
        .map_err(|err| ApiError::internal(format!("Failed to create branding dir: {err}")))?;

    let original_name = format!("{stem}.{ext}");
    let original_rel = format!("uploads/branding/{original_name}");
    fs::write(branding_dir.join(&original_name), bytes)
        .map_err(|err| ApiError::internal(format!("Failed to write app logo: {err}")))?;

    let mut paths = BTreeMap::new();
    paths.insert("original".to_string(), original_rel.clone());

    for size in APP_LOGO_SIZES {
        let resized = oriented.resize_to_fill(size, size, FilterType::Lanczos3);
        let mut buf = Cursor::new(Vec::new());
        if resized.write_to(&mut buf, ImageFormat::Png).is_ok() {
            let size_name = format!("{stem}_{size}.png");
            if fs::write(branding_dir.join(&size_name), buf.into_inner()).is_ok() {
                paths.insert(size.to_string(), format!("uploads/branding/{size_name}"));
            } else {
                paths.insert(size.to_string(), original_rel.clone());
            }
        } else {
            paths.insert(size.to_string(), original_rel.clone());
        }
    }

    serde_json::to_string(&paths)
        .map_err(|err| ApiError::internal(format!("Failed to serialize logo paths: {err}")))
}

/// Removes all branding logo files referenced by a stored `app-logo` JSON value.
pub fn remove_app_logo_files(uploads_dir: &Path, raw_value: Option<&str>) {
    let Some(paths) = parse_logo_paths(raw_value) else {
        return;
    };
    let unique: HashSet<&String> = paths.values().collect();
    for rel in unique {
        let disk_path = resolve_upload_disk_path(uploads_dir, rel);
        let _ = fs::remove_file(disk_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_effective_feature_toggles_with_instance_override() {
        assert!(resolve_effective_feature(true, true));
        assert!(!resolve_effective_feature(true, false));
        assert!(!resolve_effective_feature(false, true));
        assert!(!resolve_effective_feature(false, false));
    }

    #[test]
    fn builds_default_pwa_manifest_when_no_logo_configured() {
        let manifest = build_pwa_manifest("", None);
        assert_eq!(manifest["name"], "Koillection");
        assert_eq!(manifest["short_name"], "Koillection");
        assert_eq!(manifest["start_url"], "/");
        assert_eq!(manifest["display"], "standalone");
        let icons = manifest["icons"].as_array().expect("icons array");
        assert_eq!(icons.len(), DEFAULT_PWA_ICON_SIZES.len() + 1);
        assert_eq!(icons[0]["sizes"], "48x48");
        assert_eq!(icons.last().unwrap()["purpose"], "maskable");
    }

    #[test]
    fn builds_custom_pwa_manifest_with_custom_app_name_and_logo_sizes() {
        let mut logo_paths = BTreeMap::new();
        logo_paths.insert(
            "original".to_string(),
            "uploads/branding/abc123.png".to_string(),
        );
        for size in APP_LOGO_SIZES {
            logo_paths.insert(
                size.to_string(),
                format!("uploads/branding/abc123_{size}.png"),
            );
        }

        let manifest = build_pwa_manifest("MyKoi", Some(&logo_paths));
        assert_eq!(manifest["name"], "MyKoi");
        assert_eq!(manifest["short_name"], "MyKoi");
        let icons = manifest["icons"].as_array().expect("icons array");
        // Sizes >= 48 out of APP_LOGO_SIZES (16 and 32 excluded -> 9 icons)
        assert_eq!(icons.len(), 9);
        assert_eq!(icons[0]["src"], "/uploads/branding/abc123_48.png");
        assert_eq!(icons[0]["sizes"], "48x48");
        assert_eq!(icons[0]["type"], "image/png");
        assert_eq!(icons[8]["src"], "/uploads/branding/abc123_512.png");
        assert_eq!(icons[8]["sizes"], "512x512");
    }
}
