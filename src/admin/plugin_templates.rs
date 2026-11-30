//! Server-rendered HTML of plugin management: the card list of `/admin/plugins` and the settings
//! form that the Cloudflare and monitor pages embed. All text is Chinese. Every value goes
//! through `esc`. A secret is only ever shown as "已设置（末 4 位 xxxx）".

use crate::admin::plugin_view::{FieldView, PluginCard};
use crate::admin::templates::esc;

fn plugin_icon(name: &str) -> &'static str {
    match name {
        "cloudflare" => "brand-cloudflare",
        _ => "radar",
    }
}

fn plugin_href(name: &str) -> &'static str {
    match name {
        "cloudflare" => "/admin/cloudflare",
        _ => "/admin/monitor",
    }
}

fn status_class(status: &str) -> &'static str {
    match status {
        "ready" => "bg-success-lt",
        "missing" => "bg-warning-lt",
        _ => "bg-secondary-lt",
    }
}

/// The status of a plugin as a badge: 已启用且配置完整 / 已启用但缺配置 / 已停用
pub fn status_badge(card: &PluginCard) -> String {
    format!(
        r##"<span class="badge {}" data-role="plugin-status">{}</span>"##,
        status_class(&card.status),
        esc(&card.status_label)
    )
}

fn last_run_html(card: &PluginCard) -> String {
    match &card.last_run {
        None => r##"<span class="sub">服务启动后还没有跑过一轮</span>"##.to_string(),
        Some(run) => {
            let (class, text) = if run.skipped {
                ("bg-secondary-lt", "已跳过")
            } else if run.ok {
                ("bg-success-lt", "成功")
            } else {
                ("bg-danger-lt", "有失败")
            };
            format!(
                r##"<time class="nowrap" data-ts="{}"></time> <span class="badge {}">{}</span><div class="sub mt-1">{}</div>"##,
                run.at,
                class,
                text,
                esc(&run.summary)
            )
        }
    }
}

pub fn plugins_body(cards: &[PluginCard]) -> String {
    let mut html = String::from(
        r##"<div class="alert alert-info"><svg class="icon alert-icon"><use href="#icon-info-circle"/></svg><div class="alert-content"><strong>配置来源：</strong>后台设置优先，其次是环境变量，都没有就算缺配置。保存后不用重启，定时任务下一轮就会用新值；停用的插件每一轮都跳过。</div></div><div class="plugin-grid">"##,
    );
    for c in cards {
        html.push_str(&format!(
            r##"<div class="card plugin-card" data-plugin="{name}" data-label="{label}"><div class="card-body"><div class="plugin-head"><span class="plugin-icon"><svg class="icon"><use href="#icon-{icon}"/></svg></span><div class="plugin-title"><h3>{label}</h3><div class="sub">{desc}</div></div><label class="form-switch plugin-switch" title="启用或停用"><input type="checkbox" class="form-check-input" role="switch" data-plugin-toggle aria-label="启用{label}" {checked}></label></div><div class="plugin-line"><span class="plugin-line-label">状态</span>{badge}</div><div class="plugin-line"><span class="plugin-line-label">上次运行</span><div>{run}</div></div><div class="plugin-foot"><a class="btn btn-sm btn-primary" href="{href}"><svg class="icon"><use href="#icon-settings"/></svg>设置</a></div></div></div>"##,
            name = esc(&c.name),
            label = esc(&c.label),
            desc = esc(&c.description),
            icon = plugin_icon(&c.name),
            checked = if c.enabled { "checked" } else { "" },
            badge = status_badge(c),
            run = last_run_html(c),
            href = plugin_href(&c.name),
        ));
    }
    html.push_str("</div>");
    html
}

fn source_badge(f: &FieldView) -> String {
    let class = match f.source.as_str() {
        "admin" => "bg-blue-lt",
        "env" => "bg-azure-lt",
        _ if f.required => "bg-danger-lt",
        _ => "bg-secondary-lt",
    };
    format!(
        r##"<span class="badge {}">{}</span>"##,
        class,
        esc(&f.source_label)
    )
}

