//! Parse collection v2.0/v2.1 JSON and environment JSON into Volley's model.
//! Nothing is executed. Anything Volley cannot run is preserved verbatim for re-export.
use super::*;
use serde_json::{json, Map, Value};
use volley_core::*;

pub struct Imported {
    pub collection: Collection,
    pub warnings: Vec<Warning>,
    pub folders: usize,
    pub requests: usize,
    pub variables: usize,
}

pub enum Parsed {
    Collection(Box<Imported>),
    Environment(Environment, Vec<Warning>),
}

pub fn parse_any(text: &str) -> Result<Parsed, ImportError> {
    let v: Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => {
            if text.contains("$kind:") || text.trim_start().starts_with("$kind") {
                return Err(ImportError::V3);
            }
            return Err(ImportError::InvalidJson(e.to_string()));
        }
    };
    let Some(o) = v.as_object() else { return Err(ImportError::NotRecognised) };
    if o.contains_key("$kind") {
        return Err(ImportError::V3);
    }
    if o.contains_key("info") && (o.contains_key("item") || o.get("info").map_or(false, |i| i.get("schema").is_some())) {
        return parse_collection_value(&v).map(|i| Parsed::Collection(Box::new(i)));
    }
    if o.get("values").map_or(false, |x| x.is_array()) {
        let (e, w) = parse_environment_value(&v);
        return Ok(Parsed::Environment(e, w));
    }
    Err(ImportError::NotRecognised)
}

pub fn parse_collection(text: &str) -> Result<Imported, ImportError> {
    match parse_any(text)? {
        Parsed::Collection(c) => Ok(*c),
        _ => Err(ImportError::NotRecognised),
    }
}

// ---------- helpers ----------
fn st<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(|x| x.as_str())
}
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
fn desc(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(o)) => o.get("content").map(text_of).unwrap_or_default(),
        _ => String::new(),
    }
}
fn rest(o: &Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    o.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}
fn put(m: &mut Extra, k: &str, v: Map<String, Value>) {
    if !v.is_empty() {
        m.insert(k.into(), Value::Object(v));
    }
}

fn kv_list(v: Option<&Value>) -> Vec<KeyVal> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_object())
            .map(|o| KeyVal {
                key: o.get("key").map(text_of).unwrap_or_default(),
                value: o.get("value").map(text_of).unwrap_or_default(),
                enabled: !o.get("disabled").and_then(|d| d.as_bool()).unwrap_or(false),
                description: o.get("description").map(|d| desc(Some(d))).filter(|d| !d.is_empty()),
                extra: rest(o, &["key", "value", "disabled", "description"]),
            })
            .collect(),
        Some(Value::String(s)) => s
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| KeyVal::new(k.trim(), v.trim()))
            .collect(),
        _ => vec![],
    }
}

fn variables(v: Option<&Value>) -> Vec<Variable> {
    let Some(Value::Array(a)) = v else { return vec![] };
    a.iter()
        .filter_map(|x| x.as_object())
        .map(|o| {
            let secret = o.get("type").and_then(|t| t.as_str()) == Some("secret") || o.get("volleySecret").and_then(|t| t.as_bool()) == Some(true);
            let mut extra = rest(o, &["key", "value", "disabled", "enabled"]);
            if secret {
                extra.remove("type");
                extra.remove("volleySecret");
            }
            Variable {
                key: o.get("key").or_else(|| o.get("id")).map(text_of).unwrap_or_default(),
                value: o.get("value").or_else(|| o.get("initial")).map(text_of).unwrap_or_default(),
                enabled: !o.get("disabled").and_then(|d| d.as_bool()).unwrap_or(false) && o.get("enabled").and_then(|d| d.as_bool()).unwrap_or(true),
                secret,
                secret_ref: None,
                extra,
            }
        })
        .collect()
}

// ---------- auth ----------
fn auth_entry(v: &Value, kind: &str, key: &str) -> Option<String> {
    match v.get(kind)? {
        Value::Array(a) => a.iter().find(|e| e.get("key").and_then(|k| k.as_str()) == Some(key)).and_then(|e| e.get("value")).map(text_of),
        Value::Object(o) => o.get(key).map(text_of),
        _ => None,
    }
}

