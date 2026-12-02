//! JSON of the statistics page: the four overview cards, the hourly line of today, the daily
//! line of a range, the per-day detail table and the recent-visitor list. Every endpoint is
//! behind `Authed` and answers Chinese errors.
//!
//! Dates are days of the operator's time zone (`TIAOTIAOMAO_TZ_OFFSET_HOURS`, UTC+8 by default),
//! written `YYYY-MM-DD`. A range is at most `MAX_RANGE_DAYS` days; the two date inputs of the
//! page and these endpoints read the same setting, so a date means the same day everywhere.

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use time::{Date, Duration, OffsetDateTime};

use super::handlers::{AppState, Authed};
use super::AdminError;
use crate::server::ip_store;
use crate::server::ua_info;
use crate::stats::{self, DayRanges};
use crate::storage::{Bucket, EventFilter, Storage, VisitEventRow};

/// Longest range a single request may ask for
pub const MAX_RANGE_DAYS: i64 = 366;

/// Largest page of the recent-visitor list
pub const MAX_PAGE_SIZE: u32 = 100;

/// `YYYY-MM-DD` in the operator's time zone
pub(crate) fn parse_day(text: &str, field: &str) -> Result<Date, AdminError> {
    let text = text.trim();
    Date::parse(
        text,
        &time::macros::format_description!("[year]-[month]-[day]"),
    )
    .map_err(|_| {
        AdminError::InvalidInput(format!(
            "{}「{}」不是有效的日期，请写成 YYYY-MM-DD",
            field, text
        ))
    })
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Range {
    from: Date,
    to: Date,
}

impl Range {
    pub(crate) fn days(&self) -> i64 {
        (self.to - self.from).whole_days() + 1
    }
}

/// The requested range, or the last 7 days including today when both ends are missing. One end
/// given alone is an error: guessing the other end would show a range nobody asked for.
pub(crate) fn parse_range(from: Option<&str>, to: Option<&str>) -> Result<Range, AdminError> {
    let today = stats::local_date(stats::now_unix(), stats::tz_offset_hours());
    let end = match (from, to) {
        (None, None) => return Ok(default_range(today)),
        (Some(_), None) | (None, Some(_)) => {
            return Err(AdminError::InvalidInput(
                "日期范围要同时给出开始和结束日期".to_string(),
            ))
        }
        (Some(f), Some(t)) => Range {
            from: parse_day(f, "开始日期")?,
            to: parse_day(t, "结束日期")?,
        },
    };
    if end.from > end.to {
        return Err(AdminError::InvalidInput(
            "开始日期不能晚于结束日期".to_string(),
        ));
    }
    if end.days() > MAX_RANGE_DAYS {
        return Err(AdminError::InvalidInput(format!(
            "日期范围最多 {} 天，这次是 {} 天",
            MAX_RANGE_DAYS,
            end.days()
        )));
    }
    Ok(end)
}

pub(crate) fn default_range(today: Date) -> Range {
    Range {
        from: today - Duration::days(6),
        to: today,
    }
}

pub(crate) fn timezone_label() -> String {
    stats::tz_label(stats::tz_offset_hours())
}

fn local_time(at: i64) -> String {
    let shifted = at + i64::from(stats::tz_offset_hours()) * 3600;
    let moment = OffsetDateTime::from_unix_timestamp(shifted).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:02}:{:02}:{:02}",
        moment.hour(),
        moment.minute(),
        moment.second()
    )
}

/// (today - yesterday) / yesterday in percent, one decimal. `None` when yesterday is 0: the
/// page shows a dash instead of dividing by zero.
fn change_percent(today: i64, yesterday: i64) -> Option<f64> {
    if yesterday == 0 {
        return None;
    }
    let value = (today - yesterday) as f64 / yesterday as f64 * 100.0;
    Some((value * 10.0).round() / 10.0)
}

// ============================================================================
// Overview
// ============================================================================

