use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDateTime, Timelike};
use koillection_shared::{
    CalendarDayDto, CalendarYearDto, ChartBucketDto, CollectionTreeNodeDto, FeaturesDto,
    ItemEvolutionPointDto, StatisticsCountersDto, StatisticsDto,
};
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::models::user::UserRow;
use crate::services::logging::CLASS_ITEM;
use crate::services::timezone::{timezone_or_utc, utc_to_local};

const WEEK_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Computes the full Statistics dashboard payload for an owner, optionally filtered
/// by `final_visibility` / `visibility` for shared views.
/// Dates are grouped in the timezone of the owner, also when somebody else looks at them.
pub async fn compute_statistics(
    pool: &PgPool,
    owner: &UserRow,
    visibilities: Option<&[String]>,
) -> Result<StatisticsDto, ApiError> {
    let owner_id = owner.id.trim();
    let counters = fetch_counters(pool, owner_id, owner.features(), visibilities).await?;
    let mut item_dates = fetch_item_creation_dates(pool, owner_id, visibilities).await?;
    let collection_rows = fetch_collection_tree_rows(pool, owner_id, visibilities).await?;
    let mut log_events = fetch_item_log_events(pool, owner_id, visibilities).await?;

    let timezone = timezone_or_utc(&owner.timezone);
    for date in item_dates
        .iter_mut()
        .chain(log_events.iter_mut().map(|(date, _)| date))
    {
        *date = utc_to_local(*date, timezone);
    }

    Ok(StatisticsDto {
        counters,
        calendar: build_calendar(&item_dates),
        tree: build_collection_tree(&collection_rows),
        hours_chart: build_activity_by_hour(&item_dates),
        week_days_chart: build_activity_by_week_day(&item_dates),
        month_days_chart: build_activity_by_month_day(&item_dates),
        months_chart: build_activity_by_month(&item_dates),
        items_evolution: build_item_evolution(&log_events),
    })
}