fn parse_auth(v: Option<&Value>, default: Auth, path: &str, w: &mut Vec<Warning>) -> Auth {
    let Some(a) = v.filter(|a| a.is_object()) else { return default };
    match st(a, "type").unwrap_or("") {
        "noauth" => Auth::None,
        "bearer" => {
            if let Some(cfg) = auth_entry(a, "bearer", EXT_TOKEN_ENDPOINT) {
                if let Ok(t) = serde_json::from_str::<TokenEndpoint>(&cfg) {
                    return Auth::TokenEndpoint(t);
                }
            }
            Auth::Bearer {
                token: Secret::new(auth_entry(a, "bearer", "token").unwrap_or_default()),
                header: auth_entry(a, "bearer", EXT_HEADER).unwrap_or_else(auth_header),
                prefix: auth_entry(a, "bearer", EXT_PREFIX).unwrap_or_else(bearer_prefix),
            }
        }
        other => {
            let kind = if other.is_empty() { "unknown" } else { other };
            w.push(Warning::new(path, "auth", format!("Auth type \"{kind}\" is not supported. It is kept for export, and requests using it will not be sent.")));
            Auth::Unsupported { kind: kind.into(), raw: a.clone() }
        }
    }
}

// ---------- body ----------
fn parse_body(b: Option<&Value>, req: &mut Request, path: &str, w: &mut Vec<Warning>) {
    let Some(Value::Object(o)) = b else { return };
    let mode = o.get("mode").and_then(|m| m.as_str()).unwrap_or("");
    let data_key = match mode {
        "raw" => "raw",
        "urlencoded" => "urlencoded",
        "formdata" => "formdata",
        "file" => "file",
        _ => "",
    };
    let known = ["mode", data_key];
    let mut extra = rest(o, &known);
    // options that only restate the language are derived data
    let derived = |e: &Map<String, Value>| {
        e.get("options").and_then(|x| x.as_object()).map_or(false, |op| {
            op.len() == 1 && op.get("raw").and_then(|r| r.as_object()).map_or(false, |r| r.len() == 1 && matches!(r.get("language").and_then(|l| l.as_str()), Some("json" | "xml" | "html" | "javascript" | "text")))
        })
    };
    if mode == "raw" && derived(&extra) {
        extra.remove("options");
    }
    let lang = o.get("options").and_then(|x| x.get("raw")).and_then(|x| x.get("language")).and_then(|x| x.as_str()).unwrap_or("").to_string();
    req.body = match mode {
        "" => Body::None,
        "raw" => {
            let text = o.get("raw").map(text_of).unwrap_or_default();
            match lang.as_str() {
                "json" => Body::Json { text },
                "xml" => Body::Raw { text, content_type: Some("application/xml".into()) },
                "html" => Body::Raw { text, content_type: Some("text/html".into()) },
                "javascript" => Body::Raw { text, content_type: Some("application/javascript".into()) },
                _ => Body::Raw { text, content_type: None },
            }
        }
        "urlencoded" => Body::UrlEncoded { fields: kv_list(o.get("urlencoded")) },
        "formdata" => {
            let mut fields = Vec::new();
            for f in o.get("formdata").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let Some(fo) = f.as_object() else { continue };
                let kind = if fo.get("type").and_then(|t| t.as_str()) == Some("file") { "file" } else { "text" };
                let files: Vec<String> = match fo.get("src") {
                    Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
                    Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                    _ => vec![],
                };
                for p in &files {
                    if !std::path::Path::new(p).is_file() {
                        w.push(Warning::new(path, "missing-file", format!("File not found on this machine: {p}. Re-select it before running.")));
                    }
                }
                fields.push(FormField {
                    key: fo.get("key").map(text_of).unwrap_or_default(),
                    kind: kind.into(),
                    value: fo.get("value").map(text_of).unwrap_or_default(),
                    files,
                    content_type: fo.get("contentType").and_then(|c| c.as_str()).map(String::from),
                    enabled: !fo.get("disabled").and_then(|d| d.as_bool()).unwrap_or(false),
                    description: fo.get("description").map(|d| desc(Some(d))).filter(|d| !d.is_empty()),
                    extra: rest(fo, &["key", "type", "value", "src", "contentType", "disabled", "description"]),
                });
            }
            Body::FormData { fields }
        }
        "file" => {
            let f = o.get("file");
            let src = f.and_then(|f| f.get("src")).and_then(|s| s.as_str()).map(String::from);
            if let Some(p) = &src {
                if !std::path::Path::new(p).is_file() {
                    w.push(Warning::new(path, "missing-file", format!("File not found on this machine: {p}. Re-select it before running.")));
                }
            } else if f.and_then(|f| f.get("content")).is_some() {
                w.push(Warning::new(path, "body", "Inline binary content is not supported; the file body was kept for export only."));
                req.cannot_run.push("binary body with inline content".into());
                extra.insert("file".into(), f.cloned().unwrap_or_default());
            }
            if let Some(Value::Object(fo)) = f {
                let r = rest(fo, &["src"]);
                if !r.is_empty() && !extra.contains_key("file") {
                    extra.insert("fileExtra".into(), Value::Object(r));
                }
            }
            Body::Binary { path: src }
        }
        other => {
            w.push(Warning::new(path, "unsupported", format!("Body type \"{other}\" is not supported. It is kept for export and the request is marked \"cannot run\".")));
            req.cannot_run.push(format!("{other} body"));
            Body::Unsupported { kind: other.into(), raw: Value::Object(o.clone()) }
        }
    };
    if !matches!(req.body, Body::Unsupported { .. }) {
        put(&mut req.preserved, "body", extra);
    }
}

