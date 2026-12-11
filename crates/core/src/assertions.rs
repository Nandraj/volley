//! No-code assertions evaluated against a response.
use crate::model::*;
use serde::Serialize;
use serde_json::Value;
use serde_json_path::JsonPath;

pub struct ResponseView<'a> {
    pub status: u16,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
    pub duration_ms: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AssertionResult {
    pub id: String,
    pub label: String,
    pub passed: bool,
    pub message: String,
}

pub fn label(k: &AssertionKind) -> String {
    match k {
        AssertionKind::StatusEquals { value } => format!("Status equals {value}"),
        AssertionKind::ResponseTimeUnder { ms } => format!("Response time under {ms} ms"),
        AssertionKind::HeaderPresent { name } => format!("Header {name} is present"),
        AssertionKind::JsonPathEquals { path, value } => format!("{path} equals {value}"),
        AssertionKind::JsonPathContains { path, value } => format!("{path} contains {value}"),
        AssertionKind::JsonPathExists { path } => format!("{path} exists"),
    }
}

fn query(body: &[u8], path: &str) -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| format!("body is not JSON: {e}"))?;
    let p = JsonPath::parse(path).map_err(|e| format!("bad JSON path: {e}"))?;
    Ok(p.query(&v).all().into_iter().cloned().collect())
}

fn loosely_equal(node: &Value, expected: &str) -> bool {
    if let Ok(e) = serde_json::from_str::<Value>(expected) {
        if &e == node {
            return true;
        }
    }
    match node {
        Value::String(s) => s == expected,
        other => other.to_string() == expected,
    }
}

fn contains(node: &Value, needle: &str) -> bool {
    match node {
        Value::String(s) => s.contains(needle),
        Value::Array(a) => a.iter().any(|x| loosely_equal(x, needle)),
        Value::Object(o) => o.contains_key(needle),
        other => other.to_string().contains(needle),
    }
}

pub fn evaluate(list: &[Assertion], r: &ResponseView) -> Vec<AssertionResult> {
    list.iter()
        .filter(|a| a.enabled)
        .map(|a| {
            let (passed, message) = match &a.kind {
                AssertionKind::StatusEquals { value } => (r.status == *value, format!("status was {}", r.status)),
                AssertionKind::ResponseTimeUnder { ms } => {
                    (r.duration_ms < *ms as f64, format!("took {:.0} ms", r.duration_ms))
                }
                AssertionKind::HeaderPresent { name } => {
                    let ok = r.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
                    (ok, if ok { "present".into() } else { "header missing".into() })
                }
                AssertionKind::JsonPathEquals { path, value } => match query(r.body, path) {
                    Ok(n) if n.is_empty() => (false, "path matched nothing".into()),
                    Ok(n) => (n.iter().any(|x| loosely_equal(x, value)), format!("found {}", short(&n))),
                    Err(e) => (false, e),
                },
                AssertionKind::JsonPathContains { path, value } => match query(r.body, path) {
                    Ok(n) if n.is_empty() => (false, "path matched nothing".into()),
                    Ok(n) => (n.iter().any(|x| contains(x, value)), format!("found {}", short(&n))),
                    Err(e) => (false, e),
                },
                AssertionKind::JsonPathExists { path } => match query(r.body, path) {
                    Ok(n) => (!n.is_empty(), format!("{} match(es)", n.len())),
                    Err(e) => (false, e),
                },
            };
            AssertionResult { id: a.id.clone(), label: label(&a.kind), passed, message }
        })
        .collect()
}

fn short(n: &[Value]) -> String {
    let s = serde_json::to_string(n).unwrap_or_default();
    if s.chars().count() > 80 {
        format!("{}…", s.chars().take(80).collect::<String>())
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(k: AssertionKind) -> Assertion {
        Assertion { id: "x".into(), enabled: true, kind: k }
    }
    #[test]
    fn all_kinds() {
        let h = vec![("Content-Type".to_string(), "application/json".to_string())];
        let body = br#"{"user":{"id":7,"name":"ann","tags":["a","b"]}}"#;
        let r = ResponseView { status: 200, headers: &h, body, duration_ms: 12.0 };
        let list = vec![
            a(AssertionKind::StatusEquals { value: 200 }),
            a(AssertionKind::StatusEquals { value: 201 }),
            a(AssertionKind::ResponseTimeUnder { ms: 50 }),
            a(AssertionKind::HeaderPresent { name: "content-type".into() }),
            a(AssertionKind::HeaderPresent { name: "x-nope".into() }),
            a(AssertionKind::JsonPathEquals { path: "$.user.id".into(), value: "7".into() }),
            a(AssertionKind::JsonPathEquals { path: "$.user.name".into(), value: "ann".into() }),
            a(AssertionKind::JsonPathContains { path: "$.user.tags".into(), value: "b".into() }),
            a(AssertionKind::JsonPathExists { path: "$.user.zzz".into() }),
        ];
        let res: Vec<bool> = evaluate(&list, &r).iter().map(|x| x.passed).collect();
        assert_eq!(res, vec![true, false, true, true, false, true, true, true, false]);
    }
}
