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
        "cloudflare" => "/admin/cloudflare#plugin-settings",
        _ => "/admin/monitor#plugin-settings",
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
/// and no certificate. One small line; the full text opens on click.
pub fn flexible_notice() -> String {
    r##"<div class="note-line" id="cf-note" data-collapse data-open="false"><div class="note-line-head"><svg class="icon"><use href="#icon-info-circle"/></svg><span class="note-line-text"><strong>灵活模式，不需要源站证书。</strong>Cloudflare 用 HTTP 的 80 端口回源。</span><button type="button" class="note-line-btn" data-collapse-toggle aria-expanded="false" aria-controls="cf-note-body" data-label-closed="详细说明" data-label-open="收起说明"><span data-collapse-label>详细说明</span><svg class="icon collapse-chevron"><use href="#icon-chevron-down"/></svg></button></div><div class="collapse-body" id="cf-note-body"><div class="collapse-inner"><p class="note-line-more">访客到 Cloudflare 是 HTTPS，Cloudflare 到你的服务器是 HTTP，所以不用在服务器上放证书。Cloudflare 用 HTTP 的 80 端口回源，本程序默认监听 3000，所以要让服务器的 80 端口转到本程序：用 nginx 或 Caddy 反代，或把 <code>TIAOTIAOMAO_PORT</code> 设成 80。另外要注意：回源这一段没有加密。</p></div></div></div>"##
        .to_string()
}

/// The hint on the folded title row. Only a plugin that is off or short of settings has one, so
/// the owner sees at a glance that something has to be filled in.
fn settings_hint(card: &PluginCard) -> &'static str {
    match card.status.as_str() {
        "ready" => "",
        "disabled" => "插件已停用，不会运行，点这里查看设置",
        _ => "缺少配置，点这里填写",
    }
}

/// The settings card of one plugin page. It is folded by default: one title row with the status
/// badge, and the form (one box per setting, save, and for Cloudflare the connection test) opens
/// on a click on the row. The folded state is kept in the browser under
/// `tiaotiaomao:collapsed:<plugin>-settings` (the old `multihop:` key is still read).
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
    let hint = settings_hint(card);
    let hint_html = if hint.is_empty() {
        String::new()
    } else {
        format!(
            r##"<span class="settings-toggle-hint" data-role="settings-hint">{}</span>"##,
            hint
        )
    };
    format!(
        r##"<div class="card settings-card" id="plugin-settings" data-plugin="{name}" data-status="{status}" data-collapse data-collapse-key="{name}-settings" data-open="false"><button type="button" class="settings-toggle" id="plugin-settings-toggle" data-collapse-toggle aria-expanded="false" aria-controls="plugin-settings-body" data-label-closed="展开设置" data-label-open="收起设置"><span class="settings-toggle-icon"><svg class="icon"><use href="#icon-settings"/></svg></span><span class="settings-toggle-text"><span class="settings-toggle-title">插件设置</span>{hint}</span><span class="settings-toggle-badge">{badge}</span><span class="settings-toggle-action"><span data-collapse-label>展开设置</span><svg class="icon collapse-chevron"><use href="#icon-chevron-down"/></svg></span></button><div class="collapse-body" id="plugin-settings-body"><div class="collapse-inner"><div class="card-body"><form id="plugin-form" data-plugin="{name}" novalidate>{boxes}<div class="plugin-form-actions"><button type="submit" class="btn btn-primary"><svg class="icon"><use href="#icon-device-floppy"/></svg>保存设置</button>{verify}</div><div id="plugin-verify-result" class="plugin-verify" role="status"></div></form><p class="sub mt-3">来源说明：「后台设置」是在这里保存的值，「环境变量」是服务启动时带的值。清除后台设置后，插件改读环境变量。保存后不用重启，下一轮就用新值。密钥保存后只显示末 4 位。</p></div></div></div></div>"##,
        name = esc(&card.name),
        status = esc(&card.status),
        hint = hint_html,
        badge = status_badge(card),
        boxes = boxes,
        verify = verify,
    )
}
