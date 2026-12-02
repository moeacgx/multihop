//! HTML of the "接口与 MCP" page: the key list, the dialogs that make a key and show it once, and
//! the curl and MCP examples. A key's plain text is never in this page's HTML: the script puts it
//! into the dialog from the answer of the create call.

use super::templates::esc;
use crate::storage::ApiKeyRecord;

fn when(ts: Option<i64>, never: &str) -> String {
    match ts {
        Some(t) => format!(r##"<time data-ts="{}"></time>"##, t),
        None => format!(r##"<span class="sub">{}</span>"##, never),
    }
}

fn key_row(k: &ApiKeyRecord) -> String {
    let (badge, icon, label) = if k.disabled {
        (
            r##"<span class="badge bg-secondary-lt">已禁用</span>"##,
            "player-play",
            "启用",
        )
    } else {
        (
            r##"<span class="badge bg-green-lt">启用中</span>"##,
            "ban",
            "禁用",
        )
    };
    format!(
        r##"<tr data-id="{id}" data-name="{name}" data-disabled="{dis}"><td><strong>{name}</strong></td><td class="nowrap"><code>{prefix}…</code></td><td class="nowrap">{created}</td><td class="nowrap">{used}</td><td>{badge}</td><td><div class="cell-actions"><button type="button" class="btn btn-sm btn-tint" data-action="toggle-key" aria-label="{label}" title="{label}"><svg class="icon"><use href="#icon-{icon}"/></svg></button><button type="button" class="btn btn-sm btn-tint-danger" data-action="delete-key" aria-label="删除" title="删除"><svg class="icon"><use href="#icon-trash"/></svg></button></div></td></tr>"##,
        id = k.id,
        name = esc(&k.name),
        dis = k.disabled,
        prefix = esc(&k.prefix),
        created = when(Some(k.created_at), ""),
        used = when(k.last_used_at, "从未使用"),
    )
}

const EMPTY: &str = r##"<div class="card-body"><div class="empty-state"><div class="empty-state-icon"><svg class="icon"><use href="#icon-key"/></svg></div><div class="empty-state-title">还没有密钥</div><div class="empty-state-text">一个程序用一把密钥，点右上角「创建密钥」。</div></div></div></div>"##;

const TABLE_HEAD: &str = r##"<div class="card-body p-0 table-wrap"><table class="table table-hover"><thead><tr><th>名称</th><th>前缀</th><th>创建时间</th><th>最近使用</th><th>状态</th><th class="nowrap">操作</th></tr></thead><tbody>"##;

const MODALS: &str = r##"<div class="modal modal-blur fade mh-dialog" id="key-modal" tabindex="-1" role="dialog" aria-modal="true" aria-labelledby="key-modal-title" aria-hidden="true"><div class="modal-dialog modal-dialog-centered" role="document"><form class="modal-content" id="key-form" novalidate><div class="modal-status bg-primary"></div><div class="modal-header"><h5 class="modal-title" id="key-modal-title"><span class="dialog-badge dialog-badge-primary"><svg class="icon"><use href="#icon-key"/></svg></span><span>创建密钥</span></h5><button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="关闭"></button></div><div class="modal-body"><div class="form-group"><label class="form-label" for="key-name">名称<span class="form-required">*</span></label><input type="text" id="key-name" name="name" class="form-control" placeholder="例如：Claude Code" autocomplete="off"><div class="form-feedback"></div><div class="form-hint">一个程序用一把，出问题时可以单独禁用或删除。</div></div></div><div class="modal-footer"><button type="button" class="btn btn-ghost" data-bs-dismiss="modal">取消</button><button type="submit" class="btn btn-primary"><svg class="icon"><use href="#icon-key"/></svg>创建</button></div></form></div></div>
<div class="modal modal-blur fade mh-dialog" id="key-created-modal" tabindex="-1" role="dialog" aria-modal="true" aria-labelledby="key-created-title" aria-hidden="true" data-bs-backdrop="static" data-bs-keyboard="false"><div class="modal-dialog modal-dialog-centered" role="document"><div class="modal-content"><div class="modal-status bg-success"></div><div class="modal-header"><h5 class="modal-title" id="key-created-title"><span class="dialog-badge dialog-badge-primary"><svg class="icon"><use href="#icon-key"/></svg></span><span>密钥已创建</span></h5></div><div class="modal-body"><div class="alert alert-warning" role="alert"><svg class="icon alert-icon"><use href="#icon-alert-triangle"/></svg><div class="alert-content">密钥只显示这一次，请现在复制并保存。关闭后无法再查看，丢了只能删除后重建。</div></div><div class="input-group"><input type="text" id="key-plain" class="form-control" readonly aria-label="新密钥"><button type="button" class="btn btn-primary" data-action="copy-key"><svg class="icon"><use href="#icon-copy"/></svg>复制</button></div></div><div class="modal-footer"><button type="button" class="btn btn-ghost" data-bs-dismiss="modal">我已保存，关闭</button></div></div></div></div>"##;

const USAGE: &str = r##"<div class="card"><div class="card-header"><h3 class="card-title">用 curl 调用</h3><button type="button" class="btn btn-sm btn-tint ms-auto" data-action="copy-pre" data-target="curl-example"><svg class="icon"><use href="#icon-copy"/></svg>复制</button></div><div class="card-body"><p class="sub">密钥放在 Authorization: Bearer 或 X-API-Key 请求头里。接口只认密钥，不认后台登录。网址的编号在短链列表的「编号」列。</p><pre class="code-block" id="curl-example"><code>curl -H "Authorization: Bearer mh_你的密钥" <span data-origin>http://127.0.0.1:3000</span>/api/v1/urls
curl -X POST -H "Authorization: Bearer mh_你的密钥" -H "Content-Type: application/json" -d '{"name":"活动页","link":"https://example.com/a","entry_domain":"go.example.com"}' <span data-origin>http://127.0.0.1:3000</span>/api/v1/urls
curl -X POST -H "Authorization: Bearer mh_你的密钥" -H "Content-Type: application/json" -d '{"link":"https://example.com/b"}' <span data-origin>http://127.0.0.1:3000</span>/api/v1/urls/12/rotate</code></pre></div></div>
<div class="card"><div class="card-header"><h3 class="card-title">接入 MCP</h3><button type="button" class="btn btn-sm btn-tint ms-auto" data-action="copy-pre" data-target="mcp-example"><svg class="icon"><use href="#icon-copy"/></svg>复制</button></div><div class="card-body"><p class="sub">把下面的片段放进 AI 助手的 MCP 配置里。multihop 要在运行助手的那台电脑上，命令走 stdio，工具全部通过本站的接口执行。</p><pre class="code-block" id="mcp-example"><code>{
  "mcpServers": {
    "multihop": {
      "command": "multihop",
      "args": ["mcp", "--url", "<span data-origin>http://127.0.0.1:3000</span>", "--token", "mh_你的密钥"]
    }
  }
}</code></pre><p class="sub mb-0">也可以不写 --url 和 --token，改设环境变量 MULTIHOP_API_URL 和 MULTIHOP_API_TOKEN。</p></div></div>"##;

pub fn api_keys_body(keys: &[ApiKeyRecord]) -> String {
    let mut html = format!(
        r##"<div class="card"><div class="card-header"><h3 class="card-title">接口密钥<span class="card-sub">共 {} 把</span></h3><button type="button" class="btn btn-primary ms-auto" data-bs-toggle="modal" data-bs-target="#key-modal"><svg class="icon"><use href="#icon-plus"/></svg>创建密钥</button></div>"##,
        keys.len()
    );
    if keys.is_empty() {
        html.push_str(EMPTY);
    } else {
        html.push_str(TABLE_HEAD);
        for key in keys {
            html.push_str(&key_row(key));
        }
        html.push_str("</tbody></table></div></div>");
    }
    html.push_str(USAGE);
    html.push_str(MODALS);
    html
}
