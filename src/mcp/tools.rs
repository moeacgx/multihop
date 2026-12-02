//! The eight MCP tools. Each one is a single call to `/api/v1`; nothing is stored or checked
//! here, so the API stays the one place the rules live. A failure comes back as a result with
//! `isError: true` and a Chinese message.

use serde_json::{json, Map, Value};

use super::Backend;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

fn url_fields() -> Map<String, Value> {
    match json!({
        "name": { "type": "string", "description": "名称" },
        "link": { "type": "string", "description": "目标链接，必须以 http:// 或 https:// 开头" },
        "note": { "type": "string", "description": "备注" },
        "entry_domain": { "type": "string", "description": "入口域名，入口池里「前缀.根域名」的形式，可用 list_domains 查看" },
        "transit_layers": { "type": "integer", "description": "中转层数，默认 2，最少 0" },
        "exit_mode": { "type": "string", "enum": ["direct", "nested"], "description": "出口方式：direct 直接跳到目标链接，nested 在出口域名上嵌套打开" },
        "transit_page_override": { "type": "string", "enum": ["follow", "on", "off"], "description": "中转页面：跟随全局、强制开、强制关" },
        "exit_page_override": { "type": "string", "enum": ["follow", "on", "off"], "description": "出口页面：跟随全局、强制开、强制关" },
        "categories": { "type": "array", "items": { "type": "integer" }, "description": "分类编号列表" },
    }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

pub fn list() -> Vec<Value> {
    let id =
        json!({ "type": "integer", "description": "网址编号（后台列表里的「编号」，不是短码）" });
    let mut update = url_fields();
    update.insert("id".to_string(), id.clone());
    vec![
        tool(
            "list_urls",
            "列出所有网址，返回编号(id)、短码、完整短链、名称、入口域名、目标链接等。可按分类筛选。",
            json!({ "category": { "type": "integer", "description": "只列出这个分类编号下的网址" } }),
            &[],
        ),
        tool("get_url", "按编号查询单个网址。", json!({ "id": id }), &["id"]),
        tool(
            "create_url",
            "新增网址，返回系统分配的编号、短码和完整短链。必填 name、link、entry_domain。",
            Value::Object(url_fields()),
            &["name", "link", "entry_domain"],
        ),
        tool(
            "update_url",
            "按编号修改网址，只改传入的字段，其余保持不变。",
            Value::Object(update),
            &["id"],
        ),
        tool(
            "rotate_url",
            "把编号对应的网址换成新的目标链接，编号和短码不变，返回旧链接 previous_link。",
            json!({ "id": id, "link": { "type": "string", "description": "新的目标链接" } }),
            &["id", "link"],
        ),
        tool("delete_url", "按编号删除网址，短链随之失效，不可恢复。", json!({ "id": id }), &["id"]),
        tool(
            "get_url_stats",
            "查询某个网址最近若干天每天的访问：真人、蜘蛛、独立访客。",
            json!({ "id": id, "days": { "type": "integer", "description": "最近几天，1 到 366，默认 7" } }),
            &["id"],
        ),
        tool(
            "list_domains",
            "列出域名池里的根域名，含入池状态和监测颜色。创建网址时的入口域名从入口池里选。",
            json!({ "pool": { "type": "string", "enum": ["entry", "transit", "exit"], "description": "只看某个池" } }),
            &[],
        ),
    ]
}

fn as_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    }
}

fn url_id(args: &Map<String, Value>) -> Result<i64, String> {
    args.get("id")
        .and_then(as_int)
        .filter(|id| *id > 0)
        .ok_or_else(|| "缺少参数 id：需要网址编号（正整数）".to_string())
}

fn optional_int(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => as_int(v)
            .map(Some)
            .ok_or_else(|| format!("参数 {} 必须是整数", key)),
    }
}

fn api_error(status: u16, data: &Value) -> String {
    let message = data["error"]["message"].as_str();
    let code = data["error"]["code"].as_str().unwrap_or("error");
    match message {
        Some(message) => format!("操作失败（状态码 {}，{}）：{}", status, code, message),
        None => format!("后台返回了状态码 {}，没有说明原因", status),
    }
}

fn run(backend: &dyn Backend, name: &str, args: &Value) -> Result<String, String> {
    let empty = Map::new();
    let args: &Map<String, Value> = match args {
        Value::Object(map) => map,
        Value::Null => &empty,
        _ => return Err("工具参数必须是 JSON 对象".to_string()),
    };
    let (method, path, body): (&str, String, Option<Value>) = match name {
        "list_urls" => match optional_int(args, "category")? {
            Some(c) => ("GET", format!("/api/v1/urls?category={}", c), None),
            None => ("GET", "/api/v1/urls".to_string(), None),
        },
        "get_url" => ("GET", format!("/api/v1/urls/{}", url_id(args)?), None),
        "create_url" => (
            "POST",
            "/api/v1/urls".to_string(),
            Some(Value::Object(args.clone())),
        ),
        "update_url" => {
            let id = url_id(args)?;
            let mut body = args.clone();
            body.remove("id");
            ("PATCH", format!("/api/v1/urls/{}", id), Some(Value::Object(body)))
        }
        "rotate_url" => {
            let id = url_id(args)?;
            let link = args
                .get("link")
                .and_then(Value::as_str)
                .ok_or("缺少参数 link：需要新的目标链接")?;
            (
                "POST",
                format!("/api/v1/urls/{}/rotate", id),
                Some(json!({ "link": link })),
            )
        }
        "delete_url" => ("DELETE", format!("/api/v1/urls/{}", url_id(args)?), None),
        "get_url_stats" => {
            let id = url_id(args)?;
            match optional_int(args, "days")? {
                Some(d) => ("GET", format!("/api/v1/urls/{}/stats?days={}", id, d), None),
                None => ("GET", format!("/api/v1/urls/{}/stats", id), None),
            }
        }
        "list_domains" => match args.get("pool") {
            None | Some(Value::Null) => ("GET", "/api/v1/domains".to_string(), None),
            Some(Value::String(p)) if matches!(p.as_str(), "entry" | "transit" | "exit") => {
                ("GET", format!("/api/v1/domains?pool={}", p), None)
            }
            Some(_) => return Err("pool 只能是 entry、transit 或 exit".to_string()),
        },
        other => {
            return Err(format!(
                "未知工具「{}」，可用工具：list_urls、get_url、create_url、update_url、rotate_url、delete_url、get_url_stats、list_domains",
                other
            ))
        }
    };
    let (status, data) = backend.call(method, &path, body.as_ref())?;
    if (200..300).contains(&status) {
        Ok(serde_json::to_string_pretty(&data).unwrap_or_default())
    } else {
        Err(api_error(status, &data))
    }
}

/// The result of a `tools/call`: the API's JSON as text, or `isError` with the reason
pub fn call(backend: &dyn Backend, name: &str, args: &Value) -> Value {
    let (text, is_error) = match run(backend, name, args) {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}
