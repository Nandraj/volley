//! Write Volley collections as collection v2.1 JSON, and environments as environment JSON.
use super::*;
use serde_json::{json, Map, Value};
use volley_core::secrets::is_sensitive_header;
use volley_core::*;

#[derive(Clone, Copy, Default)]
pub struct ExportOptions {
    pub include_secrets: bool,
}

pub struct Exported {
    pub json: Value,
    pub warnings: Vec<Warning>,
}

struct Cx {
    secrets: bool,
    w: Vec<Warning>,
    saw_files: bool,
    blanked: usize,
}

fn is_var_ref(s: &str) -> bool {
    let t = s.trim();
    t.starts_with("{{") && t.ends_with("}}") && t.matches("{{").count() == 1
}

fn sensitive_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    is_sensitive_header(n) || ["password", "passwd", "secret", "api_key", "api-key", "apikey", "access_token", "refresh_token"].iter().any(|k| l.contains(k))
}

impl Cx {
    /// Value for an entry whose key looks sensitive; blank unless secrets are included.
    fn guard(&mut self, key: &str, value: &str) -> String {
        if !self.secrets && sensitive_name(key) && !value.is_empty() && !is_var_ref(value) {
            self.blanked += 1;
            String::new()
        } else {
            value.to_string()
        }
    }
    fn secret(&mut self, value: &str) -> String {
        if !self.secrets && !value.is_empty() && !is_var_ref(value) {
            self.blanked += 1;
            String::new()
        } else {
            value.to_string()
        }
    }
}

fn merge(dst: &mut Map<String, Value>, extra: &Extra) {
    for (k, v) in extra {
        dst.entry(k.clone()).or_insert_with(|| v.clone());
    }
}
fn pres(p: &Extra, k: &str) -> Extra {
    p.get(k).and_then(|v| v.as_object()).cloned().unwrap_or_default()
}

fn kv_out(list: &[KeyVal], cx: &mut Cx, guard: bool) -> Vec<Value> {
    list.iter()
        .map(|k| {
            let val = if guard { cx.guard(&k.key, &k.value) } else { k.value.clone() };
            let mut o = Map::new();
            o.insert("key".into(), k.key.clone().into());
            o.insert("value".into(), val.into());
            if !k.enabled {
                o.insert("disabled".into(), true.into());
            }
            if let Some(d) = k.description.as_ref().filter(|d| !d.is_empty()) {
                o.insert("description".into(), d.clone().into());
            }
            merge(&mut o, &k.extra);
            Value::Object(o)
        })
        .collect()
}

fn vars_out(vars: &[Variable], cx: &mut Cx) -> Vec<Value> {
    vars.iter()
        .map(|v| {
            let mut o = Map::new();
            o.insert("key".into(), v.key.clone().into());
            let val = if v.secret { cx.secret(&v.value) } else { v.value.clone() };
            o.insert("value".into(), val.into());
            if !v.enabled {
                o.insert("disabled".into(), true.into());
            }
            merge(&mut o, &v.extra);
            if v.secret {
                // the collection schema has no "secret" variable type; mark it with an extension key
                o.insert("type".into(), "string".into());
                o.insert("volleySecret".into(), true.into());
            }
            Value::Object(o)
        })
        .collect()
}

// ---------- url ----------
fn split_braces(s: &str, sep: char) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '{' && cs.get(i + 1) == Some(&'{') {
            depth += 1;
            cur.push_str("{{");
            i += 2;
            continue;
        }
        if c == '}' && cs.get(i + 1) == Some(&'}') && depth > 0 {
            depth -= 1;
            cur.push_str("}}");
            i += 2;
            continue;
        }
        if c == sep && depth == 0 {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
        i += 1;
    }
    out.push(cur);
    out
}

