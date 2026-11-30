//! HTML of the visit statistics page. Same frame, cards, tables and empty states as the other
//! pages; the only new pieces are the people / all / crawlers switch and the numeric cells.
//!
//! Every number is written three times (people, all, crawlers) and CSS shows the one that
//! matches `data-mode` on `#stats-root`, so switching needs no request. The script in
//! `assets/admin.js` (`initStats`) sets the mode, re-sorts the short-link table and applies the
//! category filter.

use crate::admin::handlers::CategoryView;
use crate::admin::stats::StatsView;
use crate::admin::templates::esc;
use crate::storage::{Bucket, PeriodStats};

fn count_cell(b: &Bucket) -> String {
    format!(
        "<td class=\"num\"><span class=\"m-human\">{}</span><span class=\"m-all\">{}</span><span class=\"m-bot\">{}</span><small class=\"sub uv m-human\">访客 {}</small></td>",
        b.human,
        b.total(),
        b.bot,
        b.visitors
    )
}

fn period_cells(s: &PeriodStats) -> String {
    [&s.today, &s.yesterday, &s.last_7_days, &s.last_30_days]
        .into_iter()
        .map(count_cell)
        .collect()
}

const PERIOD_HEADS: &str = "<th class=\"num\">今日</th><th class=\"num\">昨天</th><th class=\"num\">近 7 天</th><th class=\"num\">近 30 天</th>";

fn mode_switch(today: &str, timezone: &str) -> String {
    format!(
        "<div class=\"page-toolbar\"><label class=\"page-toolbar-label\" id=\"stats-mode-label\">显示</label>\
         <div class=\"seg\" role=\"group\" aria-labelledby=\"stats-mode-label\">\
         <button type=\"button\" class=\"seg-btn\" data-mode=\"human\" aria-pressed=\"true\">真人</button>\
         <button type=\"button\" class=\"seg-btn\" data-mode=\"all\" aria-pressed=\"false\">全部</button>\
         <button type=\"button\" class=\"seg-btn\" data-mode=\"bot\" aria-pressed=\"false\">蜘蛛</button></div>\
         <span class=\"page-toolbar-spacer\"></span><span class=\"page-toolbar-sub\">今天是 {}（{}）</span></div>",
        esc(today),
        esc(timezone)
    )
}

fn entries_card(view: &StatsView) -> String {
    let mut html = format!(
        "<section class=\"card\" id=\"stats-entries\"><div class=\"card-header\"><h3 class=\"card-title\">按入口域名<span class=\"card-sub\">共 {} 个入口</span></h3></div>",
        view.entries.len()
    );
    if view.entries.is_empty() {
        html.push_str("<div class=\"card-body\"><div class=\"empty-state\"><div class=\"empty-state-icon\"><svg class=\"icon\"><use href=\"#icon-inbox\"/></svg></div><div class=\"empty-state-title\">还没有入口域名</div><div class=\"empty-state-text\">到域名池添加入口域名，再建短链，访问数据会按入口域名汇总在这里。</div></div></div></section>");
        return html;
    }
    html.push_str(&format!(
        "<div class=\"card-body p-0 table-wrap\"><table class=\"table\"><thead><tr><th>入口域名</th>{}</tr></thead><tbody>",
        PERIOD_HEADS
    ));
    for row in &view.entries {
        let left = if row.in_pool {
            ""
        } else {
            " <span class=\"badge bg-secondary-lt\">已移出入口池</span>"
        };
        html.push_str(&format!(
            "<tr><td class=\"nowrap\"><code class=\"cell-name\">{}</code>{}</td>{}</tr>",
            esc(&row.entry_domain),
            left,
            period_cells(&row.stats)
        ));
    }
    html.push_str(&format!(
        "</tbody><tfoot><tr><td>合计</td>{}</tr></tfoot></table></div></section>",
        period_cells(&view.entries_total)
    ));
    html
}

/// The search box in the header of the short-link card. It looks at the name, the short code,
/// the entry address and the target address; the filtering is in `assets/admin.js`
/// (`initStatsSearch`), the page only provides the field and the clear button.
const STATS_SEARCH_BOX: &str = r##"<div class="input-group stats-search"><span class="input-group-text" aria-hidden="true"><svg class="icon"><use href="#icon-search"/></svg></span><input type="search" id="stats-search" class="form-control" placeholder="搜索名称、短码、入口或目标网址" aria-label="搜索短链" aria-keyshortcuts="/" autocomplete="off" spellcheck="false" enterkeyhint="search"><button type="button" class="stats-search-clear" id="stats-search-clear" aria-label="清除搜索" title="清除搜索（Esc）" hidden><svg class="icon"><use href="#icon-x"/></svg></button></div>"##;