#[derive(Debug, Serialize)]
pub struct Card {
    /// `total`、`human`、`bot` or `visitors`
    pub key: &'static str,
    pub label: &'static str,
    /// All-time figure
    pub total: i64,
    pub today: i64,
    pub yesterday: i64,
    /// `null` when yesterday is zero
    pub change_percent: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct OverviewResponse {
    pub today: String,
    pub timezone: String,
    pub cards: Vec<Card>,
}

pub async fn get_overview(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<OverviewResponse>, AdminError> {
    let response = state
        .with_core(|core| build_overview(core.storage()))
        .await?;
    Ok(Json(response))
}

pub(crate) fn build_overview(storage: &Storage) -> Result<OverviewResponse, AdminError> {
    let ranges = DayRanges::now();
    let lifetime = storage.lifetime_totals()?;
    let recent = storage.daily_counts(&ranges.yesterday, &ranges.today)?;
    let zero = Bucket::default();
    let today = recent.get(&ranges.today).unwrap_or(&zero);
    let yesterday = recent.get(&ranges.yesterday).unwrap_or(&zero);
    let card = |key, label, total, today, yesterday| Card {
        key,
        label,
        total,
        today,
        yesterday,
        change_percent: change_percent(today, yesterday),
    };
    Ok(OverviewResponse {
        today: ranges.today.clone(),
        timezone: timezone_label(),
        cards: vec![
            card(
                "total",
                "总访问",
                lifetime.total(),
                today.total(),
                yesterday.total(),
            ),
            card(
                "human",
                "真人访问",
                lifetime.human,
                today.human,
                yesterday.human,
            ),
            card("bot", "蜘蛛访问", lifetime.bot, today.bot, yesterday.bot),
            card(
                "visitors",
                "独立访客",
                lifetime.visitors,
                today.visitors,
                yesterday.visitors,
            ),
        ],
    })
}

// ============================================================================
// Hourly line
// ============================================================================

#[derive(Debug, Serialize)]
pub struct HourRow {
    pub hour: u8,
    pub human: i64,
    pub bot: i64,
}

#[derive(Debug, Serialize)]
pub struct HourlyResponse {
    pub day: String,
    pub timezone: String,
    /// Always 24 entries, hours 0 to 23, the missing ones at zero
    pub hours: Vec<HourRow>,
}

#[derive(Debug, Deserialize)]
pub struct HourlyQuery {
    pub day: Option<String>,
}

pub async fn get_hourly(
    _auth: Authed,
    State(state): State<AppState>,
    Query(query): Query<HourlyQuery>,
) -> Result<Json<HourlyResponse>, AdminError> {
    let day = match query
        .day
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(text) => parse_day(text, "日期")?,
        None => stats::local_date(stats::now_unix(), stats::tz_offset_hours()),
    };
    let response = state
        .with_core(move |core| build_hourly(core.storage(), day))
        .await?;
    Ok(Json(response))
}

pub(crate) fn build_hourly(storage: &Storage, day: Date) -> Result<HourlyResponse, AdminError> {
    let day = stats::day_string(day);
    let counts = storage.hourly_counts(&day)?;
    let hours = (0..24u8)
        .map(|hour| {
            let bucket = counts.get(&hour).copied().unwrap_or_default();
            HourRow {
                hour,
                human: bucket.human,
                bot: bucket.bot,
            }
        })
        .collect();
    Ok(HourlyResponse {
        day,
        timezone: timezone_label(),
        hours,
    })
}

// ============================================================================
// Daily line and detail table
// ============================================================================

#[derive(Debug, Serialize)]
pub struct DayRow {
    pub day: String,
    pub human: i64,
    pub bot: i64,
    pub visitors: i64,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct DailyResponse {
    pub from: String,
    pub to: String,
    pub timezone: String,
    /// Every day of the range, the missing ones at zero
    pub days: Vec<DayRow>,
}

#[derive(Debug, Deserialize)]
pub struct RangeQuery {
    pub from: Option<String>,
    pub to: Option<String>,
}

fn daily_rows(storage: &Storage, range: &Range) -> Result<Vec<DayRow>, AdminError> {
    let from = stats::day_string(range.from);
    let to = stats::day_string(range.to);
    let counts = storage.daily_counts(&from, &to)?;
    let mut rows = Vec::with_capacity(range.days() as usize);
    let mut day = range.from;
    while day <= range.to {
        let key = stats::day_string(day);
        let bucket = counts.get(&key).copied().unwrap_or_default();
        rows.push(DayRow {
            day: key,
            human: bucket.human,
            bot: bucket.bot,
            visitors: bucket.visitors,
            total: bucket.total(),
        });
        day += Duration::days(1);
    }
    Ok(rows)
}

pub async fn get_daily(
    _auth: Authed,
    State(state): State<AppState>,
    Query(query): Query<RangeQuery>,
) -> Result<Json<DailyResponse>, AdminError> {
    let range = parse_range(query.from.as_deref(), query.to.as_deref())?;
    let response = state
        .with_core(move |core| build_daily(core.storage(), &range))
        .await?;
    Ok(Json(response))
}

pub(crate) fn build_daily(storage: &Storage, range: &Range) -> Result<DailyResponse, AdminError> {
    Ok(DailyResponse {
        from: stats::day_string(range.from),
        to: stats::day_string(range.to),
        timezone: timezone_label(),
        days: daily_rows(storage, range)?,
    })
}

#[derive(Debug, Serialize)]
pub struct DetailTotal {
    pub human: i64,
    pub bot: i64,
    pub visitors: i64,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct DetailResponse {
    pub from: String,
    pub to: String,
    pub timezone: String,
    pub rows: Vec<DayRow>,
    /// The last line of the table
    pub total: DetailTotal,
}

pub async fn get_detail(
    _auth: Authed,
    State(state): State<AppState>,
    Query(query): Query<RangeQuery>,
) -> Result<Json<DetailResponse>, AdminError> {
    let range = parse_range(query.from.as_deref(), query.to.as_deref())?;
    let response = state
        .with_core(move |core| build_detail(core.storage(), &range))
        .await?;
    Ok(Json(response))
}

pub(crate) fn build_detail(storage: &Storage, range: &Range) -> Result<DetailResponse, AdminError> {
    let rows = daily_rows(storage, range)?;
    let total = DetailTotal {
        human: rows.iter().map(|r| r.human).sum(),
        bot: rows.iter().map(|r| r.bot).sum(),
        visitors: rows.iter().map(|r| r.visitors).sum(),
        total: rows.iter().map(|r| r.total).sum(),
    };
    Ok(DetailResponse {
        from: stats::day_string(range.from),
        to: stats::day_string(range.to),
        timezone: timezone_label(),
        rows,
        total,
    })
}

// ============================================================================
// Recent visitors
// ============================================================================

#[derive(Debug, Serialize)]
pub struct VisitorRow {
    /// Unix seconds
    pub at: i64,
    /// `HH:MM:SS` in the operator's time zone
    pub time: String,
    pub day: String,
    /// As stored; `null` when IP storing is off or the address was unknown
    pub ip: Option<String>,
    pub device: &'static str,
    pub os: &'static str,
    pub platform: &'static str,
    pub entry_root: String,
    /// Name of the short link; `null` when it has been deleted
    pub url_name: Option<String>,
    /// False when the short link has been deleted since the visit
    pub url_exists: bool,
    /// `human` or `bot`
    pub kind: String,
    /// 真人 or 蜘蛛
    pub kind_label: &'static str,
}

#[derive(Debug, Serialize)]
pub struct VisitorsResponse {
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub pages: u32,
    pub ip_mode: &'static str,
    pub rows: Vec<VisitorRow>,
}

#[derive(Debug, Deserialize)]
pub struct VisitorsQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub entry: Option<String>,
    pub kind: Option<String>,
    pub url_id: Option<i64>,
}

pub async fn get_visitors(
    _auth: Authed,
    State(state): State<AppState>,
    Query(query): Query<VisitorsQuery>,
) -> Result<Json<VisitorsResponse>, AdminError> {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(10).clamp(1, MAX_PAGE_SIZE);
    let kind = match query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        None => None,
        Some("human") | Some("bot") => query.kind.clone(),
        Some(_) => {
            return Err(AdminError::InvalidInput(
                "访问类型只能是 human 或 bot".to_string(),
            ))
        }
    };
    let filter = EventFilter {
        entry: query
            .entry
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty()),
        kind,
        url_id: query.url_id,
    };
    let response = state
        .with_core(move |core| build_visitors(core.storage(), &filter, page, page_size))
        .await?;
    Ok(Json(response))
}

