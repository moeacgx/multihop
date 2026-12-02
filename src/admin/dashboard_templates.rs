//! HTML of the data dashboard, the admin home page. The page and the JSON endpoints of
//! `stats_api.rs` are built from the same functions, so a number on the page is the number the
//! API returns.
//!
//! The page renders with data already in it (a login sees numbers without a request), and
//! `assets/admin.js` (`initDashboard`) keeps it current: it fetches the endpoint of the part it
//! redraws, and every 30 seconds it reloads the visible page of the recent-visitor table
//! without touching the filter fields.
//!
//! What CSS and the script rely on:
//! - `#dash-range-from`、`#dash-range-to`、`#dash-apply`: one date range drives the daily
//!   chart, the detail table and the visitor filter.
//! - `.dash-quick[data-days]`: 3 / 7 / 15 / 30 days back from today.
//! - `#dash-hourly canvas` and `#dash-daily canvas`: the two charts, redrawn in place.
//! - `#dash-detail tbody` and `#dash-visitors tbody`: rows the script replaces.
//! - `#dash-visitors` carries the current filter in its `data-` fields.

use crate::admin::stats_api::{
    self, Card, DayRow, DetailTotal, HourRow, VisitorRow, VisitorsResponse,
};
use crate::admin::templates::esc;
use crate::storage::EventFilter;

/// Everything the six blocks of the page need
pub struct DashboardView {
    pub today: String,
    pub from: String,
    pub to: String,
    pub timezone: String,
    pub cards: Vec<Card>,
    pub hours: Vec<HourRow>,
    pub days: Vec<DayRow>,
    pub detail_total: DetailTotal,
    pub visitors: VisitorsResponse,
    pub entries: Vec<String>,
    /// The filter the first page of visitors was loaded with
    pub filter: EventFilter,
}

/// The controls in the page heading: the range of the daily line, the detail table and the
/// visitor filter, plus a refresh of everything on the page
fn head_actions(view: &DashboardView) -> String {
    format!(
        r##"<div class="page-head-actions dash-head-actions">
<div class="dash-range-bar">
<label class="dash-range-label" for="dash-range-from">日期范围</label>
<input type="date" id="dash-range-from" class="form-control dash-date" value="{from}" aria-label="开始日期">
<span class="dash-range-sep">至</span>
<input type="date" id="dash-range-to" class="form-control dash-date" value="{to}" aria-label="结束日期">
<button type="button" class="btn btn-primary btn-sm" id="dash-apply">筛选</button>
<button type="button" class="btn btn-tint btn-sm" id="dash-refresh" title="重新载入全部数据"><svg class="icon"><use href="#icon-refresh"/></svg>刷新</button>
</div>
<p class="dash-range-error" id="dash-range-error" role="alert" hidden></p>
</div>"##,
        from = esc(&view.from),
        to = esc(&view.to)
    )
}

fn format_number(value: i64) -> String {
    // 1 234 567 with a thin space is hard to read in tables; the pages use plain digits with
    // thousands separators the way Chinese pages usually print them
    let text = value.to_string();
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && (chars.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c);
    }
    out
}

fn percent_text(change: Option<f64>) -> String {
    match change {
        None => "—".to_string(),
        Some(v) if v > 0.0 => format!("+{:.1}%", v),
        Some(v) => format!("{:.1}%", v),
    }
}

/// Width of the progress bar: the share of today in yesterday, capped at 100 %
fn bar_width(today: i64, yesterday: i64) -> u32 {
    if yesterday <= 0 {
        return 0;
    }
    let ratio = (today as f64 / yesterday as f64 * 100.0).round();
    ratio.clamp(0.0, 100.0) as u32
}

const CARD_ICONS: [(&str, &str); 4] = [
    ("total", "chart-bar"),
    ("human", "users"),
    ("bot", "robot"),
    ("visitors", "user-circle"),
];

