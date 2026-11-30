//! Server-rendered HTML of the admin pages. All text is Chinese. Every value that comes from
//! the database or the request goes through `esc` before it reaches the page.

use crate::admin::handlers::{CategoryView, DomainView, UrlView};
use crate::admin::plugins::{CloudflareConfigView, CloudflareDomainView, MonitorJob};
use crate::storage::{MonitorCheck, SwitchesRecord};

// Official Tabler assets (vendor)
pub const TABLER_CSS: &str = include_str!("assets/vendor/tabler/tabler.min.css");
pub const TABLER_JS: &str = include_str!("assets/vendor/tabler/tabler.min.js");
pub const TABLER_ICONS_SPRITE: &str = include_str!("assets/vendor/tabler/tabler-icons-sprite.svg");

// Custom admin assets
pub const ADMIN_CSS: &str = include_str!("assets/admin.css");
pub const ADMIN_JS: &str = include_str!("assets/admin.js");

/// Escape text for HTML content and attribute values
pub fn esc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

const MENU: [(&str, &str, &str, &str); 7] = [
    ("dashboard", "/admin/dashboard", "概览", "layout-dashboard"),
    ("domains", "/admin/domains", "域名池", "world"),
    ("urls", "/admin/urls", "短链", "link"),
    ("categories", "/admin/categories", "分类", "folder"),
    ("switches", "/admin/switches", "全局开关", "toggle-left"),
    ("monitor", "/admin/monitor", "拨测监测", "activity"),
    ("cloudflare", "/admin/cloudflare", "Cloudflare", "cloud"),
];

/// The page frame: left menu, title bar, content
pub fn layout(title: &str, active: &str, user: &str, body: &str) -> String {
    let mut menu = String::new();
    for (key, href, label, icon) in MENU {
        let active_class = if key == active { " active" } else { "" };
        menu.push_str(&format!(
            "<li class=\"nav-item\"><a class=\"nav-link{}\" href=\"{}\">\
             <span class=\"nav-link-icon d-md-none d-lg-inline-block\">\
             <svg class=\"icon\"><use href=\"#icon-{}\"/></svg>\
             </span><span class=\"nav-link-title\">{}</span></a></li>",
            active_class, href, icon, label
        ));
    }
    format!(
        r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{title} - 多跳跳转后台</title>
<link rel="stylesheet" href="/admin/static/tabler.css">
<link rel="stylesheet" href="/admin/static/admin.css">
</head>
<body data-page="{active}">
<div style="display:none">{icons_sprite}</div>
<aside class="navbar navbar-vertical navbar-expand-lg navbar-dark">
<div class="container-fluid">
<button class="navbar-toggler" type="button" data-bs-toggle="collapse" data-bs-target="#navbar-menu">
<span class="navbar-toggler-icon"></span>
</button>
<h1 class="navbar-brand navbar-brand-autodark">
<a href="/admin/dashboard">多跳跳转</a>
</h1>
<div class="collapse navbar-collapse" id="navbar-menu">
<ul class="navbar-nav pt-lg-3">
{menu}
</ul>
</div>
<div class="navbar-footer">
<form method="post" action="/admin/logout" style="margin:0">
<button type="submit" class="btn btn-outline-light w-100">
<svg class="icon"><use href="#icon-logout"/></svg> 退出登录
</button>
</form>
</div>
</div>
</aside>
<div class="page-wrapper">
<div class="page-header d-print-none">
<div class="container-xl">
<div class="row g-2 align-items-center">
<div class="col">
<h2 class="page-title">{title}</h2>
</div>
<div class="col-auto ms-auto">
<span class="text-muted">当前账号：{user}</span>
</div>
</div>
</div>
</div>
<div class="page-body">
<div class="container-xl">
{body}
</div>
</div>
</div>
<div id="toasts" aria-live="polite" aria-atomic="true" style="position:fixed;top:1rem;right:1rem;z-index:1050"></div>
<script src="/admin/static/tabler.js"></script>
<script src="/admin/static/admin.js"></script>
</body>
</html>"##,
        title = esc(title),
        active = esc(active),
        menu = menu,
        user = esc(user),
        body = body,
        icons_sprite = TABLER_ICONS_SPRITE,
    )
}

pub fn login_page(error: Option<&str>) -> String {
    let error_html = match error {
        Some(e) => format!(
            "<div class=\"alert alert-danger\" role=\"alert\">\
             <svg class=\"icon alert-icon\"><use href=\"#icon-alert-circle\"/></svg>\
             <div class=\"alert-content\">{}</div></div>",
            esc(e)
        ),
        None => String::new(),
    };
    format!(
        r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>登录 - 多跳跳转后台</title>
<link rel="stylesheet" href="/admin/static/tabler.css">
<link rel="stylesheet" href="/admin/static/admin.css">
</head>
<body data-page="login">
<div style="display:none">{icons_sprite}</div>
<div class="page page-center">
<div class="container container-tight py-4">
<div class="card card-md">
<div class="card-body">
<h1 class="login-title">多跳跳转后台</h1>
<p class="login-subtitle">请登录管理员账号</p>
{error}
<form method="post" action="/admin/login" novalidate>
<div class="mb-3">
<label class="form-label">用户名</label>
<input type="text" name="username" class="form-control" placeholder="admin" required autofocus autocomplete="username">
</div>
<div class="mb-3">
<label class="form-label">密码</label>
<input type="password" name="password" class="form-control" placeholder="••••••••" required autocomplete="current-password">
</div>
<div class="form-footer">
<button type="submit" class="btn btn-primary w-100">登录</button>
</div>
</form>
</div>
</div>
</div>
</div>
</body>
</html>"##,
        error = error_html,
        icons_sprite = TABLER_ICONS_SPRITE,
    )
}

// ============================================================================
// Small pieces
// ============================================================================

fn pool_label(pool: &str) -> &'static str {
    match pool {
        "entry" => "入口池",
        "transit" => "中转池",
        _ => "出口池",
    }
}

fn exit_mode_label(mode: &str) -> &'static str {
    match mode {
        "nested" => "在出口域名上嵌套打开",
        _ => "直接跳到目标链接",
    }
}

