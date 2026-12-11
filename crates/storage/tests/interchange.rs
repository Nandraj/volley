use serde_json::{json, Value};
use volley_core::*;
use volley_storage::db::ImportAction;
use volley_storage::interchange::export::*;
use volley_storage::interchange::import::*;
use volley_storage::interchange::*;
use volley_storage::Db;

fn fixture() -> (String, tempfile::NamedTempFile) {
    let f = tempfile::NamedTempFile::new().unwrap();
    let text = include_str!("fixtures/full.collection.json").replace("__SCHEMA__", SCHEMA_URL).replace("__EXISTING_FILE__", &f.path().display().to_string().replace('\\', "\\\\"));
    (text, f)
}
fn strip_ids(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.remove("id");
            o.remove("secretRef");
            o.values_mut().for_each(strip_ids)
        }
        Value::Array(a) => a.iter_mut().for_each(strip_ids),
        _ => {}
    }
}
fn norm<T: serde::Serialize>(c: &T) -> Value {
    let mut v = serde_json::to_value(c).unwrap();
    strip_ids(&mut v);
    v
}
fn validator() -> jsonschema::Validator {
    let schema: Value = serde_json::from_str(include_str!("fixtures/collection-v2.1.0.schema.json")).unwrap();
    jsonschema::draft4::new(&schema).expect("schema compiles")
}
fn assert_valid(v: &Value) {
    let val = validator();
    let errs: Vec<String> = val.iter_errors(v).map(|e| format!("{} at {}", e, e.instance_path())).collect();
    assert!(errs.is_empty(), "schema errors: {errs:#?}");
}

#[test]
fn import_preview_counts_and_warnings() {
    let (text, _f) = fixture();
    let imp = parse_collection(&text).unwrap();
    assert_eq!(imp.collection.name, "Shop API");
    assert_eq!(imp.folders, 5);
    assert_eq!(imp.requests, 12);
    assert_eq!(imp.variables, 3 + 1);
    let kinds: Vec<&str> = imp.warnings.iter().map(|w| w.kind.as_str()).collect();
    for k in ["script", "auth", "unsupported", "missing-file"] {
        assert!(kinds.contains(&k), "missing warning kind {k}: {kinds:?}");
    }
    // existing file is not flagged, missing ones are
    let missing: Vec<_> = imp.warnings.iter().filter(|w| w.kind == "missing-file").collect();
    assert_eq!(missing.len(), 2);
    // graphql kept and marked cannot-run
    let (_, gql) = imp.collection.find_request(&find_id(&imp.collection, "GraphQL")).unwrap();
    assert!(!gql.cannot_run.is_empty());
    assert!(matches!(gql.body, Body::Unsupported { .. }));
}

fn find_id(c: &Collection, name: &str) -> String {
    let mut id = String::new();
    c.for_each_request(|_, r| {
        if r.name == name {
            id = r.id.clone()
        }
    });
    id
}

#[test]
fn field_mapping() {
    let (text, _f) = fixture();
    let c = parse_collection(&text).unwrap().collection;
    let (_, r) = c.find_request(&find_id(&c, "Get user")).unwrap();
    assert_eq!(r.method, "GET");
    assert_eq!(r.url, "{{baseUrl}}/users/:id");
    assert_eq!(r.query.len(), 2);
    assert!(!r.query[1].enabled);
    assert_eq!(r.path_vars[0].key, "id");
    assert!(!r.headers[1].enabled);
    assert_eq!(r.scripts.len(), 2);
    assert!(matches!(c.auth, Auth::Bearer { .. }));
    let (chain, own) = c.find_request(&find_id(&c, "Own bearer")).unwrap();
    assert!(matches!(c.effective_auth(&chain, own), Auth::Bearer { .. }));
    let (chain, inh) = c.find_request(&find_id(&c, "Inherits basic")).unwrap();
    assert!(matches!(c.effective_auth(&chain, inh), Auth::Unsupported { kind, .. } if kind == "basic"));
    let (_, none) = c.find_request(&find_id(&c, "No auth")).unwrap();
    assert_eq!(none.auth, Auth::None);
    let (_, j) = c.find_request(&find_id(&c, "Create user (json)")).unwrap();
    assert!(matches!(j.body, Body::Json { .. }));
    let (_, up) = c.find_request(&find_id(&c, "Upload multi")).unwrap();
    let Body::FormData { fields } = &up.body else { panic!() };
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[2].files.len(), 2);
    assert!(!fields[3].enabled);
    assert!(c.variables[1].secret);
    assert!(!c.variables[2].enabled);
}