fn url_out(r: &Request, cx: &mut Cx) -> Value {
    let enabled_q: Vec<String> = r
        .query
        .iter()
        .filter(|q| q.enabled)
        .map(|q| {
            let v = cx.guard(&q.key, &q.value);
            if v.is_empty() && q.value.is_empty() && !q.key.is_empty() { q.key.clone() } else { format!("{}={}", q.key, v) }
        })
        .collect();
    let mut raw = r.url.clone();
    if !enabled_q.is_empty() {
        raw.push('?');
        raw.push_str(&enabled_q.join("&"));
    }
    let mut o = Map::new();
    o.insert("raw".into(), raw.into());
    let (proto, after) = match r.url.split_once("://") {
        Some((p, a)) => (Some(p.to_string()), a.to_string()),
        None => (None, r.url.clone()),
    };
    if let Some(p) = proto {
        o.insert("protocol".into(), p.into());
    }
    let (authority, path) = match after.find('/') {
        Some(i) => (after[..i].to_string(), after[i + 1..].to_string()),
        None => (after.clone(), String::new()),
    };
    let (host, port) = match authority.rfind(':') {
        Some(i) if authority[i + 1..].chars().all(|c| c.is_ascii_digit()) && !authority[i + 1..].is_empty() && !authority[i..].contains('}') => {
            (authority[..i].to_string(), Some(authority[i + 1..].to_string()))
        }
        _ => (authority.clone(), None),
    };
    if !host.is_empty() {
        o.insert("host".into(), json!(split_braces(&host, '.')));
    }
    if let Some(p) = port {
        o.insert("port".into(), p.into());
    }
    if !path.is_empty() {
        o.insert("path".into(), json!(split_braces(&path, '/')));
    }
    if !r.query.is_empty() {
        o.insert("query".into(), Value::Array(kv_out(&r.query, cx, true)));
    }
    if !r.path_vars.is_empty() {
        o.insert("variable".into(), Value::Array(kv_out(&r.path_vars, cx, false)));
    }
    merge(&mut o, &pres(&r.preserved, "url"));
    Value::Object(o)
}

// ---------- body ----------
fn body_out(r: &Request, cx: &mut Cx) -> Option<Value> {
    let extra = pres(&r.preserved, "body");
    let mut o = Map::new();
    match &r.body {
        Body::None => return None,
        Body::Json { text } => {
            o.insert("mode".into(), "raw".into());
            o.insert("raw".into(), text.clone().into());
            o.insert("options".into(), json!({"raw": {"language": "json"}}));
        }
        Body::Raw { text, content_type } => {
            o.insert("mode".into(), "raw".into());
            o.insert("raw".into(), text.clone().into());
            let lang = match content_type.as_deref() {
                Some(c) if c.contains("xml") => Some("xml"),
                Some(c) if c.contains("html") => Some("html"),
                Some(c) if c.contains("javascript") => Some("javascript"),
                _ => None,
            };
            // keep the original options unless they claim JSON for a non-JSON body
            let stale_json = extra.get("options").and_then(|x| x.get("raw")).and_then(|x| x.get("language")).and_then(|x| x.as_str()) == Some("json");
            if let Some(l) = lang {
                o.insert("options".into(), json!({"raw": {"language": l}}));
            } else if stale_json {
                o.insert("options".into(), json!({"raw": {"language": "text"}}));
            }
        }
        Body::UrlEncoded { fields } => {
            o.insert("mode".into(), "urlencoded".into());
            o.insert("urlencoded".into(), Value::Array(kv_out(fields, cx, true)));
        }
        Body::FormData { fields } => {
            o.insert("mode".into(), "formdata".into());
            let arr: Vec<Value> = fields
                .iter()
                .map(|f| {
                    let mut e = Map::new();
                    e.insert("key".into(), f.key.clone().into());
                    if f.kind == "file" {
                        cx.saw_files = true;
                        e.insert("type".into(), "file".into());
                        if f.files.len() == 1 {
                            e.insert("src".into(), f.files[0].clone().into());
                        } else if f.files.is_empty() {
                            e.insert("src".into(), Value::Null);
                        } else {
                            e.insert("src".into(), json!(f.files));
                        }
                    } else {
                        e.insert("type".into(), "text".into());
                        let v = cx.guard(&f.key, &f.value);
                        e.insert("value".into(), v.into());
                    }
                    if let Some(c) = &f.content_type {
                        e.insert("contentType".into(), c.clone().into());
                    }
                    if !f.enabled {
                        e.insert("disabled".into(), true.into());
                    }
                    if let Some(d) = f.description.as_ref().filter(|d| !d.is_empty()) {
                        e.insert("description".into(), d.clone().into());
                    }
                    merge(&mut e, &f.extra);
                    Value::Object(e)
                })
                .collect();
            o.insert("formdata".into(), Value::Array(arr));
        }
        Body::Binary { path } => {
            o.insert("mode".into(), "file".into());
            cx.saw_files = path.is_some() || cx.saw_files;
            let mut f = Map::new();
            if let Some(p) = path {
                f.insert("src".into(), p.clone().into());
            }
            if let Some(Value::Object(fx)) = r.preserved.get("body").and_then(|b| b.get("fileExtra")) {
                merge(&mut f, fx);
            }
            o.insert("file".into(), Value::Object(f));
        }
        Body::Unsupported { raw, .. } => return Some(raw.clone()),
    }
    let mut extra = extra;
    extra.remove("fileExtra");
    if !matches!(r.body, Body::Json { .. } | Body::Raw { .. }) {
        extra.remove("options");
    } else if o.contains_key("options") {
        extra.remove("options");
    }
    merge(&mut o, &extra);
    Some(Value::Object(o))
}