fn override_label(value: &str) -> &'static str {
    match value {
        "on" => "强制开",
        "off" => "强制关",
        _ => "跟随全局",
    }
}

fn color_badge(color: Option<&str>) -> String {
    match color {
        Some("normal") => "<span class=\"badge bg-green-lt\">正常</span>".to_string(),
        Some("yellow") => "<span class=\"badge bg-yellow-lt\">黄色</span>".to_string(),
        Some("red") => "<span class=\"badge bg-red-lt\">红色</span>".to_string(),
        _ => "<span class=\"badge bg-secondary-lt\">未检测</span>".to_string(),
    }
}

fn pooled_badge(pooled: bool) -> String {
    if pooled {
        "<span class=\"badge bg-green-lt\">已入池</span>".to_string()
    } else {
        "<span class=\"badge bg-secondary-lt\">未入池</span> <small style=\"color: #6b7280;\">需要 Cloudflare 接入成功（DNS 和证书都好）后才入池，<a href=\"/admin/cloudflare\">去接入</a></small>"
            .to_string()
    }
}

fn on_off_badge(on: bool) -> String {
    if on {
        "<span class=\"badge bg-green-lt\">开启</span>".to_string()
    } else {
        "<span class=\"badge bg-secondary-lt\">关闭</span>".to_string()
    }
}

fn check_icon(ok: bool) -> &'static str {
    if ok {
        "<svg class=\"icon\" style=\"width: 1em; height: 1em; color: #2d8659;\"><use href=\"#icon-check\"/></svg>"
    } else {
        "<svg class=\"icon\" style=\"width: 1em; height: 1em; color: #dc2626;\"><use href=\"#icon-x\"/></svg>"
    }
}

/// A timestamp the page script turns into local time
fn time_cell(ts: Option<i64>) -> String {
    match ts {
        Some(ts) => format!("<time data-ts=\"{}\">—</time>", ts),
        None => "<span class=\"sub\">从未检测</span>".to_string(),
    }
}

fn copy_button(text: &str) -> String {
    format!(
        "<button type=\"button\" class=\"btn sm\" data-action=\"copy\" data-text=\"{}\">复制</button>",
        esc(text)
    )
}

/// The address people open, with a copy button. A link whose entry is not pooled yet shows the
/// address too, but says it does not open until the entry domain is pooled.
fn short_link_cell(url: &UrlView) -> String {
    let Some(short) = &url.short_url else {
        return "<span class=\"sub\">还没有短码</span>".to_string();
    };
    let mut html = format!(
        "<a href=\"{0}\" target=\"_blank\" rel=\"noopener noreferrer\"><code>{0}</code></a> {1}",
        esc(short),
        copy_button(short)
    );
    if !url.entry_pooled {
        html.push_str(
            "<div class=\"sub\"><span class=\"badge warn\">入口域名未入池</span> 现在还打不开：入口域名需要 Cloudflare 接入成功后才入池</div>",
        );
    }
    for earlier in &url.earlier_short_urls {
        html.push_str(&format!(
            "<div class=\"sub\">换入口前发出的地址（仍然有效）：<code>{}</code></div>",
            esc(earlier)
        ));
    }
    html
}

fn notice_no_entry() -> String {
    "<div class=\"alert alert-warning\" role=\"alert\"><svg class=\"icon alert-icon\"><use href=\"#icon-alert-circle\"/></svg><div class=\"alert-content\">入口池里还没有域名，短链需要选定一个入口域名。请先到<a href=\"/admin/domains\">域名池</a>添加入口域名。</div></div>".to_string()
}

// ============================================================================
// Overview
// ============================================================================

pub struct OverviewData<'a> {
    pub domains: &'a [DomainView],
    pub url_count: usize,
    pub category_count: usize,
    pub switches: &'a SwitchesRecord,
    pub checks: &'a [MonitorCheck],
    pub cloudflare_ready: bool,
}