// ---------- url ----------
fn parse_url(u: Option<&Value>, req: &mut Request) {
    match u {
        Some(Value::String(s)) => {
            let (base, q) = volley_core::curl::split_query(s);
            req.url = base;
            req.query = q;
        }
        Some(Value::Object(o)) => {
            let raw = match o.get("raw").and_then(|r| r.as_str()) {
                Some(r) => r.to_string(),
                None => build_raw(o),
            };
            let (base, q) = volley_core::curl::split_query(&raw);
            req.url = base;
            req.query = match o.get("query") {
                Some(Value::Array(_)) => kv_list(o.get("query")),
                _ => q,
            };
            req.path_vars = kv_list(o.get("variable"));
            put(&mut req.preserved, "url", rest(o, &["raw", "protocol", "host", "path", "port", "query", "variable"]));
        }
        _ => {}
    }
}

fn build_raw(o: &Map<String, Value>) -> String {
    let join = |v: Option<&Value>, sep: &str| match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().map(|x| if let Some(s) = x.as_str() { s.to_string() } else { x.get("value").map(text_of).unwrap_or_default() }).collect::<Vec<_>>().join(sep),
        _ => String::new(),
    };
    let mut s = String::new();
    if let Some(p) = st(&Value::Object(o.clone()), "protocol") {
        s.push_str(p);
        s.push_str("://");
    }
    s.push_str(&join(o.get("host"), "."));
    if let Some(p) = o.get("port").map(text_of).filter(|p| !p.is_empty()) {
        s.push(':');
        s.push_str(&p);
    }
    let path = join(o.get("path"), "/");
    if !path.is_empty() {
        s.push('/');
        s.push_str(&path);
    }
    s
}