// ---------- auth ----------
const SECRET_AUTH_KEYS: [&str; 14] = ["password", "token", "accesstoken", "secret", "clientsecret", "consumersecret", "tokensecret", "refreshtoken", "secretkey", "sessiontoken", "authtoken", "privatekey", "access_token", "refresh_token"];

fn scrub_raw(kind: &str, v: &mut Value) {
    match v {
        Value::Array(a) => {
            for e in a {
                if let Some(o) = e.as_object_mut() {
                    let k = o.get("key").and_then(|k| k.as_str()).unwrap_or("").to_ascii_lowercase();
                    let secret = SECRET_AUTH_KEYS.contains(&k.as_str()) || (kind == "apikey" && k == "value");
                    if secret {
                        if let Some(val) = o.get("value").and_then(|x| x.as_str()) {
                            if !is_var_ref(val) {
                                o.insert("value".into(), "".into());
                            }
                        }
                    }
                }
            }
        }
        Value::Object(o) => {
            for (k, val) in o.iter_mut() {
                if SECRET_AUTH_KEYS.contains(&k.to_ascii_lowercase().as_str()) {
                    if let Some(s) = val.as_str() {
                        if !is_var_ref(s) {
                            *val = "".into();
                        }
                    }
                } else {
                    scrub_raw(kind, val);
                }
            }
        }
        _ => {}
    }
}

fn entry(k: &str, v: &str) -> Value {
    json!({"key": k, "value": v, "type": "string"})
}

fn auth_out(a: &Auth, cx: &mut Cx, path: &str, top_level: bool) -> Option<Value> {
    match a {
        Auth::Inherit => None,
        Auth::None => {
            if top_level {
                None
            } else {
                Some(json!({"type": "noauth"}))
            }
        }
        Auth::Bearer { token, header, prefix } => {
            let mut e = vec![entry("token", &cx.secret(&token.value))];
            if *header != auth_header() {
                e.push(entry(EXT_HEADER, header));
            }
            if *prefix != bearer_prefix() {
                e.push(entry(EXT_PREFIX, prefix));
            }
            Some(json!({"type": "bearer", "bearer": e}))
        }
        Auth::TokenEndpoint(t) => {
            let mut t = t.clone();
            for f in t.fields.iter_mut() {
                if f.secret {
                    f.value = cx.secret(&f.value);
                    f.secret_ref = None;
                }
            }
            for h in t.headers.iter_mut() {
                h.value = cx.guard(&h.key, &h.value);
            }
            cx.w.push(Warning::new(path, "auth", "Token-endpoint auth is exported as a bearer token with an empty value; the endpoint settings are kept so Volley can read them back."));
            let cfg = serde_json::to_string(&t).unwrap_or_default();
            Some(json!({"type": "bearer", "bearer": [entry("token", ""), entry(EXT_TOKEN_ENDPOINT, &cfg)]}))
        }
        Auth::Unsupported { kind, raw } => {
            let mut raw = raw.clone();
            if !cx.secrets {
                if let Some(inner) = raw.get_mut(kind.as_str()) {
                    scrub_raw(kind, inner);
                }
            }
            Some(raw)
        }
    }
}

// ---------- scripts / assertions ----------
fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}
/// `$.a.b[0]` -> `json.a.b[0]`; None when the path needs real JSONPath features.
fn js_accessor(path: &str) -> Option<String> {
    let rest = path.strip_prefix('$')?;
    let ok = rest.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '[' | ']' | '-'));
    if !ok || rest.contains("..") || rest.contains('*') {
        return None;
    }
    let mut out = String::from("json");
    for seg in rest.split('.').filter(|s| !s.is_empty()) {
        match seg.find('[') {
            Some(i) => {
                let (name, idx) = seg.split_at(i);
                if !name.is_empty() {
                    out.push_str(&format!("[{}]", js_str(name)));
                }
                out.push_str(idx);
            }
            None => out.push_str(&format!("[{}]", js_str(seg))),
        }
    }
    Some(out)
}
fn js_value(v: &str) -> String {
    serde_json::from_str::<Value>(v).map(|j| j.to_string()).unwrap_or_else(|_| js_str(v))
}