pub fn dashboard_body(data: &OverviewData) -> String {
    let count = |pool: &str| data.domains.iter().filter(|d| d.pool == pool).count();
    let pooled = |pool: &str| {
        data.domains
            .iter()
            .filter(|d| d.pool == pool && d.pooled)
            .count()
    };
    let mut html = String::new();
    if count("entry") == 0 {
        html.push_str(&notice_no_entry());
    }
    html.push_str("<div class=\"row g-3\">");
    for (pool, label, icon, color) in [
        ("entry", "入口域名", "world", "primary"),
        ("transit", "中转域名", "menu-2", "info"),
        ("exit", "出口域名", "corner-down-right", "success"),
    ] {
        let n = count(pool);
        let p = pooled(pool);
        html.push_str(&format!(
            "<div class=\"col-md-4\"><a href=\"/admin/domains#pool-{pool}\" class=\"card card-sm\" style=\"text-decoration: none; color: inherit;\">\
             <div class=\"card-body\"><div class=\"row align-items-center\">\
             <div class=\"col-auto\"><span class=\"bg-{color} text-white avatar\"><svg class=\"icon\"><use href=\"#icon-{icon}\"/></svg></span></div>\
             <div class=\"col\"><div class=\"font-weight-medium\">{label}</div><div class=\"text-muted text-sm\">已入池 {p} 个</div></div>\
             <div class=\"col-auto\" style=\"font-size: 1.5rem;\"><div class=\"stat-value\">{n}</div></div>\
             </div></div>\
             </a></div>",
            pool = pool,
            label = label,
            icon = icon,
            color = color,
            n = n,
            p = p
        ));
    }
    html.push_str(&format!("<div class=\"col-md-4\"><a href=\"/admin/urls\" class=\"card card-sm\" style=\"text-decoration: none; color: inherit;\">\
                 <div class=\"card-body\"><div class=\"row align-items-center\">\
                 <div class=\"col-auto\"><span class=\"bg-primary text-white avatar\"><svg class=\"icon\"><use href=\"#icon-link\"/></svg></span></div>\
                 <div class=\"col\"><div class=\"font-weight-medium\">短链</div><div class=\"text-muted text-sm\">全部短链</div></div>\
                 <div class=\"col-auto\" style=\"font-size: 1.5rem;\"><div class=\"stat-value\">{}</div></div>\
                 </div></div>\
                 </a></div>", data.url_count));
    html.push_str(&format!("<div class=\"col-md-4\"><a href=\"/admin/categories\" class=\"card card-sm\" style=\"text-decoration: none; color: inherit;\">\
                 <div class=\"card-body\"><div class=\"row align-items-center\">\
                 <div class=\"col-auto\"><span class=\"bg-success text-white avatar\"><svg class=\"icon\"><use href=\"#icon-folder\"/></svg></span></div>\
                 <div class=\"col\"><div class=\"font-weight-medium\">分类</div><div class=\"text-muted text-sm\">全部分类</div></div>\
                 <div class=\"col-auto\" style=\"font-size: 1.5rem;\"><div class=\"stat-value\">{}</div></div>\
                 </div></div>\
                 </a></div></div>", data.category_count));

    let s = data.switches;
    html.push_str(&format!(
        "<div class=\"card\"><div class=\"card-header\"><h3>全局开关</h3><a href=\"/admin/switches\" class=\"btn btn-sm btn-secondary\">去修改</a></div>\
         <div class=\"card-body\">\
         <div style=\"display: grid; gap: 1rem;\">\
         <div style=\"display: flex; justify-content: space-between; align-items: center;\">\
         <div><strong>调度开关</strong><br><small style=\"color: #6b7280;\">{}　默认的 0.5 秒停留页</small></div>\
         <div>{}</div>\
         </div>\
         <div style=\"display: flex; justify-content: space-between; align-items: center;\">\
         <div><strong>中转页面开关</strong><br><small style=\"color: #6b7280;\">黄色和红色域名的抽取状态</small></div>\
         <div>{}</div>\
         </div>\
         <div style=\"display: flex; justify-content: space-between; align-items: center;\">\
         <div><strong>出口页面开关</strong><br><small style=\"color: #6b7280;\">出口页面的显示状态</small></div>\
         <div>{}</div>\
         </div>\
         </div>\
         </div></div>",
        if s.dispatch { "黄色和红色域名也参与抽取" } else { "黄色和红色域名退出抽取" },
        on_off_badge(s.dispatch),
        on_off_badge(s.transit_page),
        on_off_badge(s.exit_page),
    ));

    html.push_str(
        "<div class=\"card\"><div class=\"card-header\"><h3>最近监测结果</h3><a href=\"/admin/monitor\" class=\"btn btn-sm btn-secondary\">去拨测监测</a></div>\
         <div class=\"card-body card-table\">",
    );
    html.push_str(&checks_table(
        data.checks,
        "还没有检测记录。到拨测监测页点「立即检测一次」。",
    ));
    html.push_str("</div></div>");

    html.push_str(&format!(
        "<div class=\"card\"><div class=\"card-header\"><h3>Cloudflare 接入</h3><a href=\"/admin/cloudflare\" class=\"btn btn-sm btn-secondary\">去查看</a></div>\
         <div class=\"card-body\">{}</div></div>",
        if data.cloudflare_ready {
            "<div class=\"alert alert-success\"><svg class=\"icon alert-icon\"><use href=\"#icon-check\"/></svg><div class=\"alert-content\">环境变量已配置完整，可以接入新域名。</div></div>"
        } else {
            "<div class=\"alert alert-warning\"><svg class=\"icon alert-icon\"><use href=\"#icon-alert-circle\"/></svg><div class=\"alert-content\">环境变量还没有配置完整，暂时不能接入新域名。</div></div>"
        }
    ));
    html
}

fn checks_table(checks: &[MonitorCheck], empty: &str) -> String {
    if checks.is_empty() {
        return format!("<div class=\"empty\"><div class=\"empty-icon\"><svg class=\"icon\"><use href=\"#icon-inbox\"/></svg></div><div class=\"empty-title\">暂无数据</div><div class=\"empty-description\">{}</div></div>", esc(empty));
    }
    let mut html = String::from(
        "<table class=\"table table-vcenter table-nowrap\">\
         <thead>\
         <tr><th>时间</th><th>根域名</th><th>结果</th><th>说明</th></tr>\
         </thead>\
         <tbody>",
    );
    for c in checks {
        let result = if c.ok {
            color_badge(c.color.as_deref())
        } else {
            "<span class=\"badge bg-red-lt\">检测失败</span>".to_string()
        };
        html.push_str(&format!(
            "<tr><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
            time_cell(Some(c.checked_at)),
            esc(&c.root_domain),
            result,
            esc(&c.message)
        ));
    }
    html.push_str("</tbody></table>");
    html
}

// ============================================================================
// Domain pools
// ============================================================================