// ---------- events ----------
/// Returns (user scripts, assertions).
fn parse_events(ev: Option<&Value>) -> (Vec<ScriptEvent>, Vec<Assertion>) {
    let mut scripts = Vec::new();
    let mut asserts = Vec::new();
    let Some(Value::Array(a)) = ev else { return (scripts, asserts) };
    for e in a {
        let listen = st(e, "listen").unwrap_or("").to_string();
        let mut raw = e.clone();
        if listen == "test" {
            if let Some(exec) = e.get("script").and_then(|s| s.get("exec")).and_then(|x| x.as_array()) {
                let lines: Vec<String> = exec.iter().map(text_of).collect();
                if let Some(bi) = lines.iter().position(|l| l.starts_with(ASSERT_BEGIN)) {
                    if let Some(ei) = lines.iter().position(|l| l.trim_end() == ASSERT_END) {
                        if ei > bi {
                            if let Ok(j) = serde_json::from_str::<Value>(&lines[bi][ASSERT_BEGIN.len()..]) {
                                if let Ok(list) = serde_json::from_value::<Vec<Assertion>>(j.get("assertions").cloned().unwrap_or_default()) {
                                    asserts.extend(list);
                                    let pad = j.get("pad").and_then(|p| p.as_bool()).unwrap_or(false);
                                    let mut kept: Vec<String> = lines[..bi].to_vec();
                                    if pad && kept.last().map_or(false, |l| l.is_empty()) {
                                        kept.pop();
                                    }
                                    kept.extend_from_slice(&lines[ei + 1..]);
                                    if kept.iter().all(|l| l.trim().is_empty()) {
                                        continue;
                                    }
                                    raw["script"]["exec"] = json!(kept);
                                }
                            }
                        }
                    }
                }
            }
        }
        scripts.push(ScriptEvent { listen, raw });
    }
    (scripts, asserts)
}

fn script_is_meaningful(e: &ScriptEvent) -> bool {
    e.raw.get("script").and_then(|s| s.get("exec")).map_or(true, |x| match x {
        Value::Array(a) => a.iter().any(|l| !text_of(l).trim().is_empty()),
        Value::String(s) => !s.trim().is_empty(),
        _ => true,
    })
}

// ---------- items ----------
struct Ctx {
    w: Vec<Warning>,
    folders: usize,
    requests: usize,
}

fn parse_items(items: Option<&Value>, path: &str, cx: &mut Ctx) -> Vec<Node> {
    let Some(Value::Array(a)) = items else { return vec![] };
    a.iter().filter_map(|i| i.as_object().map(|o| parse_item(o, path, cx))).collect()
}

fn parse_item(o: &Map<String, Value>, parent: &str, cx: &mut Ctx) -> Node {
    let name = o.get("name").map(text_of).filter(|n| !n.is_empty()).unwrap_or_else(|| "Untitled".into());
    let path = if parent.is_empty() { name.clone() } else { format!("{parent} / {name}") };
    let ov = Value::Object(o.clone());
    if o.contains_key("item") && !o.contains_key("request") {
        cx.folders += 1;
        let (scripts, _) = parse_events(o.get("event"));
        for s in scripts.iter().filter(|s| script_is_meaningful(s)) {
            cx.w.push(Warning::new(&path, "script", format!("The {} script on this folder is kept for export and never executed.", s.listen)));
        }
        let auth = parse_auth(o.get("auth"), Auth::Inherit, &path, &mut cx.w);
        let children = parse_items(o.get("item"), &path, cx);
        return Node::Folder(Folder {
            id: new_id(),
            name,
            description: desc(o.get("description")),
            auth,
            variables: variables(o.get("variable")),
            children,
            scripts,
            preserved: rest(o, &["id", "name", "description", "item", "auth", "variable", "event"]),
        });
    }
    cx.requests += 1;
    let mut req = Request { id: new_id(), name, method: "GET".into(), ..Default::default() };
    let r_owned;
    let r: &Map<String, Value> = match o.get("request") {
        Some(Value::Object(r)) => r,
        Some(Value::String(s)) => {
            r_owned = Map::from_iter([("url".to_string(), Value::String(s.clone()))]);
            &r_owned
        }
        _ => {
            r_owned = Map::new();
            &r_owned
        }
    };
    req.method = r.get("method").map(text_of).filter(|m| !m.is_empty()).unwrap_or_else(|| "GET".into());
    req.description = desc(r.get("description").or_else(|| o.get("description")));
    req.headers = kv_list(r.get("header"));
    parse_url(r.get("url"), &mut req);
    parse_body(r.get("body"), &mut req, &path, &mut cx.w);
    req.auth = parse_auth(r.get("auth"), Auth::Inherit, &path, &mut cx.w);
    let (scripts, asserts) = parse_events(o.get("event"));
    for s in scripts.iter().filter(|s| script_is_meaningful(s)) {
        cx.w.push(Warning::new(&path, "script", format!("The {} script is kept for export and never executed.", s.listen)));
    }
    req.scripts = scripts;
    req.assertions = asserts;
    let _ = ov;
    put(&mut req.preserved, "item", rest(o, &["id", "name", "description", "request", "response", "event"]));
    put(&mut req.preserved, "request", rest(r, &["method", "header", "url", "body", "auth", "description"]));
    if let Some(resp @ Value::Array(a)) = o.get("response") {
        if !a.is_empty() {
            req.preserved.insert("response".into(), resp.clone());
        }
    }
    if matches!(req.auth, Auth::Unsupported { .. }) {
        req.cannot_run.push("unsupported auth".into());
    }
    Node::Request(req)
}