async fn fetch_counters(
    pool: &PgPool,
    owner_id: &str,
    features: FeaturesDto,
    visibilities: Option<&[String]>,
) -> Result<StatisticsCountersDto, ApiError> {
    let row: (i64, i64, i64, i64, i64, i64, i64, i64) = if let Some(vis) = visibilities {
        sqlx::query_as(
            "SELECT \
                (SELECT COUNT(*) FROM koi_collection WHERE owner_id = $1 AND final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_item WHERE owner_id = $1 AND final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_tag WHERE owner_id = $1 AND visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_datum d INNER JOIN koi_item i ON i.id = d.item_id \
                 WHERE i.owner_id = $1 AND d.type = 'sign' AND d.final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_wishlist WHERE owner_id = $1 AND final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_wish WHERE owner_id = $1 AND final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_album WHERE owner_id = $1 AND final_visibility = ANY($2)), \
                (SELECT COUNT(*) FROM koi_photo WHERE owner_id = $1 AND final_visibility = ANY($2))",
        )
        .bind(owner_id)
        .bind(vis)
        .fetch_one(pool)
        .await
    } else {
        sqlx::query_as(
            "SELECT \
                (SELECT COUNT(*) FROM koi_collection WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_item WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_tag WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_datum d INNER JOIN koi_item i ON i.id = d.item_id \
                 WHERE i.owner_id = $1 AND d.type = 'sign'), \
                (SELECT COUNT(*) FROM koi_wishlist WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_wish WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_album WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_photo WHERE owner_id = $1)",
        )
        .bind(owner_id)
        .fetch_one(pool)
        .await
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(StatisticsCountersDto {
        collections: row.0,
        items: row.1,
        tags: features.tags.then_some(row.2),
        signs: features.signs.then_some(row.3),
        wishlists: features.wishlists.then_some(row.4),
        wishes: features.wishlists.then_some(row.5),
        albums: features.albums.then_some(row.6),
        photos: features.albums.then_some(row.7),
    })
}

async fn fetch_item_creation_dates(
    pool: &PgPool,
    owner_id: &str,
    visibilities: Option<&[String]>,
) -> Result<Vec<NaiveDateTime>, ApiError> {
    let rows: Vec<(NaiveDateTime,)> = if let Some(vis) = visibilities {
        sqlx::query_as(
            "SELECT created_at FROM koi_item \
             WHERE owner_id = $1 AND final_visibility = ANY($2) \
             ORDER BY created_at ASC",
        )
        .bind(owner_id)
        .bind(vis)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as(
            "SELECT created_at FROM koi_item \
             WHERE owner_id = $1 \
             ORDER BY created_at ASC",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(rows.into_iter().map(|(dt,)| dt).collect())
}

async fn fetch_collection_tree_rows(
    pool: &PgPool,
    owner_id: &str,
    visibilities: Option<&[String]>,
) -> Result<Vec<(String, Option<String>, String)>, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = if let Some(vis) = visibilities {
        sqlx::query_as(
            "SELECT id, parent_id, title FROM koi_collection \
             WHERE owner_id = $1 AND final_visibility = ANY($2) \
             ORDER BY title COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .bind(vis)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as(
            "SELECT id, parent_id, title FROM koi_collection \
             WHERE owner_id = $1 \
             ORDER BY title COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(rows)
}

async fn fetch_item_log_events(
    pool: &PgPool,
    owner_id: &str,
    visibilities: Option<&[String]>,
) -> Result<Vec<(NaiveDateTime, String)>, ApiError> {
    let rows: Vec<(NaiveDateTime, String)> = if let Some(vis) = visibilities {
        sqlx::query_as(
            "SELECT l.logged_at, l.type FROM koi_log l \
             INNER JOIN koi_item i ON i.id = l.object_id AND i.final_visibility = ANY($3) \
             WHERE l.owner_id = $1 AND l.object_class = $2 AND l.type IN ('create', 'delete') \
             ORDER BY l.logged_at ASC",
        )
        .bind(owner_id)
        .bind(CLASS_ITEM)
        .bind(vis)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as(
            "SELECT l.logged_at, l.type FROM koi_log l \
             WHERE l.owner_id = $1 AND l.object_class = $2 AND l.type IN ('create', 'delete') \
             ORDER BY l.logged_at ASC",
        )
        .bind(owner_id)
        .bind(CLASS_ITEM)
        .fetch_all(pool)
        .await
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(rows)
}

/// Groups item creation timestamps into daily counts per year, sorted descending by year
/// (matching Legacy PHP `CalendarBuilder` + `krsort`).
pub fn build_calendar(dates: &[NaiveDateTime]) -> Vec<CalendarYearDto> {
    let mut by_year: BTreeMap<i32, BTreeMap<String, i64>> = BTreeMap::new();
    for dt in dates {
        let year = dt.year();
        let day = dt.format("%Y-%m-%d").to_string();
        *by_year.entry(year).or_default().entry(day).or_insert(0) += 1;
    }

    by_year
        .into_iter()
        .rev()
        .map(|(year, days_map)| CalendarYearDto {
            year,
            days: days_map
                .into_iter()
                .map(|(date, count)| CalendarDayDto { date, count })
                .collect(),
        })
        .collect()
}

/// Builds the collection hierarchy tree (`TreeBuilder` parity, truncating titles > 21 chars to `18 + "..."`).
pub fn build_collection_tree(rows: &[(String, Option<String>, String)]) -> CollectionTreeNodeDto {
    let mut normalized: Vec<(String, Option<String>, String)> = Vec::with_capacity(rows.len());
    let mut existing_ids: HashMap<String, usize> = HashMap::with_capacity(rows.len());

    for (idx, (id, parent_id, title)) in rows.iter().enumerate() {
        let tid = id.trim().to_string();
        let tpid = parent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        existing_ids.insert(tid.clone(), idx);
        normalized.push((tid, tpid, title.clone()));
    }

    let mut children_map: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (idx, (_, parent_id, _)) in normalized.iter().enumerate() {
        let effective_parent = parent_id
            .as_ref()
            .filter(|pid| existing_ids.contains_key(*pid))
            .cloned();
        children_map.entry(effective_parent).or_default().push(idx);
    }

    fn build_node(
        idx: usize,
        nodes: &[(String, Option<String>, String)],
        children_map: &HashMap<Option<String>, Vec<usize>>,
        depth: usize,
    ) -> CollectionTreeNodeDto {
        let (id, _, title) = &nodes[idx];
        let name = truncate_tree_label(title);
        let children = if depth < 64 {
            children_map
                .get(&Some(id.clone()))
                .map(|child_indices| {
                    child_indices
                        .iter()
                        .map(|&c_idx| build_node(c_idx, nodes, children_map, depth + 1))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        CollectionTreeNodeDto {
            id: id.clone(),
            name,
            children,
        }
    }

    let root_children = children_map
        .get(&None)
        .map(|indices| {
            indices
                .iter()
                .map(|&idx| build_node(idx, &normalized, &children_map, 0))
                .collect()
        })
        .unwrap_or_default();

    CollectionTreeNodeDto {
        id: String::new(),
        name: String::new(),
        children: root_children,
    }
}

fn truncate_tree_label(title: &str) -> String {
    if title.chars().count() > 21 {
        let prefix: String = title.chars().take(18).collect();
        format!("{prefix}...")
    } else {
        title.to_string()
    }
}

/// 24-bucket activity distribution by hour of day (`0`..`23`).
pub fn build_activity_by_hour(dates: &[NaiveDateTime]) -> Vec<ChartBucketDto> {
    let mut counts = [0_i64; 24];
    for dt in dates {
        counts[dt.hour() as usize] += 1;
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(hour, count)| ChartBucketDto {
            abscissa: hour.to_string(),
            count,
        })
        .collect()
}

/// 7-bucket activity distribution by day of week (`Sun`..`Sat`, matching PHP `format('w')`).
pub fn build_activity_by_week_day(dates: &[NaiveDateTime]) -> Vec<ChartBucketDto> {
    let mut counts = [0_i64; 7];
    for dt in dates {
        let idx = dt.weekday().num_days_from_sunday() as usize;
        counts[idx] += 1;
    }
    WEEK_DAYS
        .iter()
        .enumerate()
        .map(|(idx, label)| ChartBucketDto {
            abscissa: (*label).to_string(),
            count: counts[idx],
        })
        .collect()
}

/// 31-bucket activity distribution by day of month (`1`..`31`).
pub fn build_activity_by_month_day(dates: &[NaiveDateTime]) -> Vec<ChartBucketDto> {
    let mut counts = [0_i64; 31];
    for dt in dates {
        let day = dt.day() as usize;
        if (1..=31).contains(&day) {
            counts[day - 1] += 1;
        }
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(idx, count)| ChartBucketDto {
            abscissa: (idx + 1).to_string(),
            count,
        })
        .collect()
}

/// 12-bucket activity distribution by month (`Jan`..`Dec`).
pub fn build_activity_by_month(dates: &[NaiveDateTime]) -> Vec<ChartBucketDto> {
    let mut counts = [0_i64; 12];
    for dt in dates {
        let m = dt.month0() as usize;
        if m < 12 {
            counts[m] += 1;
        }
    }
    MONTHS
        .iter()
        .enumerate()
        .map(|(idx, label)| ChartBucketDto {
            abscissa: (*label).to_string(),
            count: counts[idx],
        })
        .collect()
}

/// Cumulative item count evolution series from `create` / `delete` log entries,
/// coalesced by `YYYY-MM-DD` (matching Legacy PHP `ChartBuilder::buildItemEvolution`).
pub fn build_item_evolution(events: &[(NaiveDateTime, String)]) -> Vec<ItemEvolutionPointDto> {
    let mut by_date: BTreeMap<String, i64> = BTreeMap::new();
    let mut total: i64 = 0;

    for (dt, event_type) in events {
        if event_type == "create" {
            total += 1;
        } else if event_type == "delete" {
            total -= 1;
        }
        let date = dt.format("%Y-%m-%d").to_string();
        by_date.insert(date, total);
    }

    by_date
        .into_iter()
        .map(|(date, total)| ItemEvolutionPointDto { date, total })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn calendar_groups_by_year_descending_and_counts_days() {
        let dates = vec![
            dt(2025, 3, 10, 9, 0),
            dt(2026, 1, 15, 14, 30),
            dt(2026, 1, 15, 18, 0),
            dt(2026, 2, 1, 10, 0),
        ];

        let cal = build_calendar(&dates);
        assert_eq!(cal.len(), 2);
        assert_eq!(cal[0].year, 2026);
        assert_eq!(cal[0].days.len(), 2);
        assert_eq!(cal[0].days[0].date, "2026-01-15");
        assert_eq!(cal[0].days[0].count, 2);
        assert_eq!(cal[0].days[1].date, "2026-02-01");
        assert_eq!(cal[0].days[1].count, 1);
        assert_eq!(cal[1].year, 2025);
        assert_eq!(cal[1].days[0].date, "2025-03-10");
        assert_eq!(cal[1].days[0].count, 1);
    }

    #[test]
    fn collection_tree_nests_children_and_truncates_long_titles() {
        let rows = vec![
            ("c1".to_string(), None, "Books".to_string()),
            (
                "c2".to_string(),
                Some("c1".to_string()),
                "A Very Long Collection Title Exceeding Limit".to_string(),
            ),
            (
                "c3".to_string(),
                Some("c2".to_string()),
                "Sci-Fi".to_string(),
            ),
        ];

        let tree = build_collection_tree(&rows);
        assert_eq!(tree.children.len(), 1);
        assert_eq!(tree.children[0].name, "Books");
        assert_eq!(tree.children[0].children.len(), 1);
        assert_eq!(tree.children[0].children[0].name, "A Very Long Collec...");
        assert_eq!(tree.children[0].children[0].children[0].name, "Sci-Fi");
    }

    #[test]
    fn activity_distributions_have_expected_bucket_counts_and_values() {
        // 2026-01-15 is a Thursday (index 4 in Sun=0..Sat=6)
        let dates = vec![dt(2026, 1, 15, 14, 0), dt(2026, 1, 15, 14, 45)];

        let hours = build_activity_by_hour(&dates);
        assert_eq!(hours.len(), 24);
        assert_eq!(hours[14].abscissa, "14");
        assert_eq!(hours[14].count, 2);
        assert_eq!(hours[0].count, 0);

        let weekdays = build_activity_by_week_day(&dates);
        assert_eq!(weekdays.len(), 7);
        assert_eq!(weekdays[4].abscissa, "Thu");
        assert_eq!(weekdays[4].count, 2);

        let month_days = build_activity_by_month_day(&dates);
        assert_eq!(month_days.len(), 31);
        assert_eq!(month_days[14].abscissa, "15");
        assert_eq!(month_days[14].count, 2);

        let months = build_activity_by_month(&dates);
        assert_eq!(months.len(), 12);
        assert_eq!(months[0].abscissa, "Jan");
        assert_eq!(months[0].count, 2);
    }

    #[test]
    fn item_evolution_tracks_cumulative_creates_and_deletes() {
        let events = vec![
            (dt(2026, 1, 1, 10, 0), "create".to_string()),
            (dt(2026, 1, 1, 12, 0), "create".to_string()),
            (dt(2026, 1, 2, 9, 0), "delete".to_string()),
            (dt(2026, 1, 3, 15, 0), "create".to_string()),
        ];

        let series = build_item_evolution(&events);
        assert_eq!(series.len(), 3);
        assert_eq!(series[0].date, "2026-01-01");
        assert_eq!(series[0].total, 2);
        assert_eq!(series[1].date, "2026-01-02");
        assert_eq!(series[1].total, 1);
        assert_eq!(series[2].date, "2026-01-03");
        assert_eq!(series[2].total, 2);
    }

    /// The filled buckets of a chart.
    fn filled(chart: Vec<ChartBucketDto>) -> Vec<(String, i64)> {
        chart
            .into_iter()
            .filter(|bucket| bucket.count > 0)
            .map(|bucket| (bucket.abscissa, bucket.count))
            .collect()
    }

    fn local_dates(timezone: &str, utc: &[NaiveDateTime]) -> Vec<NaiveDateTime> {
        let timezone = timezone_or_utc(timezone);
        utc.iter().map(|&dt| utc_to_local(dt, timezone)).collect()
    }

    fn owned<T: Copy>(expected: &[(&str, T)]) -> Vec<(String, T)> {
        expected
            .iter()
            .map(|&(label, value)| (label.to_string(), value))
            .collect()
    }

    fn calendar_days(dates: &[NaiveDateTime]) -> Vec<(i32, Vec<(String, i64)>)> {
        build_calendar(dates)
            .into_iter()
            .map(|year| {
                let days = year.days.into_iter().map(|day| (day.date, day.count));
                (year.year, days.collect())
            })
            .collect()
    }

    fn evolution(dates: &[NaiveDateTime]) -> Vec<(String, i64)> {
        let events: Vec<_> = dates.iter().map(|&dt| (dt, "create".to_string())).collect();
        build_item_evolution(&events)
            .into_iter()
            .map(|point| (point.date, point.total))
            .collect()
    }

    // Legacy PHP groups the dates of the next two tests in the same way
    #[test]
    fn local_dates_west_of_utc_with_daylight_saving() {
        let dates = local_dates(
            "America/Los_Angeles",
            &[
                dt(2026, 1, 1, 3, 0),
                dt(2026, 3, 1, 5, 0),
                dt(2026, 3, 8, 9, 30),
                dt(2026, 3, 8, 10, 30),
                dt(2026, 7, 1, 6, 59),
            ],
        );

        assert_eq!(
            calendar_days(&dates),
            [
                (
                    2026,
                    owned(&[("2026-02-28", 1), ("2026-03-08", 2), ("2026-06-30", 1)])
                ),
                (2025, owned(&[("2025-12-31", 1)])),
            ]
        );
        assert_eq!(
            filled(build_activity_by_hour(&dates)),
            owned(&[("1", 1), ("3", 1), ("19", 1), ("21", 1), ("23", 1)])
        );
        assert_eq!(
            filled(build_activity_by_week_day(&dates)),
            owned(&[("Sun", 2), ("Tue", 1), ("Wed", 1), ("Sat", 1)])
        );
        assert_eq!(
            filled(build_activity_by_month_day(&dates)),
            owned(&[("8", 2), ("28", 1), ("30", 1), ("31", 1)])
        );
        assert_eq!(
            filled(build_activity_by_month(&dates)),
            owned(&[("Feb", 1), ("Mar", 2), ("Jun", 1), ("Dec", 1)])
        );
        assert_eq!(
            evolution(&dates),
            owned(&[
                ("2025-12-31", 1),
                ("2026-02-28", 2),
                ("2026-03-08", 4),
                ("2026-06-30", 5)
            ])
        );
    }

    #[test]
    fn local_dates_far_east_of_utc() {
        let dates = local_dates(
            "Pacific/Kiritimati",
            &[dt(2025, 12, 31, 9, 30), dt(2025, 12, 31, 10, 30)],
        );

        assert_eq!(
            calendar_days(&dates),
            [
                (2026, owned(&[("2026-01-01", 1)])),
                (2025, owned(&[("2025-12-31", 1)])),
            ]
        );
        assert_eq!(
            filled(build_activity_by_hour(&dates)),
            owned(&[("0", 1), ("23", 1)])
        );
        assert_eq!(
            filled(build_activity_by_week_day(&dates)),
            owned(&[("Wed", 1), ("Thu", 1)])
        );
        assert_eq!(
            filled(build_activity_by_month_day(&dates)),
            owned(&[("1", 1), ("31", 1)])
        );
        assert_eq!(
            filled(build_activity_by_month(&dates)),
            owned(&[("Jan", 1), ("Dec", 1)])
        );
        assert_eq!(
            evolution(&dates),
            owned(&[("2025-12-31", 1), ("2026-01-01", 2)])
        );
    }
}
