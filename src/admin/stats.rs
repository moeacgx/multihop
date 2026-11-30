//! Visit statistics in the admin. The page and the two JSON endpoints are built from the same
//! view, so a number on the page is the number the API returns.

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use super::handlers::{build_url_views, AppState, Authed};
use super::AdminError;
use crate::server::PublicConfig;
use crate::stats::{self, DayRanges};
use crate::storage::{DomainPool, PeriodStats, Storage};

/// One entry domain
#[derive(Debug, Serialize)]
pub struct EntryRow {
    /// `前缀.根域名`. A root domain that has left the pool has no prefix to show, so this is the
    /// root domain alone.
    pub entry_domain: String,
    pub root_domain: String,
    /// False for a domain that was removed from the entry pool after it had visits
    pub in_pool: bool,
    #[serde(flatten)]
    pub stats: PeriodStats,
}

/// One short link. Links without visits are rows too, with zeros.
#[derive(Debug, Serialize)]
pub struct UrlRow {
    pub id: i64,
    pub name: String,
    pub entry_domain: String,
    pub short_url: Option<String>,
    /// The code in the short link; none when the link has no address under its current entry
    pub short_code: Option<String>,
    /// Where the link goes: the same text as `link` on the short-link list
    pub target_url: String,
    pub categories: Vec<String>,
    #[serde(flatten)]
    pub stats: PeriodStats,
}

pub struct StatsView {
    pub days: DayRanges,
    pub timezone: String,
    pub entries: Vec<EntryRow>,
    pub entries_total: PeriodStats,
    pub urls: Vec<UrlRow>,
}

/// Most people in the last 30 days first, then most visits, then by name. The page opens on
/// people, so people come first.
fn rank(stats: &PeriodStats) -> (std::cmp::Reverse<i64>, std::cmp::Reverse<i64>) {
    (
        std::cmp::Reverse(stats.last_30_days.human),
        std::cmp::Reverse(stats.last_30_days.total()),
    )
}

pub fn build_stats(
    storage: &Storage,
    public: &PublicConfig,
    category: Option<i64>,
) -> Result<StatsView, AdminError> {
    let days = DayRanges::now();
    let mut visits = storage.visit_stats(&days)?;

    let mut entries = Vec::new();
    for domain in storage.list_domains_by_pool(DomainPool::Entry)? {
        let entry_domain = match &domain.prefix {
            Some(prefix) => format!("{}.{}", prefix, domain.root_domain),
            None => domain.root_domain.clone(),
        };
        entries.push(EntryRow {
            entry_domain,
            stats: visits
                .by_entry
                .remove(&domain.root_domain)
                .unwrap_or_default(),
            root_domain: domain.root_domain,
            in_pool: true,
        });
    }
    // history of entries that are no longer in the pool still belongs in the totals
    for (root, stats) in visits.by_entry.drain() {
        entries.push(EntryRow {
            entry_domain: root.clone(),
            root_domain: root,
            in_pool: false,
            stats,
        });
    }
    entries.sort_by(|a, b| {
        rank(&a.stats)
            .cmp(&rank(&b.stats))
            .then_with(|| a.entry_domain.cmp(&b.entry_domain))
    });

    let mut urls: Vec<UrlRow> = build_url_views(storage, public, category)?
        .into_iter()
        .map(|u| UrlRow {
            stats: visits.by_url.get(&u.id).copied().unwrap_or_default(),
            id: u.id,
            name: u.name,
            entry_domain: u.entry_domain,
            short_url: u.short_url,
            short_code: u.short_code,
            target_url: u.link,
            categories: u.categories.into_iter().map(|c| c.name).collect(),
        })
        .collect();
    urls.sort_by(|a, b| {
        rank(&a.stats)
            .cmp(&rank(&b.stats))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });

    Ok(StatsView {
        timezone: stats::tz_label(stats::tz_offset_hours()),
        days,
        entries,
        entries_total: visits.total,
        urls,
    })
}

#[derive(Debug, Serialize)]
pub struct EntriesResponse {
    days: DayRanges,
    timezone: String,
    rows: Vec<EntryRow>,
    total: PeriodStats,
}

#[derive(Debug, Serialize)]
pub struct UrlsResponse {
    days: DayRanges,
    timezone: String,
    rows: Vec<UrlRow>,
}

#[derive(Debug, Deserialize)]
pub struct StatsQuery {
    pub category: Option<i64>,
}

pub async fn get_stats_by_entry(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<EntriesResponse>, AdminError> {
    let public = state.public.clone();
    let view = state
        .with_core(move |core| build_stats(core.storage(), &public, None))
        .await?;
    Ok(Json(EntriesResponse {
        days: view.days,
        timezone: view.timezone,
        rows: view.entries,
        total: view.entries_total,
    }))
}

pub async fn get_stats_by_url(
    _auth: Authed,
    State(state): State<AppState>,
    Query(query): Query<StatsQuery>,
) -> Result<Json<UrlsResponse>, AdminError> {
    let public = state.public.clone();
    let view = state
        .with_core(move |core| build_stats(core.storage(), &public, query.category))
        .await?;
    Ok(Json(UrlsResponse {
        days: view.days,
        timezone: view.timezone,
        rows: view.urls,
    }))
}
