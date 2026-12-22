/// Per-user metrics breakdown used to render Prometheus counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMetricsRow {
    pub username: String,
    pub collections: i64,
    pub items: i64,
    pub data: i64,
    pub tags: i64,
    pub tag_categories: i64,
    pub wishlists: i64,
    pub wishes: i64,
    pub albums: i64,
    pub photos: i64,
    pub templates: i64,
    pub scrapers: i64,
    pub used_disk_space_bytes: u64,
    pub available_disk_space_bytes: i64,
}

/// Complete metrics snapshot matching Legacy PHP `MetricsController`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricsSnapshot {
    pub users_count: i64,
    pub collections_count: i64,
    pub items_count: i64,
    pub data_count: i64,
    pub tags_count: i64,
    pub tag_categories_count: i64,
    pub wishlists_count: i64,
    pub wishes_count: i64,
    pub albums_count: i64,
    pub photos_count: i64,
    pub templates_count: i64,
    pub scrapers_count: i64,
    pub total_used_disk_space_bytes: u64,
    pub per_user: Vec<UserMetricsRow>,
}

/// Returns `true` iff metrics are enabled (`enable-metrics == "1"`).
pub fn is_metrics_enabled(config_value: Option<&str>) -> bool {
    config_value == Some("1")
}

/// Formats a `MetricsSnapshot` into Prometheus text exposition format matching
/// `MetricsController.php` verbatim (no `koillection_` prefix, `_total` suffix on all counters).
pub fn format_prometheus_metrics(snapshot: &MetricsSnapshot) -> String {
    let mut lines: Vec<String> = Vec::new();

    add_counter(
        &mut lines,
        "user",
        &[(None, snapshot.users_count.to_string())],
        "number of registered users",
        None,
    );

    let mut collection_vals = vec![(None, snapshot.collections_count.to_string())];
    let mut item_vals = vec![(None, snapshot.items_count.to_string())];
    let mut datum_vals = vec![(None, snapshot.data_count.to_string())];
    let mut tag_vals = vec![(None, snapshot.tags_count.to_string())];
    let mut tag_cat_vals = vec![(None, snapshot.tag_categories_count.to_string())];
    let mut wishlist_vals = vec![(None, snapshot.wishlists_count.to_string())];
    let mut wish_vals = vec![(None, snapshot.wishes_count.to_string())];
    let mut album_vals = vec![(None, snapshot.albums_count.to_string())];
    let mut photo_vals = vec![(None, snapshot.photos_count.to_string())];
    let mut template_vals = vec![(None, snapshot.templates_count.to_string())];
    let mut scraper_vals = vec![(None, snapshot.scrapers_count.to_string())];
    let mut disk_used_vals = vec![(None, snapshot.total_used_disk_space_bytes.to_string())];
    let mut disk_available_vals: Vec<(Option<String>, String)> = Vec::new();

    for user in &snapshot.per_user {
        let escaped = escape_label_value(&user.username);
        let label = Some(format!("{{user=\"{escaped}\"}}"));
        collection_vals.push((label.clone(), user.collections.to_string()));
        item_vals.push((label.clone(), user.items.to_string()));
        datum_vals.push((label.clone(), user.data.to_string()));
        tag_vals.push((label.clone(), user.tags.to_string()));
        tag_cat_vals.push((label.clone(), user.tag_categories.to_string()));
        wishlist_vals.push((label.clone(), user.wishlists.to_string()));
        wish_vals.push((label.clone(), user.wishes.to_string()));
        album_vals.push((label.clone(), user.albums.to_string()));
        photo_vals.push((label.clone(), user.photos.to_string()));
        template_vals.push((label.clone(), user.templates.to_string()));
        scraper_vals.push((label.clone(), user.scrapers.to_string()));
        disk_used_vals.push((label.clone(), user.used_disk_space_bytes.to_string()));
        disk_available_vals.push((label, user.available_disk_space_bytes.to_string()));
    }

    add_counter(
        &mut lines,
        "collection",
        &collection_vals,
        "number of created collections",
        None,
    );
    add_counter(
        &mut lines,
        "item",
        &item_vals,
        "number of created items",
        None,
    );
    add_counter(
        &mut lines,
        "datum",
        &datum_vals,
        "number of created data",
        None,
    );
    add_counter(&mut lines, "tag", &tag_vals, "number of created tags", None);
    add_counter(
        &mut lines,
        "tag_category",
        &tag_cat_vals,
        "number of created tag categories",
        None,
    );
    add_counter(
        &mut lines,
        "wishlist",
        &wishlist_vals,
        "number of created wishlists",
        None,
    );
    add_counter(
        &mut lines,
        "wish",
        &wish_vals,
        "number of created wishes",
        None,
    );
    add_counter(
        &mut lines,
        "album",
        &album_vals,
        "number of created albums",
        None,
    );
    add_counter(
        &mut lines,
        "photo",
        &photo_vals,
        "number of created photos",
        None,
    );
    add_counter(
        &mut lines,
        "template",
        &template_vals,
        "number of created templates",
        None,
    );
    add_counter(
        &mut lines,
        "scraper",
        &scraper_vals,
        "number of created scrapers",
        None,
    );
    add_counter(
        &mut lines,
        "used_disk_space_bytes",
        &disk_used_vals,
        "used disk space by uploads (images, videos, files)",
        Some("bytes"),
    );
    add_counter(
        &mut lines,
        "available_disk_space_bytes",
        &disk_available_vals,
        "available disk space for uploads (images, videos, files)",
        Some("bytes"),
    );

    lines.join("\n")
}