fn card_html(card: &Card) -> String {
    let icon = CARD_ICONS
        .iter()
        .find(|(key, _)| *key == card.key)
        .map(|(_, icon)| *icon)
        .unwrap_or("chart-bar");
    let width = bar_width(card.today, card.yesterday);
    let change = percent_text(card.change_percent);
    let over = card.change_percent.map(|v| v > 100.0).unwrap_or(false);
    let tip = if over {
        "今日比昨日增长超过 100%，进度条按 100% 显示"
    } else {
        "进度条：今日相对昨日"
    };
    format!(
        r##"<div class="dash-card dash-card-{key}" data-card="{key}">
<div class="dash-card-head"><span class="dash-card-icon"><svg class="icon"><use href="#icon-{icon}"/></svg></span><span class="dash-card-label">{label}</span></div>
<div class="dash-card-value" title="累计">{total}</div>
<div class="dash-card-rows"><span>今日 <strong>{today}</strong></span><span>昨日 <strong>{yesterday}</strong></span></div>
<div class="dash-bar" role="img" aria-label="{tip}" title="{tip}"><span class="dash-bar-fill" style="width:{width}%"></span></div>
<div class="dash-card-change">{change}</div>
</div>"##,
        key = card.key,
        icon = icon,
        label = esc(card.label),
        total = format_number(card.total),
        today = format_number(card.today),
        yesterday = format_number(card.yesterday),
        width = width,
        change = change,
        tip = tip
    )
}

fn cards_section(view: &DashboardView) -> String {
    let mut html = String::from("<section class=\"dash-cards\" aria-label=\"访问统计\">");
    for card in &view.cards {
        html.push_str(&card_html(card));
    }
    html.push_str("</section>");
    html
}

fn hourly_section(view: &DashboardView) -> String {
    let mut html = format!(
        r##"<section class="card dash-chart-card" id="dash-hourly" data-day="{day}">
<div class="card-header"><h3 class="card-title">今日访问趋势<span class="card-sub">{day} 每小时的真人、蜘蛛访问</span></h3>
<div class="card-actions dash-legend" role="group" aria-label="切换显示的曲线">
<button type="button" class="dash-legend-btn" data-series="human" aria-pressed="true"><span class="dash-dot dash-dot-human"></span>真人</button>
<button type="button" class="dash-legend-btn" data-series="bot" aria-pressed="true"><span class="dash-dot dash-dot-bot"></span>蜘蛛</button>
</div></div>
<div class="dash-chart-box"><canvas id="dash-hourly-canvas" role="img" aria-label="今日每小时访问折线图"></canvas></div>
<div class="dash-chart-empty" hidden>今天还没有访问。</div>
</section>"##,
        day = esc(&view.today)
    );
    // the numbers are also in the page for a reader without script and for the first draw
    html.push_str(&hourly_data_json(&view.hours));
    html
}

fn hourly_data_json(hours: &[HourRow]) -> String {
    let human: Vec<i64> = hours.iter().map(|h| h.human).collect();
    let bot: Vec<i64> = hours.iter().map(|h| h.bot).collect();
    let data = format!("{{\"human\":{:?},\"bot\":{:?}}}", human, bot);
    format!(
        "<script type=\"application/json\" id=\"dash-hourly-data\">{}</script>",
        data
    )
}

fn daily_section(view: &DashboardView) -> String {
    let buttons = [
        (3, "近 3 天"),
        (7, "近 7 天"),
        (15, "近 15 天"),
        (30, "近 30 天"),
    ];
    let mut quick = String::new();
    for (days, label) in buttons {
        quick.push_str(&format!(
            "<button type=\"button\" class=\"seg-btn dash-quick\" data-days=\"{days}\" aria-pressed=\"false\">{label}</button>",
        ));
    }
    format!(
        r##"<section class="card dash-chart-card" id="dash-daily">
<div class="card-header"><h3 class="card-title">日期访问趋势<span class="card-sub" id="dash-daily-range">{from} 至 {to}</span></h3>
<div class="card-actions"><div class="seg" role="group" aria-label="快捷日期范围">{quick}</div></div></div>
<div class="dash-chart-box dash-chart-box-daily"><canvas id="dash-daily-canvas" role="img" aria-label="日期访问趋势折线图"></canvas></div>
<div class="dash-chart-empty" hidden>这段时间还没有访问。</div>
<div class="dash-legend dash-legend-inline" role="group" aria-label="切换显示的曲线">
<button type="button" class="dash-legend-btn" data-series="human" aria-pressed="true"><span class="dash-dot dash-dot-human"></span>真人</button>
<button type="button" class="dash-legend-btn" data-series="bot" aria-pressed="true"><span class="dash-dot dash-dot-bot"></span>蜘蛛</button>
<button type="button" class="dash-legend-btn" data-series="visitors" aria-pressed="true"><span class="dash-dot dash-dot-visitors"></span>独立访客</button>
</div>
<script type="application/json" id="dash-daily-data">{data}</script>
</section>"##,
        from = esc(&view.from),
        to = esc(&view.to),
        quick = quick,
        data = daily_data_json(&view.days)
    )
}