#[test]
fn roundtrip_is_lossless_with_secrets() {
    let (text, _f) = fixture();
    let a = parse_collection(&text).unwrap().collection;
    let ex = export_collection(&a, ExportOptions { include_secrets: true });
    assert_valid(&ex.json);
    let b = parse_collection(&ex.json.to_string()).unwrap().collection;
    assert_eq!(norm(&a), norm(&b));
    // and a second export is identical
    let ex2 = export_collection(&b, ExportOptions { include_secrets: true });
    let (mut j1, mut j2) = (ex.json.clone(), ex2.json.clone());
    strip_ids(&mut j1);
    strip_ids(&mut j2);
    assert_eq!(j1, j2);
}

#[test]
fn default_export_is_valid_stable_and_secret_free() {
    let (text, _f) = fixture();
    let a = parse_collection(&text).unwrap().collection;
    let ex = export_collection(&a, ExportOptions::default());
    assert_valid(&ex.json);
    let s = ex.json.to_string();
    assert!(!s.contains("SUPERSECRET"), "secret leaked into export: {}", s.matches("SUPERSECRET").count());
    // placeholders are empty strings, structure kept
    let b = parse_collection(&s).unwrap().collection;
    let ex2 = export_collection(&b, ExportOptions::default());
    let (mut j1, mut j2) = (ex.json.clone(), ex2.json.clone());
    strip_ids(&mut j1);
    strip_ids(&mut j2);
    assert_eq!(j1, j2);
    assert_eq!(a.count(), b.count());
    // warnings mention file paths and blanked secrets
    assert!(ex.warnings.iter().any(|w| w.kind == "file-path"));
    assert!(ex.warnings.iter().any(|w| w.kind == "secret"));
    // unsupported items survive
    assert!(s.contains("graphql") && s.contains("oauth2") && s.contains("console.log('collection pre');"));
    assert!(s.contains("_previewlanguage"));
}

#[test]
fn scripts_are_preserved_verbatim() {
    let (text, _f) = fixture();
    let a = parse_collection(&text).unwrap().collection;
    let ex = export_collection(&a, ExportOptions::default()).json;
    let src: Value = serde_json::from_str(&text).unwrap();
    let get = |v: &Value| v["item"][0]["item"][0]["event"].clone();
    assert_eq!(get(&src), get(&ex));
    assert_eq!(src["event"], ex["event"]);
}