pub fn domains_body(domains: &[DomainView]) -> String {
    let mut html = String::from(
        r##"<div class="alert alert-info"><svg class="icon alert-icon"><use href="#icon-info-circle"/></svg><div class="alert-content">新添加的域名先处于「未入池」，不会被抽取。到 <a href="/admin/cloudflare">Cloudflare</a> 页接入 DNS 和证书成功后才会入池。</div></div>
<div class="card">
<div class="card-header"><h3>添加域名</h3></div>
<div class="card-body">
<ul class="nav nav-tabs" role="tablist">
<li class="nav-item"><a class="nav-link active" data-tab="single" role="tab">添加单个</a></li>
<li class="nav-item"><a class="nav-link" data-tab="batch" role="tab">批量粘贴添加</a></li>
</ul>
</div>
<div class="tab-pane active" data-pane="single" role="tabpanel">
<div class="card-body">
<form id="domain-form" novalidate>
<div style="display: grid; grid-template-columns: 1fr 1fr; gap: 1.5rem;">
<div class="form-group"><label class="form-label">域名池<span class="form-required">*</span></label><select id="d-pool" name="pool" class="form-select"><option value="entry">入口池</option><option value="transit">中转池</option><option value="exit">出口池</option></select></div>
<div class="form-group"><label class="form-label">根域名<span class="form-required">*</span></label><input type="text" id="d-root" name="root_domain" class="form-control" placeholder="例如 example.com" autocomplete="off"><div class="form-feedback"></div></div>
<div class="form-group" data-entry-only style="display: none;"><label class="form-label">入口前缀<span class="form-required">*</span></label><input type="text" id="d-prefix" name="prefix" class="form-control" placeholder="例如 go" autocomplete="off"><div class="form-hint">入口地址是「前缀.根域名」，添加后前缀不能改。</div><div class="form-feedback"></div></div>
<div class="form-group"><label class="form-label">备注</label><input type="text" id="d-note" name="note" class="form-control" autocomplete="off"></div>
</div>
<div style="display: flex; gap: 0.75rem;"><button type="submit" class="btn btn-primary">添加</button></div>
</form>
</div>
</div>
<div class="tab-pane" data-pane="batch" role="tabpanel" hidden>
<div class="card-body">
<form id="batch-form" novalidate>
<div style="display: grid; gap: 1.5rem;">
<div class="form-group"><label class="form-label">域名池<span class="form-required">*</span></label><select id="b-pool" name="pool" class="form-select"><option value="entry">入口池</option><option value="transit">中转池</option><option value="exit">出口池</option></select></div>
<div class="form-group" data-entry-only style="display: none;"><label class="form-label">默认入口前缀</label><input type="text" id="b-prefix" name="prefix" class="form-control" placeholder="例如 go" autocomplete="off"><div class="form-hint">某一行没写前缀时用它。</div></div>
<div class="form-group"><label class="form-label">域名列表<span class="form-required">*</span></label><textarea id="b-text" name="text" class="form-control" placeholder="每行一个，例如：&#10;a.example.com&#10;b.example.com&#10;入口池可以写成：根域名 前缀 备注"></textarea><div class="form-hint">每行一个域名。同一行里的根域名、前缀、备注用空格、逗号或制表符分开。每一行单独判断，写错的行不影响其他行。</div><div class="form-feedback"></div></div>
</div>
<div style="display: flex; gap: 0.75rem;"><button type="submit" class="btn btn-primary">批量添加</button></div>
<div id="batch-result"></div>
</form>
</div>
</div>
</div>
"##,
    );

    for pool in ["entry", "transit", "exit"] {
        let rows: Vec<&DomainView> = domains.iter().filter(|d| d.pool == pool).collect();
        html.push_str(&format!(
            "<section class=\"card\" id=\"pool-{pool}\" data-pool=\"{pool}\"><div class=\"card-header\" style=\"display: flex; justify-content: space-between; align-items: center;\"><div><h3 style=\"margin: 0;\">{label}</h3><small style=\"color: #6b7280;\">共 {n} 个，已入池 {p} 个</small></div>\
             <div style=\"display: flex; gap: 0.75rem;\"><button type=\"button\" class=\"btn btn-sm btn-danger\" data-action=\"delete-selected\"><svg class=\"icon\"><use href=\"#icon-trash\"/></svg>删除选中</button></div></div>",
            pool = pool,
            label = pool_label(pool),
            n = rows.len(),
            p = rows.iter().filter(|d| d.pooled).count()
        ));
        if rows.is_empty() {
            html.push_str("<div class=\"card-body\"><div class=\"empty\"><div class=\"empty-icon\">🗂️</div><div class=\"empty-title\">暂无域名</div><div class=\"empty-description\">这个池里还没有域名。</div></div></div></section>");
            continue;
        }
        html.push_str("<div class=\"card-body card-table\"><table class=\"table table-vcenter table-nowrap\"><thead><tr><th style=\"width: 40px;\"><input type=\"checkbox\" data-action=\"select-all\" aria-label=\"全选\" class=\"form-check-input\"></th><th>根域名</th>");
        if pool == "entry" {
            html.push_str("<th>入口地址</th>");
        }
        html.push_str("<th>备注</th><th>入池状态</th><th>监测状态</th><th>上次检测</th><th style=\"width: 150px;\">操作</th></tr></thead><tbody>");
        for d in rows {
            let entry_cell = if pool == "entry" {
                format!(
                    "<td><code>{}.{}</code></td>",
                    esc(d.prefix.as_deref().unwrap_or("")),
                    esc(&d.root_domain)
                )
            } else {
                String::new()
            };
            let reason = d
                .reason
                .as_deref()
                .map(|r| {
                    format!(
                        "<div style=\"font-size: 0.75rem; color: #6b7280;\">{}</div>",
                        esc(r)
                    )
                })
                .unwrap_or_default();
            html.push_str(&format!(
                "<tr data-domain=\"{dom}\" data-note=\"{note_attr}\"><td><input type=\"checkbox\" class=\"row-check form-check-input\" value=\"{dom}\" aria-label=\"选择 {dom}\"></td><td><code>{dom}</code></td>{entry}<td>{note}</td><td>{pooled}</td><td>{color}{reason}</td><td>{time}</td>\
                 <td><div style=\"display: flex; gap: 0.5rem; flex-wrap: wrap;\"><button type=\"button\" class=\"btn btn-sm btn-secondary\" data-action=\"edit-note\"><svg class=\"icon\"><use href=\"#icon-edit\"/></svg>编辑</button><button type=\"button\" class=\"btn btn-sm btn-danger\" data-action=\"delete-domain\"><svg class=\"icon\"><use href=\"#icon-trash\"/></svg>删除</button></div></td></tr>",
                dom = esc(&d.root_domain),
                note_attr = esc(d.note.as_deref().unwrap_or("")),
                entry = entry_cell,
                note = esc(d.note.as_deref().unwrap_or("")),
                pooled = pooled_badge(d.pooled),
                color = color_badge(d.color.as_deref()),
                reason = reason,
                time = time_cell(d.last_checked),
            ));
        }
        html.push_str("</tbody></table></div></section>");
    }
    html
}

// ============================================================================
// Short links
// ============================================================================