fn daily_data_json(days: &[DayRow]) -> String {
    let labels: Vec<&str> = days.iter().map(|d| d.day.as_str()).collect();
    let human: Vec<i64> = days.iter().map(|d| d.human).collect();
    let bot: Vec<i64> = days.iter().map(|d| d.bot).collect();
    let visitors: Vec<i64> = days.iter().map(|d| d.visitors).collect();
    format!(
        "{{\"labels\":{:?},\"human\":{:?},\"bot\":{:?},\"visitors\":{:?}}}",
        labels, human, bot, visitors
    )
}

fn detail_rows(days: &[DayRow]) -> String {
    let mut html = String::new();
    if days.is_empty() {
        return html;
    }
    for row in days {
        html.push_str(&format!(
            "<tr><td class=\"nowrap\">{day}</td><td class=\"num\">{human}</td><td class=\"num\">{bot}</td><td class=\"num\">{visitors}</td><td class=\"num\">{total}</td></tr>",
            day = esc(&row.day),
            human = row.human,
            bot = row.bot,
            visitors = row.visitors,
            total = row.total
        ));
    }
    html
}

fn detail_section(view: &DashboardView) -> String {
    format!(
        r##"<section class="card" id="dash-detail">
<div class="card-header"><h3 class="card-title">访问明细数据<span class="card-sub" id="dash-detail-range">{from} 至 {to}，每天一行</span></h3></div>
<div class="card-body p-0 table-wrap"><table class="table"><thead><tr><th>日期</th><th class="num">真人</th><th class="num">蜘蛛</th><th class="num">独立访客</th><th class="num">合计</th></tr></thead>
<tbody>{rows}</tbody>
<tfoot><tr><td>总计</td><td class="num" id="dash-total-human">{human}</td><td class="num" id="dash-total-bot">{bot}</td><td class="num" id="dash-total-visitors">{visitors}</td><td class="num" id="dash-total-all">{total}</td></tr></tfoot></table></div>
</section>"##,
        from = esc(&view.from),
        to = esc(&view.to),
        rows = detail_rows(&view.days),
        human = view.detail_total.human,
        bot = view.detail_total.bot,
        visitors = view.detail_total.visitors,
        total = view.detail_total.total
    )
}

fn kind_badge(kind: &str) -> String {
    if kind == "bot" {
        "<span class=\"badge bg-yellow-lt\">蜘蛛</span>".to_string()
    } else {
        "<span class=\"badge bg-green-lt\">真人</span>".to_string()
    }
}

fn source_cell(row: &VisitorRow) -> String {
    let name = match &row.url_name {
        Some(name) => format!("<span class=\"dash-source-name\">{}</span>", esc(name)),
        None if row.url_exists => "<span class=\"sub\">（未命名短链）</span>".to_string(),
        None => "<span class=\"sub\">短链已删除</span>".to_string(),
    };
    format!(
        "<code class=\"dash-source-entry\">{}</code>{}",
        esc(&row.entry_root),
        name
    )
}