pub fn parse_collection_value(v: &Value) -> Result<Imported, ImportError> {
    let info = v.get("info").and_then(|i| i.as_object()).ok_or(ImportError::NotRecognised)?;
    let schema = info.get("schema").and_then(|s| s.as_str()).unwrap_or("");
    if schema.is_empty() {
        return Err(ImportError::UnknownSchema("missing info.schema".into()));
    }
    if !(schema.contains("/collection/v2.1") || schema.contains("/collection/v2.0")) {
        return Err(ImportError::UnknownSchema(schema.into()));
    }
    let mut cx = Ctx { w: vec![], folders: 0, requests: 0 };
    let name = info.get("name").map(text_of).filter(|n| !n.is_empty()).unwrap_or_else(|| "Imported collection".into());
    let auth = parse_auth(v.get("auth"), Auth::None, &name, &mut cx.w);
    let (scripts, _) = parse_events(v.get("event"));
    for s in scripts.iter().filter(|s| script_is_meaningful(s)) {
        cx.w.push(Warning::new(&name, "script", format!("The collection {} script is kept for export and never executed.", s.listen)));
    }
    let children = parse_items(v.get("item"), "", &mut cx);
    let mut preserved = rest(v.as_object().unwrap(), &["info", "item", "variable", "auth", "event"]);
    put(&mut preserved, "info", rest(info, &["name", "description", "schema"]));
    let vars = variables(v.get("variable"));
    let mut nvars = vars.len();
    fn count_vars(n: &[Node]) -> usize {
        n.iter().map(|x| if let Node::Folder(f) = x { f.variables.len() + count_vars(&f.children) } else { 0 }).sum()
    }
    nvars += count_vars(&children);
    let collection = Collection {
        id: new_id(),
        name,
        description: desc(info.get("description")),
        variables: vars,
        auth,
        children,
        scripts,
        preserved,
    };
    // aggregate very long warning lists
    let mut warnings = cx.w;
    if warnings.len() > 500 {
        let extra = warnings.len() - 500;
        warnings.truncate(500);
        warnings.push(Warning::new("", "unsupported", format!("…and {extra} more warnings")));
    }
    Ok(Imported { collection, warnings, folders: cx.folders, requests: cx.requests, variables: nvars })
}

pub fn parse_environment_value(v: &Value) -> (Environment, Vec<Warning>) {
    let o = v.as_object().cloned().unwrap_or_default();
    let name = o.get("name").map(text_of).filter(|n| !n.is_empty()).unwrap_or_else(|| "Imported environment".into());
    let vars = variables(o.get("values"));
    let mut w = Vec::new();
    for x in vars.iter().filter(|x| x.secret && x.value.is_empty()) {
        w.push(Warning::new(&name, "secret", format!("Secret variable \"{}\" has no value in the file; set it after import.", x.key)));
    }
    (Environment { id: new_id(), name, variables: vars, preserved: rest(&o, &["id", "name", "values"]) }, w)
}