pub fn urls_body(urls: &[UrlView], categories: &[CategoryView], current: Option<i64>) -> String {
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
        "<div class=\"toolbar\"><a class=\"btn primary\" href=\"/admin/urls/new\"><svg class=\"icon\"><use href=\"#icon-plus\"/></svg>新建短链</a>\
         <label for=\"category-filter\">分类：</label><select id=\"category-filter\" class=\"form-select\" style=\"width:auto\">{}</select>\
         <span class=\"spacer\"></span><span class=\"sub\">共 {} 条</span></div>",
        options,
        urls.len()
    );
    html.push_str("<div class=\"card\">");
    if urls.is_empty() {
        html.push_str("<div class=\"empty\">还没有短链。点上面的「新建短链」。</div></div>");
        return html;
    }
    html.push_str("<div class=\"table-wrap\"><table><thead><tr><th>名称</th><th>最终访问地址</th><th>目标链接</th><th>中转层数</th><th>出口方式</th><th>中转页 / 出口页</th><th>分类</th><th>操作</th></tr></thead><tbody>");
    for u in urls {
        let cats = if u.categories.is_empty() {
            "<span class=\"sub\">未分类</span>".to_string()
        } else {
            u.categories
                .iter()
                .map(|c| {
                    format!(
                        "<a href=\"/admin/categories/{}\">{}</a>",
                        c.id,
                        esc(&c.name)
                    )
                })
                .collect::<Vec<_>>()
                .join("、")
        };
        let note = u
            .note
            .as_deref()
            .map(|n| format!("<div class=\"sub\">{}</div>", esc(n)))
            .unwrap_or_default();
        html.push_str(&format!(
            "<tr data-id=\"{id}\" data-name=\"{name_attr}\"><td>{name}{note}</td><td>{short}</td><td><a href=\"{link}\" target=\"_blank\" rel=\"noopener noreferrer\">{link}</a></td><td>{layers}</td><td>{mode}</td><td>{tp} / {ep}</td><td>{cats}</td>\
             <td class=\"actions\"><a class=\"btn sm\" href=\"/admin/urls/{id}/edit\"><svg class=\"icon\"><use href=\"#icon-edit\"/></svg>编辑</a><button type=\"button\" class=\"btn sm danger\" data-action=\"delete-url\"><svg class=\"icon\"><use href=\"#icon-trash\"/></svg>删除</button></td></tr>",
            id = u.id,
            name_attr = esc(&u.name),
            name = esc(&u.name),
            note = note,
            short = short_link_cell(u),
            link = esc(&u.link),
            layers = u.transit_layers,
            mode = exit_mode_label(&u.exit_mode),
            tp = override_label(&u.transit_page_override),
            ep = override_label(&u.exit_page_override),
            cats = cats,
        ));
    }
    html.push_str("</tbody></table></div></div>");
    html
}

fn select_options(options: &[(&str, &str)], selected: &str) -> String {
    options
        .iter()
        .map(|(value, label)| {
            format!(
                "<option value=\"{}\"{}>{}</option>",
                value,
                if *value == selected { " selected" } else { "" },
                label
            )
        })
        .collect()
}

/// The create and edit form of a short link. `url` is the link being edited.
pub fn url_form_body(
    url: Option<&UrlView>,
    entries: &[(String, bool)],
    categories: &[CategoryView],
) -> String {
    let mut html = String::new();
    if entries.is_empty() {
        html.push_str(&notice_no_entry());
    }
    let id_attr = url.map(|u| u.id.to_string()).unwrap_or_default();
    let selected_entry = url.map(|u| u.entry_domain.as_str()).unwrap_or("");
    let mut entry_options = String::from("<option value=\"\">请选择入口域名</option>");
    let mut known = false;
    for (host, pooled) in entries {
        known |= host == selected_entry;
        entry_options.push_str(&format!(
            "<option value=\"{h}\"{sel}>{h}{tag}</option>",
            h = esc(host),
            sel = if host == selected_entry {
                " selected"
            } else {
                ""
            },
            tag = if *pooled { "" } else { "（未入池）" }
        ));
    }
    if !selected_entry.is_empty() && !known {
        // the entry domain was deleted from the pool after the link was made
        entry_options.push_str(&format!(
            "<option value=\"{h}\" selected>{h}（已不在入口池）</option>",
            h = esc(selected_entry)
        ));
    }
    let mut category_checks = String::new();
    for c in categories {
        let checked = url
            .map(|u| u.categories.iter().any(|x| x.id == c.id))
            .unwrap_or(false);
        category_checks.push_str(&format!(
            "<label><input type=\"checkbox\" name=\"categories\" value=\"{}\"{}> {}</label>",
            c.id,
            if checked { " checked" } else { "" },
            esc(&c.name)
        ));
    }
    if category_checks.is_empty() {
        category_checks = "<span class=\"sub\">还没有分类，可以到<a href=\"/admin/categories\">分类</a>页新建。不选分类也可以。</span>".to_string();
    }
    let short_preview = match url {
        Some(u) => short_link_cell(u),
        None => "创建后显示：由系统发出短码，地址是「前缀.入口域名/短码」".to_string(),
    };
    let v = |f: fn(&UrlView) -> String| url.map(f).unwrap_or_default();
    html.push_str(&format!(
        r##"<div class="card">
<form id="url-form" novalidate data-id="{id}">
<div class="form-grid">
<div class="field"><label for="u-name">名称<span class="req">*</span></label><input type="text" id="u-name" name="name" value="{name}" autocomplete="off"><div class="error"></div></div>
<div class="field"><label for="u-link">目标链接<span class="req">*</span></label><input type="text" id="u-link" name="link" value="{link}" placeholder="https://example.com/page" autocomplete="off"><div class="error"></div></div>
<div class="field wide"><label for="u-note">备注</label><input type="text" id="u-note" name="note" value="{note}" autocomplete="off"></div>
<div class="field"><label for="u-entry">入口域名<span class="req">*</span></label><select id="u-entry" name="entry_domain">{entry_options}</select><div class="hint">短链的对外地址用这个入口，创建后不会被抽取改写。</div><div class="error"></div></div>
<div class="field wide"><label>最终访问地址</label><div class="preview" id="short-preview">{short_preview}</div><div class="hint">短码由系统在创建时随机发出，之后不会变。改入口域名时，会在新入口下再发一个短码，原来发出的地址继续有效。</div></div>
<div class="field"><label for="u-layers">中转层数</label><input type="number" id="u-layers" name="transit_layers" min="0" step="1" value="{layers}"><div class="hint">默认 2，最少 0。0 表示入口之后直接到出口。</div><div class="error"></div></div>
<div class="field"><label for="u-exit">出口方式</label><select id="u-exit" name="exit_mode">{exit_options}</select></div>
<div class="field"><label for="u-tp">中转页面</label><select id="u-tp" name="transit_page_override">{tp_options}</select><div class="hint">跟随全局，或这条短链单独强制开、强制关 0.5 秒停留页。</div></div>
<div class="field"><label for="u-ep">出口页面</label><select id="u-ep" name="exit_page_override">{ep_options}</select></div>
<div class="field wide"><label>分类</label><div class="checks">{category_checks}</div></div>
</div>
<div class="form-actions"><button type="submit" class="btn primary"><svg class="icon"><use href="#icon-device-floppy"/></svg>{submit}</button><a class="btn" href="/admin/urls"><svg class="icon"><use href="#icon-arrow-left"/></svg>取消</a></div>
</form>
</div>"##,
        id = esc(&id_attr),
        name = esc(&v(|u| u.name.clone())),
        link = esc(&v(|u| u.link.clone())),
        note = esc(&v(|u| u.note.clone().unwrap_or_default())),
        short_preview = short_preview,
        layers = url.map(|u| u.transit_layers).unwrap_or(2),
        entry_options = entry_options,
        exit_options = select_options(
            &[("direct", "直接跳到目标链接"), ("nested", "在出口域名上嵌套打开")],
            url.map(|u| u.exit_mode.as_str()).unwrap_or("direct"),
        ),
        tp_options = select_options(
            &[("follow", "跟随全局"), ("on", "强制开"), ("off", "强制关")],
            url.map(|u| u.transit_page_override.as_str()).unwrap_or("follow"),
        ),
        ep_options = select_options(
            &[("follow", "跟随全局"), ("on", "强制开"), ("off", "强制关")],
            url.map(|u| u.exit_page_override.as_str()).unwrap_or("follow"),
        ),
        category_checks = category_checks,
        submit = if url.is_some() { "保存修改" } else { "创建短链" },
    ));
    html
}