fn assertion_js(a: &Assertion) -> Option<String> {
    let title = js_str(&volley_core::assertions::label(&a.kind));
    let body = match &a.kind {
        AssertionKind::StatusEquals { value } => format!("pm.response.to.have.status({value});"),
        AssertionKind::ResponseTimeUnder { ms } => format!("pm.expect(pm.response.responseTime).to.be.below({ms});"),
        AssertionKind::HeaderPresent { name } => format!("pm.response.to.have.header({});", js_str(name)),
        AssertionKind::JsonPathEquals { path, value } => {
            let acc = js_accessor(path)?;
            format!("var json = pm.response.json(); pm.expect({acc}).to.eql({});", js_value(value))
        }
        AssertionKind::JsonPathContains { path, value } => {
            let acc = js_accessor(path)?;
            format!("var json = pm.response.json(); pm.expect({acc}).to.include({});", js_value(value))
        }
        AssertionKind::JsonPathExists { path } => {
            let acc = js_accessor(path)?;
            format!("var json = pm.response.json(); pm.expect({acc}).to.not.equal(undefined);")
        }
    };
    Some(format!("pm.test({title}, function () {{ {body} }});"))
}

fn events_out(scripts: &[ScriptEvent], asserts: &[Assertion]) -> Vec<Value> {
    let mut events: Vec<Value> = scripts.iter().map(|s| s.raw.clone()).collect();
    if asserts.is_empty() {
        return events;
    }
    let idx = events.iter().position(|e| e.get("listen").and_then(|l| l.as_str()) == Some("test"));
    let mut lines: Vec<Value> = match idx.and_then(|i| events[i].get("script")?.get("exec")?.as_array().cloned()) {
        Some(l) => l,
        None => vec![],
    };
    let pad = !lines.is_empty();
    if pad {
        lines.push("".into());
    }
    let meta = json!({"pad": pad, "assertions": asserts});
    lines.push(format!("{}{}", ASSERT_BEGIN, meta).into());
    for a in asserts.iter().filter(|a| a.enabled) {
        if let Some(js) = assertion_js(a) {
            lines.push(js.into());
        }
    }
    lines.push(ASSERT_END.into());
    match idx {
        Some(i) => {
            events[i]["script"]["exec"] = Value::Array(lines);
            if events[i]["script"].get("type").is_none() {
                events[i]["script"]["type"] = "text/javascript".into();
            }
        }
        None => events.push(json!({"listen": "test", "script": {"type": "text/javascript", "exec": lines}})),
    }
    events
}

// ---------- items ----------
fn request_item(r: &Request, cx: &mut Cx, path: &str) -> Value {
    let mut req = Map::new();
    req.insert("method".into(), r.method.clone().into());
    let hdrs = kv_out(&r.headers, cx, true);
    req.insert("header".into(), Value::Array(hdrs));
    req.insert("url".into(), url_out(r, cx));
    if let Some(b) = body_out(r, cx) {
        req.insert("body".into(), b);
    }
    if let Some(a) = auth_out(&r.auth, cx, path, false) {
        req.insert("auth".into(), a);
    }
    if !r.description.is_empty() {
        req.insert("description".into(), r.description.clone().into());
    }
    merge(&mut req, &pres(&r.preserved, "request"));
    let mut item = Map::new();
    item.insert("id".into(), r.id.clone().into());
    item.insert("name".into(), r.name.clone().into());
    item.insert("request".into(), Value::Object(req));
    item.insert("response".into(), r.preserved.get("response").cloned().unwrap_or_else(|| json!([])));
    let ev = events_out(&r.scripts, &r.assertions);
    if !ev.is_empty() {
        item.insert("event".into(), Value::Array(ev));
    }
    merge(&mut item, &pres(&r.preserved, "item"));
    Value::Object(item)
}

fn nodes_out(nodes: &[Node], cx: &mut Cx, parent: &str) -> Vec<Value> {
    nodes
        .iter()
        .map(|n| match n {
            Node::Request(r) => {
                let p = format!("{parent}{}", r.name);
                request_item(r, cx, &p)
            }
            Node::Folder(f) => {
                let p = format!("{parent}{} / ", f.name);
                let mut o = Map::new();
                o.insert("id".into(), f.id.clone().into());
                o.insert("name".into(), f.name.clone().into());
                if !f.description.is_empty() {
                    o.insert("description".into(), f.description.clone().into());
                }
                if let Some(a) = auth_out(&f.auth, cx, &p, false) {
                    o.insert("auth".into(), a);
                }
                if !f.variables.is_empty() {
                    o.insert("variable".into(), Value::Array(vars_out(&f.variables, cx)));
                }
                let ev = events_out(&f.scripts, &[]);
                if !ev.is_empty() {
                    o.insert("event".into(), Value::Array(ev));
                }
                o.insert("item".into(), Value::Array(nodes_out(&f.children, cx, &p)));
                merge(&mut o, &f.preserved);
                Value::Object(o)
            }
        })
        .collect()
}