/// One row of the recent-visitor table; the same markup the script appends
pub fn visitor_row_html(row: &VisitorRow) -> String {
    let ip = match &row.ip {
        Some(ip) => format!("<code>{}</code>", esc(ip)),
        None => "<span class=\"sub\">未记录</span>".to_string(),
    };
    format!(
        "<tr><td class=\"nowrap\">{day} {time}</td><td class=\"nowrap\">{ip}</td><td class=\"nowrap\">{device}</td><td class=\"nowrap\">{os}</td><td class=\"nowrap\">{platform}</td><td>{source}</td><td class=\"nowrap\">{kind}</td></tr>",
        time = esc(&row.time),
        day = esc(&row.day),
        ip = ip,
        device = esc(row.device),
        os = esc(row.os),
        platform = esc(row.platform),
        source = source_cell(row),
        kind = kind_badge(&row.kind)
    )
}

fn ip_mode_note(mode: &str) -> String {
    match mode {
        "完整" => "最近访客记录里的 IP 是完整地址：服务器设置了 TIAOTIAOMAO_STORE_IP=full。要改回脱敏，把它删掉或设为 masked 后重启服务。".to_string(),
        "不记录" => "最近访客记录里不保存 IP：服务器设置了 TIAOTIAOMAO_STORE_IP=off。要记录脱敏地址，把它删掉或设为 masked 后重启服务。".to_string(),
        _ => "最近访客记录里的 IP 是脱敏地址（IPv4 保留前三段、IPv6 保留前三个组，后面换成 *）。要改成完整或完全不记，设环境变量 TIAOTIAOMAO_STORE_IP=full 或 off 后重启服务。".to_string(),
    }
}

fn visitors_section(view: &DashboardView) -> String {
    let total = view.visitors.total;
    let pages = view.visitors.pages;
    let page = view.visitors.page;
    let mut options = String::from("<option value=\"\">全部入口</option>");
    for entry in &view.entries {
        options.push_str(&format!(
            "<option value=\"{value}\"{selected}>{label}</option>",
            value = esc(entry),
            selected = if view.filter.entry.as_deref() == Some(entry.as_str()) {
                " selected"
            } else {
                ""
            },
            label = esc(entry)
        ));
    }
    let kind_selected = |k: &str| {
        if view.filter.kind.as_deref() == Some(k) {
            " selected"
        } else {
            ""
        }
    };
    let mut rows = String::new();
    for row in &view.visitors.rows {
        rows.push_str(&visitor_row_html(row));
    }
    let mut pager = String::new();
    if pages > 1 {
        let prev = if page <= 1 { " disabled" } else { "" };
        let next = if page >= pages { " disabled" } else { "" };
        pager.push_str(&format!(
            "<button type=\"button\" class=\"btn btn-sm btn-tint\" data-page=\"prev\"{prev}>上一页</button><span class=\"dash-page-info\" id=\"dash-page-info\">第 {page} / {pages} 页</span><button type=\"button\" class=\"btn btn-sm btn-tint\" data-page=\"next\"{next}>下一页</button>",
        ));
    } else {
        pager.push_str(&format!(
            "<span class=\"dash-page-info\" id=\"dash-page-info\">第 {} / {} 页</span>",
            if total == 0 { 0 } else { page },
            pages
        ));
    }
    format!(
        r##"<section class="card" id="dash-visitors" data-page-no="{page}" data-page-size="10" data-total="{total}" data-pages="{pages}" data-entry="{entry}" data-kind="{kind}" data-url-id="{url_id}">
<div class="card-header"><h3 class="card-title">最近访客记录<span class="card-sub" id="dash-visitors-count">共 {total} 条，每 30 秒自动刷新</span></h3>
<div class="card-actions dash-filters">
<label class="dash-filter-label" for="dash-filter-entry">入口</label>
<select id="dash-filter-entry" class="form-select dash-select">{options}</select>
<label class="dash-filter-label" for="dash-filter-kind">类型</label>
<select id="dash-filter-kind" class="form-select dash-select">
<option value=""{all}>全部</option>
<option value="human"{human}>真人</option>
<option value="bot"{bot}>蜘蛛</option>
</select>
<button type="button" class="btn btn-sm btn-tint" id="dash-visitors-refresh" title="立即刷新"><svg class="icon"><use href="#icon-refresh"/></svg>刷新</button>
</div></div>
<div class="card-body p-0 table-wrap"><table class="table dash-visitors-table"><thead><tr><th>时间</th><th>IP</th><th>设备</th><th>系统</th><th>平台</th><th>访问来源</th><th>类型</th></tr></thead>
<tbody id="dash-visitors-body">{rows}</tbody></table>
<div class="dash-empty" id="dash-visitors-empty"{empty_hidden}>这段时间还没有访客记录。</div></div>
<div class="card-footer dash-visitors-foot"><div class="dash-pager">{pager}</div><p class="sub dash-ip-note">{note}</p></div>
</section>"##,
        page = page,
        total = total,
        pages = pages,
        entry = esc(view.filter.entry.as_deref().unwrap_or("")),
        kind = esc(view.filter.kind.as_deref().unwrap_or("")),
        url_id = view
            .filter
            .url_id
            .map(|id| id.to_string())
            .unwrap_or_default(),
        options = options,
        all = kind_selected(""),
        human = kind_selected("human"),
        bot = kind_selected("bot"),
        rows = rows,
        empty_hidden = if total == 0 { "" } else { " hidden" },
        pager = pager,
        note = esc(&ip_mode_note(view.visitors.ip_mode))
    )
}