fn field_html(f: &FieldView) -> String {
    let kind = if f.secret { "password" } else { "text" };
    // a secret box is always empty; the other boxes show what the admin saved
    let value = if !f.secret && f.source == "admin" {
        f.display.clone().unwrap_or_default()
    } else {
        String::new()
    };
    let placeholder = if f.secret {
        "留空表示不修改".to_string()
    } else if f.source == "env" {
        f.display.clone().unwrap_or_default()
    } else {
        String::new()
    };
    let current = match &f.display {
        Some(d) => format!("当前使用：{}", esc(d)),
        None => "当前：还没有设置".to_string(),
    };
    let clear = if f.clearable {
        format!(
            r##"<button type="button" class="btn btn-sm btn-ghost-danger" data-plugin-clear="{}" data-label="{}" data-secret="{}"><svg class="icon"><use href="#icon-trash"/></svg>清除后台设置</button>"##,
            esc(&f.key),
            esc(&f.label),
            f.secret
        )
    } else {
        String::new()
    };
    format!(
        r##"<div class="form-group plugin-field" data-key="{key}"><label class="form-label" for="pf-{key}">{label} {source}</label><input class="form-control" id="pf-{key}" name="{key}" type="{kind}" value="{value}" placeholder="{ph}" autocomplete="off" spellcheck="false"{numeric}><div class="form-feedback"></div><div class="plugin-field-meta"><span data-role="current">{current}</span>{clear}</div><div class="sub"><code>{key}</code>　{hint}</div></div>"##,
        key = esc(&f.key),
        label = esc(&f.label),
        source = source_badge(f),
        kind = kind,
        value = esc(&value),
        ph = esc(&placeholder),
        numeric = if f.numeric {
            " inputmode=\"numeric\""
        } else {
            ""
        },
        current = current,
        clear = clear,
        hint = esc(&f.hint),
    )
}

/// The note on top of the Cloudflare page: the SSL mode is flexible, so the origin needs port 80
/// and no certificate.
pub fn flexible_notice() -> String {
    r##"<div class="alert alert-info"><svg class="icon alert-icon"><use href="#icon-info-circle"/></svg><div class="alert-content"><strong>灵活模式，不需要源站证书：</strong>访客到 Cloudflare 是 HTTPS，Cloudflare 到你的服务器是 HTTP，所以不用在服务器上放证书。Cloudflare 用 HTTP 的 80 端口回源，本程序默认监听 3000，所以要让服务器的 80 端口转到本程序：用 nginx 或 Caddy 反代，或把 <code>MULTIHOP_PORT</code> 设成 80。另外要注意：回源这一段没有加密。</div></div>"##
        .to_string()
}

/// The settings card of one plugin page: status, one box per setting, save, and for Cloudflare
/// the connection test
pub fn settings_card(card: &PluginCard, fields: &[FieldView]) -> String {
    let mut boxes = String::new();
    for f in fields {
        boxes.push_str(&field_html(f));
    }
    let verify = if card.name == "cloudflare" {
        r##"<button type="button" class="btn" data-plugin-verify><svg class="icon"><use href="#icon-plug-connected"/></svg>测试连接</button>"##
    } else {
        ""
    };
    format!(
        r##"<div class="card" id="plugin-settings" data-plugin="{name}"><div class="card-header"><h3 class="card-title">设置</h3><div class="card-actions">{badge}</div></div><div class="card-body"><form id="plugin-form" data-plugin="{name}" novalidate>{boxes}<div class="plugin-form-actions"><button type="submit" class="btn btn-primary"><svg class="icon"><use href="#icon-device-floppy"/></svg>保存设置</button>{verify}</div><div id="plugin-verify-result" class="plugin-verify" role="status"></div></form><p class="sub mt-3">来源说明：「后台设置」是在这里保存的值，「环境变量」是服务启动时带的值。清除后台设置后，插件改读环境变量。保存后不用重启，下一轮就用新值。密钥保存后只显示末 4 位。</p></div></div>"##,
        name = esc(&card.name),
        badge = status_badge(card),
        boxes = boxes,
        verify = verify,
    )
}