pub fn export_collection(col: &Collection, opts: ExportOptions) -> Exported {
    let mut cx = Cx { secrets: opts.include_secrets, w: vec![], saw_files: false, blanked: 0 };
    let mut info = Map::new();
    info.insert("name".into(), col.name.clone().into());
    if !col.description.is_empty() {
        info.insert("description".into(), col.description.clone().into());
    }
    info.insert("schema".into(), SCHEMA_URL.into());
    merge(&mut info, &pres(&col.preserved, "info"));
    // `schema` must always be ours
    info.insert("schema".into(), SCHEMA_URL.into());
    let mut o = Map::new();
    o.insert("info".into(), Value::Object(info));
    o.insert("item".into(), Value::Array(nodes_out(&col.children, &mut cx, "")));
    if let Some(a) = auth_out(&col.auth, &mut cx, &col.name, true) {
        o.insert("auth".into(), a);
    }
    if !col.variables.is_empty() {
        o.insert("variable".into(), Value::Array(vars_out(&col.variables, &mut cx)));
    }
    let ev = events_out(&col.scripts, &[]);
    if !ev.is_empty() {
        o.insert("event".into(), Value::Array(ev));
    }
    let mut pres_top = col.preserved.clone();
    pres_top.remove("info");
    merge(&mut o, &pres_top);
    let mut w = cx.w;
    if cx.saw_files {
        w.push(Warning::new("", "file-path", "File uploads are exported as local file paths, not file contents. The paths may reveal local folder names and will not work on other machines."));
    }
    if !opts.include_secrets {
        w.push(Warning::new("", "secret", if cx.blanked > 0 { format!("{} secret value(s) were replaced with empty placeholders.", cx.blanked) } else { "Secrets were excluded (none were set).".to_string() }));
    } else {
        w.push(Warning::new("", "secret", "This file includes passwords, tokens and other secrets in plain text. Do not share it."));
    }
    Exported { json: Value::Object(o), warnings: w }
}

/// Export only a folder (as a standalone collection that keeps the inherited auth and variables).
pub fn export_folder(col: &Collection, folder_id: &str, opts: ExportOptions) -> Option<Exported> {
    fn find<'a>(n: &'a [Node], id: &str, chain: &mut Vec<&'a Folder>) -> Option<&'a Folder> {
        for x in n {
            if let Node::Folder(f) = x {
                if f.id == id {
                    return Some(f);
                }
                chain.push(f);
                if let Some(r) = find(&f.children, id, chain) {
                    return Some(r);
                }
                chain.pop();
            }
        }
        None
    }
    let mut chain = Vec::new();
    let f = find(&col.children, folder_id, &mut chain)?;
    let mut vars = col.variables.clone();
    for a in chain.iter().chain(std::iter::once(&f)) {
        vars.extend(a.variables.clone());
    }
    let mut auth = col.auth.clone();
    for a in chain.iter().chain(std::iter::once(&f)) {
        if !matches!(a.auth, Auth::Inherit) {
            auth = a.auth.clone();
        }
    }
    let tmp = Collection { id: new_id(), name: f.name.clone(), description: f.description.clone(), variables: vars, auth, children: f.children.clone(), scripts: vec![], preserved: Extra::new() };
    Some(export_collection(&tmp, opts))
}

pub fn export_environment(env: &Environment, opts: ExportOptions) -> Exported {
    let mut cx = Cx { secrets: opts.include_secrets, w: vec![], saw_files: false, blanked: 0 };
    let values: Vec<Value> = env
        .variables
        .iter()
        .map(|v| {
            let mut o = Map::new();
            o.insert("key".into(), v.key.clone().into());
            o.insert("value".into(), (if v.secret { cx.secret(&v.value) } else { v.value.clone() }).into());
            o.insert("enabled".into(), v.enabled.into());
            merge(&mut o, &v.extra);
            o.insert("type".into(), if v.secret { "secret" } else { "default" }.into());
            Value::Object(o)
        })
        .collect();
    let mut o = Map::new();
    o.insert("id".into(), env.id.clone().into());
    o.insert("name".into(), env.name.clone().into());
    o.insert("values".into(), Value::Array(values));
    o.insert(ENV_SCOPE_KEY.into(), "environment".into());
    merge(&mut o, &env.preserved);
    let mut w = cx.w;
    if !opts.include_secrets && cx.blanked > 0 {
        w.push(Warning::new("", "secret", format!("{} secret value(s) were replaced with empty placeholders.", cx.blanked)));
    }
    Exported { json: Value::Object(o), warnings: w }
}
