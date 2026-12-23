use serde::{Deserialize, Serialize};

/// Entity counters displayed on the Statistics dashboard. Counters of switched-off features are `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatisticsCountersDto {
    pub collections: i64,
    pub items: i64,
    pub tags: Option<i64>,
    pub signs: Option<i64>,
    pub wishlists: Option<i64>,
    pub wishes: Option<i64>,
    pub albums: Option<i64>,
    pub photos: Option<i64>,
}

/// Single day count in the item-creation calendar heatmap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDayDto {
    pub date: String,
    pub count: i64,
}

/// Calendar heatmap data grouped by year.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarYearDto {
    pub year: i32,
    pub days: Vec<CalendarDayDto>,
}

/// Node in the collection hierarchy tree (`TreeBuilder` parity).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionTreeNodeDto {
    pub id: String,
    pub name: String,
    pub children: Vec<CollectionTreeNodeDto>,
}

/// Single bar chart bucket (hour, weekday, month-day, or month).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartBucketDto {
    pub abscissa: String,
    pub count: i64,
}

/// Single point in the cumulative item evolution series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemEvolutionPointDto {
    pub date: String,
    pub total: i64,
}

/// Complete Statistics dashboard payload for `/api/statistics` and `/api/shared/{username}/statistics`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatisticsDto {
    pub counters: StatisticsCountersDto,
    pub calendar: Vec<CalendarYearDto>,
    pub tree: CollectionTreeNodeDto,
    pub hours_chart: Vec<ChartBucketDto>,
    pub week_days_chart: Vec<ChartBucketDto>,
    pub month_days_chart: Vec<ChartBucketDto>,
    pub months_chart: Vec<ChartBucketDto>,
    pub items_evolution: Vec<ItemEvolutionPointDto>,
}
