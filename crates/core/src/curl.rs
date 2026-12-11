//! cURL command import / export.
use crate::model::*;

pub fn parse(cmd: &str) -> Result<Request, String> {
    let cleaned = cmd.replace("\\\r\n", " ").replace("\\\n", " ");
    let toks = shell_words::split(cleaned.trim()).map_err(|e| format!("cannot parse command: {e}"))?;
    let mut it = toks.into_iter().peekable();
    match it.next() {
        Some(c) if c == "curl" => {}
        _ => return Err("command must start with curl".into()),
    }
    let mut req = Request { name: "Imported request".into(), method: String::new(), ..Default::default() };
    let mut data: Vec<String> = Vec::new();
    let mut form: Vec<FormField> = Vec::new();
    let mut urlenc: Vec<String> = Vec::new();
    let mut get_mode = false;
    let mut url = String::new();
    while let Some(t) = it.next() {
        let val = |it: &mut std::iter::Peekable<std::vec::IntoIter<String>>| it.next().ok_or(format!("missing value after {t}"));
        match t.as_str() {
            "-X" | "--request" => req.method = val(&mut it)?.to_uppercase(),
            "-H" | "--header" => {
                let h = val(&mut it)?;
                if let Some((k, v)) = h.split_once(':') {
                    req.headers.push(KeyVal::new(k.trim(), v.trim()));
                }
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii" => data.push(val(&mut it)?),
            "--data-urlencode" => urlenc.push(val(&mut it)?),
            "-F" | "--form" | "--form-string" => {
                let f = val(&mut it)?;
                if let Some((k, v)) = f.split_once('=') {
                    if let (Some(p), false) = (v.strip_prefix('@'), t == "--form-string") {
                        let p = p.split(';').next().unwrap_or(p);
                        form.push(FormField { key: k.into(), kind: "file".into(), files: vec![p.into()], enabled: true, ..Default::default() });
                    } else {
                        form.push(FormField { key: k.into(), value: v.into(), enabled: true, ..Default::default() });
                    }
                }
            }
            "-u" | "--user" => {
                let u = val(&mut it)?;
                req.headers.push(KeyVal::new("Authorization", &format!("Basic {}", b64(u.as_bytes()))));
            }
            "-A" | "--user-agent" => req.headers.push(KeyVal::new("User-Agent", &val(&mut it)?)),
            "-b" | "--cookie" => req.headers.push(KeyVal::new("Cookie", &val(&mut it)?)),
            "-e" | "--referer" => req.headers.push(KeyVal::new("Referer", &val(&mut it)?)),
            "--url" => url = val(&mut it)?,
            "-I" | "--head" => req.method = "HEAD".into(),
            "-G" | "--get" => get_mode = true,
            "-o" | "--output" | "-m" | "--max-time" | "--connect-timeout" | "--proxy" | "-x" | "--cacert" | "-w" => {
                let _ = val(&mut it)?;
            }
            s if s.starts_with('-') => {} // flags like -L -k -s -i --compressed
            s => {
                if url.is_empty() {
                    url = s.to_string()
                }
            }
        }
    }
    if url.is_empty() {
        return Err("no URL found".into());
    }
    let (base, q) = split_query(&url);
    req.url = base;
    req.query = q;
    if !form.is_empty() {
        req.body = Body::FormData { fields: form };
    } else if !data.is_empty() || !urlenc.is_empty() {
        let joined = data.iter().cloned().chain(urlenc.iter().map(|d| enc_pair(d))).collect::<Vec<_>>().join("&");
        if get_mode {
            for p in joined.split('&') {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                req.query.push(KeyVal::new(k, v));
            }
        } else {
            let ct = req.headers.iter().find(|h| h.key.eq_ignore_ascii_case("content-type")).map(|h| h.value.to_lowercase()).unwrap_or_default();
            let t = joined.trim_start();
            req.body = if ct.contains("x-www-form-urlencoded") || (ct.is_empty() && !t.starts_with('{') && !t.starts_with('[') && joined.contains('=')) {
                Body::UrlEncoded { fields: joined.split('&').map(|p| { let (k, v) = p.split_once('=').unwrap_or((p, "")); KeyVal::new(&dec(k), &dec(v)) }).collect() }
            } else if ct.contains("json") || t.starts_with('{') || t.starts_with('[') {
                Body::Json { text: joined }
            } else {
                Body::Raw { text: joined, content_type: None }
            };
        }
    }
    if req.method.is_empty() {
        req.method = if matches!(req.body, Body::None) { "GET" } else { "POST" }.into();
    }
    req.name = format!("{} {}", req.method, req.url);
    Ok(req)
}

fn enc_pair(d: &str) -> String {
    match d.split_once('=') {
        Some((k, v)) => format!("{}={}", k, urlencoding::encode(v)),
        None => urlencoding::encode(d).into_owned(),
    }
}
fn dec(s: &str) -> String {
    urlencoding::decode(&s.replace('+', " ")).map(|c| c.into_owned()).unwrap_or_else(|_| s.to_string())
}
fn b64(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(b)
}

pub fn split_query(url: &str) -> (String, Vec<KeyVal>) {
    let (base, frag_free) = match url.split_once('#') {
        Some((a, _)) => (a, a),
        None => (url, url),
    };
    let _ = base;
    match frag_free.split_once('?') {
        None => (frag_free.to_string(), vec![]),
        Some((b, q)) => (
            b.to_string(),
            q.split('&').filter(|p| !p.is_empty()).map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                KeyVal::new(&dec(k), &dec(v))
            }).collect(),
        ),
    }
}

fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Export a request as a cURL command. Variables are left as `{{name}}`.
pub fn export(r: &Request) -> String {
    let mut url = r.url.clone();
    let qs: Vec<String> = r.query.iter().filter(|k| k.enabled).map(|k| format!("{}={}", urlencoding::encode(&k.key), urlencoding::encode(&k.value))).collect();
    if !qs.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&qs.join("&"));
    }
    let mut parts = vec![format!("curl -X {} {}", r.method, q(&url))];
    for h in r.headers.iter().filter(|h| h.enabled) {
        parts.push(format!("-H {}", q(&format!("{}: {}", h.key, h.value))));
    }
    match &r.body {
        Body::Json { text } | Body::Raw { text, .. } => parts.push(format!("--data-raw {}", q(text))),
        Body::UrlEncoded { fields } => {
            for f in fields.iter().filter(|f| f.enabled) {
                parts.push(format!("--data-urlencode {}", q(&format!("{}={}", f.key, f.value))));
            }
        }
        Body::FormData { fields } => {
            for f in fields.iter().filter(|f| f.enabled) {
                if f.kind == "file" {
                    for p in &f.files {
                        parts.push(format!("-F {}", q(&format!("{}=@{}", f.key, p))));
                    }
                } else {
                    parts.push(format!("-F {}", q(&format!("{}={}", f.key, f.value))));
                }
            }
        }
        Body::Binary { path: Some(p) } => parts.push(format!("--data-binary {}", q(&format!("@{p}")))),
        _ => {}
    }
    parts.join(" \\\n  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_json_post() {
        let r = parse(r#"curl -X POST 'https://x.io/a?b=1' -H 'Content-Type: application/json' -d '{"a":1}'"#).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.url, "https://x.io/a");
        assert_eq!(r.query[0].key, "b");
        assert!(matches!(r.body, Body::Json { .. }));
    }
    #[test]
    fn parses_form_file_and_roundtrips() {
        let r = parse("curl https://x.io/up \\\n -F 'file=@/tmp/a.png' -F name=bob").unwrap();
        assert_eq!(r.method, "POST");
        let Body::FormData { fields } = &r.body else { panic!() };
        assert_eq!(fields[0].files, vec!["/tmp/a.png"]);
        let again = parse(&export(&r)).unwrap();
        assert_eq!(again.body, r.body);
    }
}
