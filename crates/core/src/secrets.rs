//! Secret storage abstraction. The app uses the OS keychain; tests use memory.
use crate::model::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str);
}

#[derive(Default)]
pub struct MemStore(pub Mutex<HashMap<String, String>>);
impl SecretStore for MemStore {
    fn get(&self, k: &str) -> Option<String> {
        self.0.lock().unwrap().get(k).cloned()
    }
    fn set(&self, k: &str, v: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(k.into(), v.into());
        Ok(())
    }
    fn delete(&self, k: &str) {
        self.0.lock().unwrap().remove(k);
    }
}

pub struct Slot<'a> {
    pub value: &'a mut String,
    pub secret_ref: &'a mut Option<String>,
}

fn visit_auth(a: &mut Auth, f: &mut dyn FnMut(Slot)) {
    match a {
        Auth::Bearer { token, .. } => f(Slot { value: &mut token.value, secret_ref: &mut token.secret_ref }),
        Auth::TokenEndpoint(t) => {
            for fld in t.fields.iter_mut().filter(|x| x.secret) {
                f(Slot { value: &mut fld.value, secret_ref: &mut fld.secret_ref })
            }
        }
        _ => {}
    }
}
pub fn visit_request(r: &mut Request, f: &mut dyn FnMut(Slot)) {
    visit_auth(&mut r.auth, f);
}
pub fn visit_variables(v: &mut [Variable], f: &mut dyn FnMut(Slot)) {
    visit_vars(v, f)
}
fn visit_vars(v: &mut [Variable], f: &mut dyn FnMut(Slot)) {
    for x in v.iter_mut().filter(|x| x.secret) {
        f(Slot { value: &mut x.value, secret_ref: &mut x.secret_ref })
    }
}
fn visit_nodes(n: &mut [Node], f: &mut dyn FnMut(Slot)) {
    for x in n {
        match x {
            Node::Folder(fo) => {
                visit_auth(&mut fo.auth, f);
                visit_vars(&mut fo.variables, f);
                visit_nodes(&mut fo.children, f)
            }
            Node::Request(r) => {
                visit_auth(&mut r.auth, f);
            }
        }
    }
}
pub fn visit_collection(c: &mut Collection, f: &mut dyn FnMut(Slot)) {
    visit_auth(&mut c.auth, f);
    visit_vars(&mut c.variables, f);
    visit_nodes(&mut c.children, f);
}
pub fn visit_environment(e: &mut Environment, f: &mut dyn FnMut(Slot)) {
    visit_vars(&mut e.variables, f);
}

/// Move secret values into the store; the document keeps only the reference.
pub fn externalize(visit: impl FnOnce(&mut dyn FnMut(Slot)), store: &dyn SecretStore) -> Result<(), String> {
    let mut err = None;
    visit(&mut |s: Slot| {
        if s.value.is_empty() && s.secret_ref.is_none() {
            return;
        }
        let r = s.secret_ref.get_or_insert_with(new_id).clone();
        if !s.value.is_empty() {
            if let Err(e) = store.set(&r, s.value) {
                err = Some(e);
            }
        } else {
            store.delete(&r);
        }
        s.value.clear();
    });
    err.map_or(Ok(()), Err)
}

/// Fill values back from the store.
pub fn hydrate(visit: impl FnOnce(&mut dyn FnMut(Slot)), store: &dyn SecretStore) {
    visit(&mut |s: Slot| {
        if let Some(r) = s.secret_ref.as_ref() {
            if let Some(v) = store.get(r) {
                *s.value = v;
            }
        }
    });
}

/// Blank every secret value (used for exports without secrets).
pub fn scrub(visit: impl FnOnce(&mut dyn FnMut(Slot))) {
    visit(&mut |s: Slot| {
        s.value.clear();
        *s.secret_ref = None;
    });
}

/// Replace known secrets in free text with `***`.
pub fn mask(text: &str, secrets: &[String]) -> String {
    let mut t = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 4) {
        t = t.replace(s.as_str(), "***");
    }
    t
}

pub fn is_sensitive_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["authorization", "cookie", "api-key", "apikey", "token", "secret", "password", "x-auth"].iter().any(|k| n.contains(k))
}