// ============================================================================
// Categories
// ============================================================================

pub fn categories_body(categories: &[CategoryView]) -> String {
    let mut html = String::from(
        r##"<div class="card">
<h2>新建分类</h2>
<form id="category-form" novalidate>
<div class="form-grid">
<div class="field"><label for="c-name">名称<span class="req">*</span></label><input type="text" id="c-name" name="name" autocomplete="off"><div class="error"></div></div>
<div class="field"><label for="c-note">备注</label><input type="text" id="c-note" name="note" autocomplete="off"></div>
</div>
<div class="form-actions"><button type="submit" class="btn primary"><svg class="icon"><use href="#icon-plus"/></svg>新建</button></div>
</form>
</div>
"##,
    );
    html.push_str("<div class=\"card\"><h2>全部分类 <span class=\"count\">共 ");
    html.push_str(&categories.len().to_string());
    html.push_str(" 个</span></h2>");
    if categories.is_empty() {
        html.push_str("<div class=\"empty\">还没有分类。一条短链可以不选分类，也可以同时放进多个分类。</div></div>");
    } else {
        html.push_str("<div class=\"table-wrap\"><table><thead><tr><th>名称</th><th>备注</th><th>短链数</th><th>操作</th></tr></thead><tbody>");
        for c in categories {
            html.push_str(&format!(
                "<tr data-id=\"{id}\" data-name=\"{name}\" data-note=\"{note}\"><td><a href=\"/admin/categories/{id}\">{name}</a></td><td>{note}</td><td>{count}</td>\
                 <td class=\"actions\"><a class=\"btn sm\" href=\"/admin/categories/{id}\"><svg class=\"icon\"><use href=\"#icon-file-text\"/></svg>查看</a><button type=\"button\" class=\"btn sm\" data-action=\"edit-category\"><svg class=\"icon\"><use href=\"#icon-edit\"/></svg>编辑</button><button type=\"button\" class=\"btn sm danger\" data-action=\"delete-category\"><svg class=\"icon\"><use href=\"#icon-trash\"/></svg>删除</button></td></tr>",
                id = c.id,
                name = esc(&c.name),
                note = esc(c.note.as_deref().unwrap_or("")),
                count = c.url_count,
            ));
        }
        html.push_str("</tbody></table></div></div>");
    }
    html.push_str(
        r##"<dialog id="category-dialog"><form id="category-edit-form" novalidate>
<h3>编辑分类</h3>
<input type="hidden" name="id">
<div class="field"><label for="ce-name">名称<span class="req">*</span></label><input type="text" id="ce-name" name="name" autocomplete="off"><div class="error"></div></div>
<div class="field" style="margin-top:12px"><label for="ce-note">备注</label><input type="text" id="ce-note" name="note" autocomplete="off"></div>
<div class="form-actions"><button type="submit" class="btn primary"><svg class="icon"><use href="#icon-device-floppy"/></svg>保存</button><button type="button" class="btn" data-action="close-dialog"><svg class="icon"><use href="#icon-arrow-left"/></svg>取消</button></div>
</form></dialog>"##,
    );
    html
}

