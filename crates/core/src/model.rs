//! Data model shared by every crate. JSON uses camelCase.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Json = Value;
pub type Extra = Map<String, Value>;

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn yes() -> bool {
    true
}
fn is_empty_map(m: &Extra) -> bool {
    m.is_empty()
}

/// A value that must live in the OS keychain, never in the database or an export.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    #[serde(default)]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

impl Secret {
    pub fn new(v: impl Into<String>) -> Self {
        Secret { value: v.into(), secret_ref: None }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeyVal {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Unknown fields kept for lossless re-export.
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub extra: Extra,
}

impl KeyVal {
    pub fn new(k: &str, v: &str) -> Self {
        KeyVal { key: k.into(), value: v.into(), enabled: true, description: None, extra: Extra::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormField {
    pub key: String,
    /// "text" or "file"
    #[serde(default = "text_kind")]
    pub kind: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub extra: Extra,
}
fn text_kind() -> String {
    "text".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Body {
    None,
    Json { text: String },
    Raw { text: String, #[serde(default, skip_serializing_if = "Option::is_none")] content_type: Option<String> },
    UrlEncoded { fields: Vec<KeyVal> },
    FormData { fields: Vec<FormField> },
    Binary { path: Option<String> },
    /// Kept for re-export, cannot run (e.g. GraphQL).
    Unsupported { kind: String, raw: Value },
}
impl Default for Body {
    fn default() -> Self {
        Body::None
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AuthField {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TokenEndpoint {
    pub url: String,
    #[serde(default = "post")]
    pub method: String,
    #[serde(default)]
    pub headers: Vec<KeyVal>,
    /// "json" or "form"
    #[serde(default = "json_enc")]
    pub encoding: String,
    #[serde(default)]
    pub fields: Vec<AuthField>,
    #[serde(default = "token_path")]
    pub token_path: String,
    #[serde(default)]
    pub expiry_path: Option<String>,
    #[serde(default)]
    pub refresh_token_path: Option<String>,
    /// Name of the refresh-token field sent when refreshing.
    #[serde(default = "refresh_field")]
    pub refresh_field: String,
    #[serde(default = "auth_header")]
    pub header: String,
    #[serde(default = "bearer_prefix")]
    pub prefix: String,
}
fn post() -> String {
    "POST".into()
}
fn json_enc() -> String {
    "json".into()
}
fn token_path() -> String {
    "$.access_token".into()
}
fn refresh_field() -> String {
    "refresh_token".into()
}
pub fn auth_header() -> String {
    "Authorization".into()
}
pub fn bearer_prefix() -> String {
    "Bearer ".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Auth {
    /// Use the parent folder / collection auth.
    Inherit,
    None,
    Bearer {
        token: Secret,
        #[serde(default = "auth_header")]
        header: String,
        #[serde(default = "bearer_prefix")]
        prefix: String,
    },
    TokenEndpoint(TokenEndpoint),
    /// Kept for re-export, never sent. `kind` is the original auth type name.
    Unsupported { kind: String, raw: Value },
}
impl Default for Auth {
    fn default() -> Self {
        Auth::Inherit
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AssertionKind {
    StatusEquals { value: u16 },
    ResponseTimeUnder { ms: u64 },
    HeaderPresent { name: String },
    JsonPathEquals { path: String, value: String },
    JsonPathContains { path: String, value: String },
    JsonPathExists { path: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Assertion {
    #[serde(default = "new_id")]
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: AssertionKind,
}

/// Script event kept verbatim (never executed).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScriptEvent {
    pub listen: String,
    pub raw: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "get")]
    pub method: String,
    /// Base URL without the query string.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub query: Vec<KeyVal>,
    #[serde(default)]
    pub path_vars: Vec<KeyVal>,
    #[serde(default)]
    pub headers: Vec<KeyVal>,
    #[serde(default)]
    pub body: Body,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    #[serde(default)]
    pub scripts: Vec<ScriptEvent>,
    /// Why this request cannot run (unsupported body, auth, ...). Empty when it can.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cannot_run: Vec<String>,
    /// Unknown interchange fields preserved for re-export.
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub preserved: Extra,
}
fn get() -> String {
    "GET".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub children: Vec<Node>,
    #[serde(default)]
    pub scripts: Vec<ScriptEvent>,
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub preserved: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Node {
    Folder(Folder),
    Request(Request),
}
impl Node {
    pub fn id(&self) -> &str {
        match self {
            Node::Folder(f) => &f.id,
            Node::Request(r) => &r.id,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub children: Vec<Node>,
    #[serde(default)]
    pub scripts: Vec<ScriptEvent>,
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub preserved: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub preserved: Extra,
}

impl Collection {
    pub fn count(&self) -> (usize, usize) {
        fn walk(n: &[Node], f: &mut usize, r: &mut usize) {
            for x in n {
                match x {
                    Node::Folder(fo) => {
                        *f += 1;
                        walk(&fo.children, f, r)
                    }
                    Node::Request(_) => *r += 1,
                }
            }
        }
        let (mut f, mut r) = (0, 0);
        walk(&self.children, &mut f, &mut r);
        (f, r)
    }

    /// Visit every request with the chain of ancestor folders (outermost first).
    pub fn for_each_request<'a>(&'a self, mut cb: impl FnMut(&[&'a Folder], &'a Request)) {
        fn walk<'a>(nodes: &'a [Node], chain: &mut Vec<&'a Folder>, cb: &mut dyn FnMut(&[&'a Folder], &'a Request)) {
            for n in nodes {
                match n {
                    Node::Folder(f) => {
                        chain.push(f);
                        walk(&f.children, chain, cb);
                        chain.pop();
                    }
                    Node::Request(r) => cb(chain, r),
                }
            }
        }
        let mut chain = Vec::new();
        walk(&self.children, &mut chain, &mut cb);
    }

    /// Find a request and its ancestor folders.
    pub fn find_request(&self, id: &str) -> Option<(Vec<&Folder>, &Request)> {
        let mut found = None;
        self.for_each_request(|c, r| {
            if r.id == id {
                found = Some((c.to_vec(), r));
            }
        });
        found
    }

    pub fn find_folder(&self, id: &str) -> Option<&Folder> {
        fn walk<'a>(n: &'a [Node], id: &str) -> Option<&'a Folder> {
            for x in n {
                if let Node::Folder(f) = x {
                    if f.id == id {
                        return Some(f);
                    }
                    if let Some(r) = walk(&f.children, id) {
                        return Some(r);
                    }
                }
            }
            None
        }
        walk(&self.children, id)
    }

    /// Effective auth: closest non-inherit auth walking request -> folders -> collection.
    pub fn effective_auth<'a>(&'a self, chain: &[&'a Folder], req: &'a Request) -> &'a Auth {
        if !matches!(req.auth, Auth::Inherit) {
            return &req.auth;
        }
        for f in chain.iter().rev() {
            if !matches!(f.auth, Auth::Inherit) {
                return &f.auth;
            }
        }
        &self.auth
    }

    /// Give every collection/folder/request a fresh id (used by duplicate).
    pub fn regenerate_ids(&mut self) {
        fn walk(n: &mut [Node]) {
            for x in n {
                match x {
                    Node::Folder(f) => {
                        f.id = new_id();
                        walk(&mut f.children)
                    }
                    Node::Request(r) => r.id = new_id(),
                }
            }
        }
        self.id = new_id();
        walk(&mut self.children);
    }
}