/// The six blocks, in order
pub fn dashboard_body(view: &DashboardView) -> String {
    let mut html = cards_section(view);
    if view.cards.iter().all(|c| c.total == 0) {
        html.push_str("<div class=\"alert alert-info\"><svg class=\"icon alert-icon\"><use href=\"#icon-info-circle\"/></svg><div class=\"alert-content\">还没有任何访问。有人打开入口域名上的短链后，这里就会出现数字和曲线。</div></div>");
    }
    html.push_str(&hourly_section(view));
    html.push_str(&daily_section(view));
    html.push_str(&detail_section(view));
    html.push_str(&visitors_section(view));
    html.push_str(&format!(
        "<div class=\"stats-note\"><p class=\"sub\">口径：累计是全部访问记录；今日、昨日按 {} 切分。只统计入口域名上返回了跳转的访问，中转页、出口页、不存在的短码、后台和静态资源都不计。</p>\
         <p class=\"sub\">独立访客只算真人，按「每天轮换的随机盐 + IP + User-Agent」去重，同一个人今天和明天算两个。访客记录保留 31 天，所以累计独立访客最多是这 31 天里的去重总数。</p>\
         <p class=\"sub\">最近访客记录保留最近 7 天、最多 5 万条，超出时先删最旧的。</p></div>",
        esc(&view.timezone)
    ));
    // Chart.js comes before the page script, which draws the two charts on load
    html.push_str("<script src=\"/admin/static/chart.js\"></script>");
    html
}

/// The heading controls of the page (date range and refresh)
pub fn actions(view: &DashboardView) -> String {
    head_actions(view)
}

/// Assemble the view from the storage
pub fn build_view(
    storage: &crate::storage::Storage,
    range: &stats_api::Range,
    day: time::Date,
    filter: &EventFilter,
) -> Result<DashboardView, crate::admin::AdminError> {
    let overview = stats_api::build_overview(storage)?;
    let hourly = stats_api::build_hourly(storage, day)?;
    let daily = stats_api::build_daily(storage, range)?;
    let detail = stats_api::build_detail(storage, range)?;
    let visitors = stats_api::build_visitors(storage, filter, 1, 10)?;
    let entries = storage
        .list_domains_by_pool(crate::storage::DomainPool::Entry)?
        .into_iter()
        .map(|d| d.root_domain)
        .collect();
    Ok(DashboardView {
        today: overview.today,
        from: daily.from,
        to: daily.to,
        timezone: overview.timezone,
        cards: overview.cards,
        hours: hourly.hours,
        days: daily.days,
        detail_total: detail.total,
        visitors,
        entries,
        filter: filter.clone(),
    })
}