pub fn category_detail_body(category: &CategoryView, urls: &[UrlView]) -> String {
    let mut html = format!(
        "<div class=\"toolbar\"><a href=\"/admin/categories\">← 返回分类列表</a></div>\
         <div class=\"card\"><div class=\"head\"><h2>{} <span class=\"count\">共 {} 条短链</span></h2><a class=\"btn sm\" href=\"/admin/urls?category={}\">在短链页管理</a></div>",
        esc(&category.name),
        urls.len(),
        category.id
    );
    if let Some(note) = &category.note {
        html.push_str(&format!("<p class=\"sub\">{}</p>", esc(note)));
    }
    if urls.is_empty() {
        html.push_str("<div class=\"empty\">这个分类里还没有短链。可以在短链的编辑页勾选这个分类。</div></div>");
        return html;
    }
    html.push_str(&format!(
        "<div class=\"table-wrap\" data-category=\"{}\"><table><thead><tr><th>名称</th><th>最终访问地址</th><th>目标链接</th><th>操作</th></tr></thead><tbody>",
        category.id
    ));
    for u in urls {
        html.push_str(&format!(
            "<tr data-id=\"{id}\" data-name=\"{name}\"><td>{name}</td><td>{short}</td><td><a href=\"{link}\" target=\"_blank\" rel=\"noopener noreferrer\">{link}</a></td>\
             <td class=\"actions\"><a class=\"btn sm\" href=\"/admin/urls/{id}/edit\">编辑</a><button type=\"button\" class=\"btn sm danger\" data-action=\"remove-from-category\">移出分类</button></td></tr>",
            id = u.id,
            name = esc(&u.name),
            short = short_link_cell(u),
            link = esc(&u.link),
        ));
    }
    html.push_str("</tbody></table></div></div>");
    html
}

// ============================================================================
// Switches
// ============================================================================

pub fn switches_body(switches: &SwitchesRecord) -> String {
    let row = |key: &str, title: &str, on: bool, desc: &str| {
        format!(
            "<div class=\"mb-3\"><label class=\"form-check form-switch\">\
             <input class=\"form-check-input\" type=\"checkbox\" name=\"{key}\" data-switch=\"{key}\" aria-label=\"{title}\" aria-checked=\"{on}\" {checked}>\
             <span class=\"form-check-label\"><b>{title}</b><br><small style=\"color: #6b7280;\">{desc}</small></span>\
             </label></div>",
            key = key,
            title = title,
            desc = desc,
            on = on,
            checked = if on { "checked" } else { "" },
        )
    };
    format!(
        "<div class=\"card\"><div class=\"card-body\">{}{}{}</div></div>\
         <div class=\"alert alert-info\"><strong>说明：</strong>三个开关是全局的，三个域名池共用。切换开关立即生效。监测插件只上报颜色，不会自动拨动调度开关；域名恢复正常后开关也停在你设置的位置。</div>",
        row(
            "dispatch",
            "调度开关",
            switches.dispatch,
            "关闭（默认）：黄色和红色域名全部退出抽取。开启：黄色和红色域名继续可以被抽到。正常域名不受影响。已选定的入口和已发出的短链不会被改写。"
        ),
        row(
            "transit_page",
            "中转页面开关",
            switches.transit_page,
            "开启（默认）：每个中转层先显示固定 0.5 秒的页面再继续。关闭：立即跳转。每条短链可以单独强制开或强制关。"
        ),
        row(
            "exit_page",
            "出口页面开关",
            switches.exit_page,
            "开启（默认）：出口先停留 0.5 秒，再跳到目标链接或在出口域名上嵌套。关闭：立即跳转。每条短链可以单独覆盖。"
        ),
    )
}

// ============================================================================
// Monitor plugin
// ============================================================================