pub(crate) fn build_visitors(
    storage: &Storage,
    filter: &EventFilter,
    page: u32,
    page_size: u32,
) -> Result<VisitorsResponse, AdminError> {
    let total = storage.count_visit_events(filter)?;
    let offset = (page - 1).saturating_mul(page_size);
    let rows = storage.visit_events(filter, page_size, offset)?;
    let pages = if total == 0 {
        0
    } else {
        ((total + i64::from(page_size) - 1) / i64::from(page_size)) as u32
    };
    Ok(VisitorsResponse {
        page,
        page_size,
        total,
        pages,
        ip_mode: ip_store::mode_label(ip_store::mode()),
        rows: rows.iter().map(visitor_row).collect(),
    })
}

pub(crate) fn visitor_row(event: &VisitEventRow) -> VisitorRow {
    let info = ua_info::parse(Some(&event.ua));
    VisitorRow {
        at: event.at,
        time: local_time(event.at),
        day: event.day.clone(),
        ip: event.ip.clone(),
        device: info.device,
        os: info.os,
        platform: info.platform,
        entry_root: event.entry_root.clone(),
        url_name: event.url_name.clone(),
        url_exists: event.exists,
        kind_label: if event.kind == "bot" {
            "蜘蛛"
        } else {
            "真人"
        },
        kind: event.kind.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        parse_day(text, "日期").unwrap()
    }

    #[test]
    fn a_bad_date_is_a_chinese_error() {
        let err = parse_range(Some("2026-13-45"), Some("2026-12-01")).unwrap_err();
        let message = match err {
            AdminError::InvalidInput(m) => m,
            _ => panic!("expected an input error"),
        };
        assert!(message.contains("不是有效的日期"), "{}", message);
        assert!(parse_range(Some("2026-2-3"), Some("2026-03-01")).is_err());
    }

    #[test]
    fn the_range_ends_must_be_given_together_and_in_order() {
        assert!(parse_range(Some("2026-03-01"), None).is_err());
        assert!(parse_range(None, Some("2026-03-01")).is_err());
        assert!(parse_range(Some("2026-03-02"), Some("2026-03-01")).is_err());
        let range = parse_range(Some("2026-03-01"), Some("2026-03-01")).unwrap();
        assert_eq!(range.days(), 1);
    }

    #[test]
    fn a_range_longer_than_366_days_is_refused() {
        assert!(parse_range(Some("2025-01-01"), Some("2025-12-31")).is_ok());
        assert!(parse_range(Some("2025-01-01"), Some("2026-01-02")).is_err());
    }

    #[test]
    fn the_default_range_is_the_last_seven_days_including_today() {
        let range = default_range(day("2026-03-10"));
        assert_eq!(stats::day_string(range.from), "2026-03-04");
        assert_eq!(stats::day_string(range.to), "2026-03-10");
    }

    #[test]
    fn a_change_over_zero_yesterday_is_null() {
        assert_eq!(change_percent(5, 0), None);
        assert_eq!(change_percent(0, 0), None);
        assert_eq!(change_percent(6, 4), Some(50.0));
        assert_eq!(change_percent(3, 4), Some(-25.0));
        assert_eq!(change_percent(2, 3), Some(-33.3));
    }
}