#[test]
fn assertions_become_test_scripts_and_read_back_without_touching_user_scripts() {
    let user_lines = vec!["pm.test('mine', function () {});".to_string()];
    let mut col = Collection { name: "A".into(), ..Default::default() };
    let mut r = Request { name: "r".into(), url: "http://x/y".into(), ..Default::default() };
    r.assertions = vec![
        Assertion { id: "1".into(), enabled: true, kind: AssertionKind::StatusEquals { value: 200 } },
        Assertion { id: "2".into(), enabled: true, kind: AssertionKind::JsonPathEquals { path: "$.a.b[0]".into(), value: "x".into() } },
        Assertion { id: "3".into(), enabled: true, kind: AssertionKind::JsonPathExists { path: "$..deep".into() } },
        Assertion { id: "4".into(), enabled: true, kind: AssertionKind::HeaderPresent { name: "X-A".into() } },
        Assertion { id: "5".into(), enabled: true, kind: AssertionKind::ResponseTimeUnder { ms: 300 } },
        Assertion { id: "6".into(), enabled: true, kind: AssertionKind::JsonPathContains { path: "$.t".into(), value: "q".into() } },
    ];
    r.scripts = vec![ScriptEvent { listen: "test".into(), raw: json!({"listen": "test", "script": {"type": "text/javascript", "exec": user_lines}}) }];
    col.children.push(Node::Request(r));
    let ex = export_collection(&col, ExportOptions::default());
    assert_valid(&ex.json);
    let exec: Vec<String> = ex.json["item"][0]["event"][0]["script"]["exec"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
    assert_eq!(exec[0], "pm.test('mine', function () {});");
    assert!(exec.iter().any(|l| l.contains("pm.response.to.have.status(200)")));
    assert!(exec.iter().any(|l| l.contains(r#"json["a"]["b"][0]"#)));
    assert_eq!(ex.json["item"][0]["event"].as_array().unwrap().len(), 1);
    let back = parse_collection(&ex.json.to_string()).unwrap().collection;
    let (_, r2) = back.find_request(&back.children[0].id().to_string()).unwrap();
    assert_eq!(r2.assertions.len(), 6);
    assert_eq!(r2.assertions[1].kind, AssertionKind::JsonPathEquals { path: "$.a.b[0]".into(), value: "x".into() });
    assert_eq!(r2.scripts.len(), 1);
    assert_eq!(r2.scripts[0].raw["script"]["exec"], json!(["pm.test('mine', function () {});"]));
}

#[test]
fn volley_created_collection_exports_valid_and_roundtrips() {
    let mut col = Collection { name: "Mine".into(), description: "d".into(), ..Default::default() };
    col.variables.push(Variable { key: "k".into(), value: "v".into(), enabled: true, ..Default::default() });
    col.auth = Auth::TokenEndpoint(TokenEndpoint {
        url: "{{k}}/login".into(), method: "POST".into(), headers: vec![], encoding: "json".into(),
        fields: vec![AuthField { key: "username".into(), value: "u".into(), secret: false, secret_ref: None }, AuthField { key: "password".into(), value: "PW-SECRET".into(), secret: true, secret_ref: None }],
        token_path: "$.access_token".into(), expiry_path: Some("$.expires_in".into()), refresh_token_path: Some("$.refresh".into()), refresh_field: "refresh_token".into(), header: "Authorization".into(), prefix: "Bearer ".into(),
    });
    let mut f = Folder { name: "F".into(), id: new_id(), ..Default::default() };
    let mk = |name: &str, body: Body| Node::Request(Request { name: name.into(), method: "POST".into(), url: "http://h:81/p/:id".into(), body, path_vars: vec![KeyVal::new("id", "1")], query: vec![KeyVal::new("a", "b c")], headers: vec![KeyVal::new("X", "y")], ..Default::default() });
    f.children.push(mk("json", Body::Json { text: "{}".into() }));
    f.children.push(mk("raw", Body::Raw { text: "t".into(), content_type: None }));
    f.children.push(mk("form", Body::UrlEncoded { fields: vec![KeyVal::new("a", "1")] }));
    f.children.push(mk("multi", Body::FormData { fields: vec![FormField { key: "f".into(), kind: "file".into(), files: vec!["/a/b.txt".into(), "/c/d.txt".into()], enabled: true, ..Default::default() }, FormField { key: "t".into(), kind: "text".into(), value: "x".into(), enabled: true, ..Default::default() }] }));
    f.children.push(mk("bin", Body::Binary { path: Some("/a/b.bin".into()) }));
    f.children.push(Node::Request(Request { name: "bearer".into(), method: "GET".into(), url: "http://h".into(), auth: Auth::Bearer { token: Secret::new("TOK-SECRET"), header: "X-Token".into(), prefix: "".into() }, ..Default::default() }));
    col.children.push(Node::Folder(f));
    let ex = export_collection(&col, ExportOptions::default());
    assert_valid(&ex.json);
    assert!(!ex.json.to_string().contains("PW-SECRET") && !ex.json.to_string().contains("TOK-SECRET"));
    let with = export_collection(&col, ExportOptions { include_secrets: true });
    assert_valid(&with.json);
    let back = parse_collection(&with.json.to_string()).unwrap().collection;
    assert_eq!(norm(&col), norm(&back));
    assert_eq!(col.count(), back.count());
    // folder export
    let fid = match &col.children[0] { Node::Folder(f) => f.id.clone(), _ => unreachable!() };
    let fe = export_folder(&col, &fid, ExportOptions::default()).unwrap();
    assert_valid(&fe.json);
    assert_eq!(fe.json["info"]["name"], "F");
}

#[test]
fn environments_roundtrip_and_hide_secrets() {
    let (env, w) = match parse_any(&include_str!("fixtures/env.json").replace("__SCOPE_KEY__", ENV_SCOPE_KEY)).unwrap() { Parsed::Environment(e, w) => (e, w), _ => panic!() };
    assert!(w.is_empty());
    assert_eq!(env.variables.len(), 3);
    assert!(env.variables[1].secret && !env.variables[2].enabled);
    let ex = export_environment(&env, ExportOptions::default());
    assert!(!ex.json.to_string().contains("SUPERSECRET"));
    assert_eq!(ex.json["values"][1]["type"], "secret");
    let with = export_environment(&env, ExportOptions { include_secrets: true });
    let (env2, _) = parse_environment_value(&with.json);
    assert_eq!(norm(&env), norm(&env2));
}

#[test]
fn clear_errors() {
    assert!(matches!(parse_any("{nope"), Err(ImportError::InvalidJson(_))));
    assert!(matches!(parse_any(include_str!("fixtures/v3.yaml")), Err(ImportError::V3)));
    let bad = json!({"info": {"name": "x", "schema": "https://example.com/json/collection/v1.0.0/collection.json"}, "item": []});
    assert!(matches!(parse_any(&bad.to_string()), Err(ImportError::UnknownSchema(_))));
    assert!(matches!(parse_any("{\"hello\": 1}"), Err(ImportError::NotRecognised)));
    assert!(matches!(parse_any("[1]"), Err(ImportError::NotRecognised)));
}

#[test]
fn failed_import_changes_nothing() {
    let mut db = Db::memory().unwrap();
    let keep = Collection { name: "keep".into(), ..Default::default() };
    db.save_collection(&keep).unwrap();
    let a = Collection { name: "a".into(), ..Default::default() };
    let dup = Collection { id: a.id.clone(), name: "b".into(), ..Default::default() }; // same primary key -> fails
    let res = db.import_batch(&[(a.clone(), ImportAction::Add), (dup, ImportAction::Add)], &[]);
    assert!(res.is_err());
    let names: Vec<String> = db.list_collections().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(names, vec!["keep"]);
    // replace keeps position, and works in one transaction
    let new = Collection { name: "keep".into(), description: "new".into(), ..Default::default() };
    db.import_batch(&[(new, ImportAction::Replace(keep.id.clone()))], &[]).unwrap();
    let cols = db.list_collections().unwrap();
    assert_eq!(cols.len(), 1);
    assert_eq!(cols[0].description, "new");
}

#[test]
fn imports_1000_requests_quickly() {
    let mut items = vec![];
    for i in 0..1000 {
        items.push(json!({"name": format!("r{i}"), "request": {"method": "GET", "url": {"raw": format!("http://h/{i}")}}}));
    }
    let c = json!({"info": {"name": "big", "schema": SCHEMA_URL}, "item": [{"name": "f", "item": items}]});
    let t = std::time::Instant::now();
    let imp = parse_collection(&c.to_string()).unwrap();
    assert_eq!(imp.requests, 1000);
    let mut db = Db::memory().unwrap();
    db.import_batch(&[(imp.collection, ImportAction::Add)], &[]).unwrap();
    assert!(t.elapsed().as_millis() < 2000, "{:?}", t.elapsed());
}