/// Shown in place of the table while the search matches no short link
const STATS_SEARCH_EMPTY: &str = r##"<div class="card-body" id="stats-empty" hidden><div class="empty-state"><div class="empty-state-icon"><svg class="icon"><use href="#icon-search"/></svg></div><div class="empty-state-title">没有匹配的短链</div><div class="empty-state-text">换个关键词试试，或点 × 清除搜索。</div></div></div>"##;

fn urls_card(view: &StatsView, categories: &[CategoryView], current: Option<i64>) -> String {
    let search = if view.urls.is_empty() {
        ""
    } else {
        STATS_SEARCH_BOX
    };
    let mut options = format!(
        "<option value=\"\"{}>全部分类</option>",
        if current.is_none() { " selected" } else { "" }
    );
    for c in categories {
        options.push_str(&format!(
            "<option value=\"{}\"{}>{}</option>",
            c.id,
            if current == Some(c.id) {
                " selected"
            } else {
                ""
            },
            esc(&c.name)
        ));
    }
    let mut html = format!(
        "<section class=\"card\" id=\"stats-urls\"><div class=\"card-header\"><h3 class=\"card-title\">按短链<span class=\"card-sub\" id=\"stats-count\">共 {} 条，按近 30 天倒序</span></h3>\
         <div class=\"card-actions\">{search}<label class=\"page-toolbar-label\" for=\"stats-category\">分类筛选：</label><select id=\"stats-category\" class=\"form-select\" style=\"width:auto;max-width:200px\">{}</select></div></div>",
        view.urls.len(),
        options
    );
    if view.urls.is_empty() {
        let text = if current.is_some() {
            "这个分类下还没有短链。"
        } else {
            "到短链页建第一条，访问数据会按短链汇总在这里。"
        };
        html.push_str(&format!(
            "<div class=\"card-body\"><div class=\"empty-state\"><div class=\"empty-state-icon\"><svg class=\"icon\"><use href=\"#icon-link-off\"/></svg></div><div class=\"empty-state-title\">还没有短链</div><div class=\"empty-state-text\">{}</div></div></div></section>",
            text
        ));
        return html;
    }
    html.push_str(&format!(
        "<div class=\"card-body p-0 table-wrap\"><table class=\"table\"><thead><tr><th>名称</th><th class=\"col-addr\">入口地址</th>{}</tr></thead><tbody>",
        PERIOD_HEADS
    ));
    for (i, row) in view.urls.iter().enumerate() {
        let last30 = &row.stats.last_30_days;
        html.push_str(&format!(
            "<tr data-i=\"{i}\" data-human30=\"{h}\" data-all30=\"{t}\" data-bot30=\"{b}\" data-name=\"{name}\" data-code=\"{code}\" data-entry=\"{addr}\" data-target=\"{target}\"><td><strong>{name}</strong><span class=\"cell-target\" title=\"{target}\">{target}</span><span class=\"addr-m\">{addr}</span></td><td class=\"nowrap col-addr\"><code class=\"cell-name\">{addr}</code></td>{cells}</tr>",
            i = i,
            h = last30.human,
            t = last30.total(),
            b = last30.bot,
            name = esc(&row.name),
            code = esc(row.short_code.as_deref().unwrap_or("")),
            target = esc(&row.target_url),
            addr = esc(row.short_url.as_deref().unwrap_or(&row.entry_domain)),
            cells = period_cells(&row.stats)
        ));
    }
    html.push_str("</tbody></table></div>");
    html.push_str(STATS_SEARCH_EMPTY);
    html.push_str("</section>");
    html
}

pub fn stats_body(view: &StatsView, categories: &[CategoryView], current: Option<i64>) -> String {
    let mut html = mode_switch(&view.days.today, &view.timezone);
    html.push_str("<div id=\"stats-root\" data-mode=\"human\">");
    if view.entries_total.last_30_days.total() == 0 {
        html.push_str("<div class=\"alert alert-info\"><svg class=\"icon alert-icon\"><use href=\"#icon-info-circle\"/></svg><div class=\"alert-content\">近 30 天还没有有效访问。有人打开入口域名上的短链后，这里就会出现数字。</div></div>");
    }
    html.push_str(&entries_card(view));
    html.push_str(&urls_card(view, categories, current));
    html.push_str(&format!(
        "<div class=\"stats-note\"><p class=\"sub\">口径：近 7 天、近 30 天都包含今天，是从今天往前数 7 天、30 天；日期按 {} 切分。只统计入口域名上返回了跳转的访问，中转页、出口页、不存在的短码、后台和静态资源都不计。</p>\
         <p class=\"sub\">蜘蛛按 User-Agent 识别，不可能百分之百准确。访客按 IP 加 User-Agent 每天去重，近 7 天、近 30 天是每天的访客数加起来，同一个人在不同的日子会分别计一次。</p></div></div>",
        esc(&view.timezone)
    ));
    html
}