pub fn monitor_body(
    key_configured: bool,
    job: &MonitorJob,
    domains: &[DomainView],
    log: &[MonitorCheck],
) -> String {
    let mut html = String::new();
    html.push_str(&format!(
        "<div class=\"card\"><h2>配置</h2><dl class=\"kv\">\
         <dt>监测服务</dt><dd>拨测官方接口（HTTP、污染、劫持三项探测）</dd>\
         <dt>接口密钥</dt><dd>{key}　<span class=\"sub\">环境变量 BOCE_API_KEY，只从环境读取，不会显示也不会保存到页面</span></dd>\
         <dt>探测范围</dt><dd>三个池里的根域名。前缀跟随根域名的颜色。</dd>\
         <dt>颜色规则</dt><dd>不到三分之二的省打不开：正常；达到三分之二但不是全部：黄色，建议处理；全部打不开：红色，立即处理。</dd>\
         <dt>对调度的影响</dt><dd>只上报颜色和原因，不会拨动调度开关。能不能抽取由<a href=\"/admin/switches\">调度开关</a>决定。</dd></dl>{missing}</div>",
        key = if key_configured {
            "<span class=\"badge ok\">已配置</span>"
        } else {
            "<span class=\"badge bad\">未配置</span>"
        },
        missing = if key_configured {
            ""
        } else {
            "<div class=\"notice warn\" style=\"margin-top:12px\">还没有配置接口密钥，现在不能检测。请在服务的环境变量里设置 BOCE_API_KEY，重启服务后再来。</div>"
        },
    ));

    let running = job.running;
    html.push_str(&format!(
        "<div class=\"card\" id=\"monitor-run\" data-running=\"{running}\" data-configured=\"{configured}\"><h2>手动检测</h2>\
         <div class=\"toolbar\"><label for=\"run-pool\">检测范围：</label><select id=\"run-pool\" style=\"width:auto\"><option value=\"all\">全部域名池</option><option value=\"entry\">入口池</option><option value=\"transit\">中转池</option><option value=\"exit\">出口池</option></select>\
         <button type=\"button\" class=\"btn primary\" data-action=\"run-monitor\">立即检测一次</button></div>\
         <div id=\"run-status\" class=\"sub\">{status}</div><div class=\"progress\"><div id=\"run-bar\"></div></div>\
         <div class=\"sub\">每个域名要等探测结果，可能需要几十秒到两分钟。检测在后台进行，可以离开这个页面。接口失败的域名保持原来的颜色。</div></div>",
        running = running,
        configured = key_configured,
        status = if running { "检测进行中…" } else { "当前没有检测在运行。" },
    ));

    html.push_str("<div class=\"card\"><h2>各域名当前结果</h2>");
    if domains.is_empty() {
        html.push_str("<div class=\"empty\">三个池里还没有域名。</div>");
    } else {
        html.push_str("<div class=\"table-wrap\"><table><thead><tr><th>根域名</th><th>所在池</th><th>颜色</th><th>原因</th><th>上次检测</th><th>操作</th></tr></thead><tbody>");
        for d in domains {
            html.push_str(&format!(
                "<tr data-domain=\"{dom}\"><td>{dom}</td><td>{pool}</td><td>{color}</td><td>{reason}</td><td>{time}</td>\
                 <td class=\"actions\"><button type=\"button\" class=\"btn sm\" data-action=\"check-one\">检测</button></td></tr>",
                dom = esc(&d.root_domain),
                pool = pool_label(&d.pool),
                color = color_badge(d.color.as_deref()),
                reason = esc(d.reason.as_deref().unwrap_or("—")),
                time = time_cell(d.last_checked),
            ));
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</div>");

    html.push_str(
        "<div class=\"card\"><h2>检测记录 <span class=\"count\">最近 100 条，含失败的</span></h2>",
    );
    html.push_str(&checks_table(log, "还没有检测记录。"));
    html.push_str("</div>");
    html
}

// ============================================================================
// Cloudflare plugin
// ============================================================================

pub fn cloudflare_body(config: &CloudflareConfigView, domains: &[CloudflareDomainView]) -> String {
    let mut html = String::new();
    let mut vars = String::new();
    for v in &config.variables {
        vars.push_str(&format!(
            "<dt>{label}</dt><dd>{state}　<code>{name}</code>{value}</dd>",
            label = esc(&v.label),
            state = if v.set {
                "<span class=\"badge ok\">已设置</span>"
            } else {
                "<span class=\"badge bad\">未设置</span>"
            },
            name = esc(&v.name),
            value = v
                .value
                .as_deref()
                .map(|x| format!("　{}", esc(x)))
                .unwrap_or_default(),
        ));
    }
    html.push_str(&format!(
        "<div class=\"card\"><h2>配置</h2><dl class=\"kv\">{vars}\
         <dt>解析记录类型</dt><dd>{rtype}</dd></dl>{problems}\
         <p class=\"sub\" style=\"margin-top:10px\">密钥和令牌只从服务的环境变量读取，不会显示、不会保存。改了环境变量要重启服务。</p></div>",
        vars = vars,
        rtype = config
            .record_type
            .as_deref()
            .map(|t| format!("{}（指向源站地址，开启代理）", t))
            .unwrap_or_else(|| "—".to_string()),
        problems = if config.problems.is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"notice warn\" style=\"margin-top:12px\">{}</div>",
                config
                    .problems
                    .iter()
                    .map(|p| esc(p))
                    .collect::<Vec<_>>()
                    .join("<br>")
            )
        },
    ));

    html.push_str(
        "<div class=\"notice info\"><b>接入流程：</b>写入被代理的 <code>@</code> 和 <code>*</code> 记录，签发源站证书，设置 SSL 为 Full (strict)，确认边缘证书。\
         DNS 和证书都成功，根域名才会入池。账号里没有这个 Zone 时会自动创建，并在下表显示要切换的 NS；切换 NS 要到域名注册商处手动完成，不能靠接口。NS 生效后再点一次「接入」即可补完。</div>",
    );

    html.push_str(&format!(
        "<div class=\"card\" id=\"cf-card\" data-ready=\"{}\"><div class=\"head\"><h2>域名状态 <span class=\"count\">共 {} 个</span></h2>\
         <div class=\"toolbar\"><button type=\"button\" class=\"btn sm primary\" data-action=\"cf-add-selected\">接入选中的域名</button></div></div>",
        config.ready,
        domains.len()
    ));
    if domains.is_empty() {
        html.push_str("<div class=\"empty\">三个池里还没有域名，请先到<a href=\"/admin/domains\">域名池</a>添加。</div></div>");
    } else {
        html.push_str("<div class=\"table-wrap\"><table><thead><tr><th><input type=\"checkbox\" data-action=\"select-all\" aria-label=\"全选\"></th><th>根域名</th><th>所在池</th><th>入池</th><th>接入状态</th><th>停在哪一步</th><th>原因</th><th>要切换的 NS</th><th>记录 / 证书</th><th>操作</th></tr></thead><tbody>");
        for d in domains {
            let status_class = match d.status.as_deref() {
                Some("success") => "ok",
                Some("ns_not_switched") | Some("in_progress") => "warn",
                Some(_) => "bad",
                None => "muted",
            };
            let records = if d.zone_id.is_some() {
                format!(
                    "@ {} / * {} / 证书 {} / NS {}",
                    check_icon(d.at_record),
                    check_icon(d.wildcard_record),
                    check_icon(d.cert_configured),
                    if d.ns_switched { "已切" } else { "未切" },
                )
            } else {
                "—".to_string()
            };
            let ns = if d.ns_records.is_empty() {
                "—".to_string()
            } else {
                d.ns_records
                    .iter()
                    .map(|n| format!("<code>{}</code>", esc(n)))
                    .collect::<Vec<_>>()
                    .join("<br>")
            };
            let label = esc(&d.status_label);
            html.push_str(&format!(
                "<tr data-domain=\"{dom}\"><td><input type=\"checkbox\" class=\"row-check\" value=\"{dom}\" aria-label=\"选择 {dom}\"></td><td>{dom}</td><td>{pool}</td><td>{pooled}</td>\
                 <td><span class=\"badge {cls}\">{label}</span></td><td>{step}</td><td>{err}</td><td>{ns}</td><td class=\"sub\">{records}</td>\
                 <td class=\"actions\"><button type=\"button\" class=\"btn sm\" data-action=\"cf-add-one\">{verb}</button></td></tr>",
                dom = esc(&d.root_domain),
                pool = pool_label(&d.pool),
                pooled = pooled_badge(d.pooled),
                cls = status_class,
                label = label,
                step = esc(d.failed_step.as_deref().unwrap_or("—")),
                err = esc(d.last_error.as_deref().unwrap_or("—")),
                ns = ns,
                records = records,
                verb = if d.status.is_none() { "接入" } else { "重试" },
            ));
        }
        html.push_str(
            "</tbody></table></div><div class=\"result-list\" id=\"cf-result\"></div></div>",
        );
    }
    html
}