fn add_counter(
    lines: &mut Vec<String>,
    name: &str,
    values: &[(Option<String>, String)],
    help: &str,
    unit: Option<&str>,
) {
    lines.push(format!("# HELP {name} {help}"));
    if let Some(unit) = unit {
        lines.push(format!("# UNIT {name} {unit}"));
    }
    lines.push(format!("# TYPE {name} counter"));
    for (label, value) in values {
        match label {
            Some(lbl) => lines.push(format!("{name}_total{lbl} {value}")),
            None => lines.push(format!("{name}_total {value}")),
        }
    }
}

fn escape_label_value(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_enabled_check_requires_exact_one() {
        assert!(!is_metrics_enabled(None));
        assert!(!is_metrics_enabled(Some("")));
        assert!(!is_metrics_enabled(Some("0")));
        assert!(!is_metrics_enabled(Some("true")));
        assert!(is_metrics_enabled(Some("1")));
    }

    #[test]
    fn formats_prometheus_metrics_matching_legacy_php() {
        let snapshot = MetricsSnapshot {
            users_count: 1,
            collections_count: 2,
            items_count: 5,
            data_count: 3,
            tags_count: 4,
            tag_categories_count: 1,
            wishlists_count: 1,
            wishes_count: 2,
            albums_count: 1,
            photos_count: 3,
            templates_count: 1,
            scrapers_count: 1,
            total_used_disk_space_bytes: 12345,
            per_user: vec![UserMetricsRow {
                username: "alice".to_string(),
                collections: 2,
                items: 5,
                data: 3,
                tags: 4,
                tag_categories: 1,
                wishlists: 1,
                wishes: 2,
                albums: 1,
                photos: 3,
                templates: 1,
                scrapers: 1,
                used_disk_space_bytes: 12345,
                available_disk_space_bytes: 536_870_912,
            }],
        };

        let text = format_prometheus_metrics(&snapshot);
        assert!(!text.contains("koillection_"));
        assert!(text
            .contains("# HELP user number of registered users\n# TYPE user counter\nuser_total 1"));
        assert!(text.contains("collection_total 2\ncollection_total{user=\"alice\"} 2"));
        assert!(text.contains("# UNIT used_disk_space_bytes bytes\n# TYPE used_disk_space_bytes counter\nused_disk_space_bytes_total 12345\nused_disk_space_bytes_total{user=\"alice\"} 12345"));
        assert!(text.contains("# UNIT available_disk_space_bytes bytes\n# TYPE available_disk_space_bytes counter\navailable_disk_space_bytes_total{user=\"alice\"} 536870912"));
    }
}
