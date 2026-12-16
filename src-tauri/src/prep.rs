//! Turns a saved/edited request plus its collection and environment into something sendable.
use crate::state::*;
use std::sync::Arc;
use volley_core::auth::TokenManager;
use volley_core::http::{self, Resolved};
use volley_core::secrets;
use volley_core::vars::VarScope;
use volley_core::*;
use volley_load::ActiveAuth;

pub struct Prepared {
    pub resolved: Resolved,
    pub auth: ActiveAuth,
    pub mask: Vec<String>,
    pub auth_label: String,
}

pub fn load_collection(inner: &Inner, id: &str) -> Result<Option<Collection>, String> {
    let mut c = inner.db.lock().unwrap().get_collection(id).map_err(err)?;
    if let Some(c) = c.as_mut() {
        secrets::hydrate(|f| secrets::visit_collection(c, f), &*inner.secrets);
    }
    Ok(c)
}
pub fn load_env(inner: &Inner, id: &str) -> Result<Option<Environment>, String> {
    let mut e = inner.db.lock().unwrap().get_environment(id).map_err(err)?;
    if let Some(e) = e.as_mut() {
        secrets::hydrate(|f| secrets::visit_environment(e, f), &*inner.secrets);
    }
    Ok(e)
}

/// Global variables and vault entries with their secret values filled in from the keychain.
pub fn shared_vars(inner: &Inner) -> (Vec<Variable>, Vec<Variable>) {
    let (mut globals, mut vault) = {
        let db = inner.db.lock().unwrap();
        (db.get_vars(volley_storage::workspace::GLOBALS_KEY).unwrap_or_default(), db.get_vars(volley_storage::workspace::VAULT_KEY).unwrap_or_default())
    };
    secrets::hydrate(|f| secrets::visit_variables(&mut globals, f), &*inner.secrets);
    secrets::hydrate(|f| secrets::visit_variables(&mut vault, f), &*inner.secrets);
    (globals, vault)
}

pub fn secret_values(col: Option<&Collection>, env: Option<&Environment>, auth: &Auth, shared: &(Vec<Variable>, Vec<Variable>)) -> Vec<String> {
    let mut v = Vec::new();
    v.extend(shared.1.iter().map(|x| x.value.clone()));
    v.extend(shared.0.iter().filter(|x| x.secret).map(|x| x.value.clone()));
    let mut c2 = col.cloned();
    if let Some(c) = c2.as_mut() {
        secrets::visit_collection(c, &mut |s| v.push(s.value.clone()));
    }
    let mut e2 = env.cloned();
    if let Some(e) = e2.as_mut() {
        secrets::visit_environment(e, &mut |s| v.push(s.value.clone()));
    }
    match auth {
        Auth::Bearer { token, .. } => v.push(token.value.clone()),
        Auth::TokenEndpoint(t) => v.extend(t.fields.iter().filter(|f| f.secret).map(|f| f.value.clone())),
        _ => {}
    }
    v.retain(|s| !s.is_empty());
    v
}

/// `fresh_tokens`: load runs get their own token manager; single sends reuse a cached one.
pub fn prepare(inner: &Arc<Inner>, req: &Request, collection_id: Option<&str>, env_id: Option<&str>, fresh_tokens: bool, insecure: bool) -> Result<Prepared, String> {
    let col = match collection_id {
        Some(id) => load_collection(inner, id)?,
        None => None,
    };
    let env = match env_id {
        Some(id) => load_env(inner, id)?,
        None => None,
    };
    let chain: Vec<&Folder> = col.as_ref().and_then(|c| c.find_request(&req.id)).map(|(ch, _)| ch).unwrap_or_default();
    let shared = shared_vars(inner);
    let scope = VarScope::build(env.as_ref(), &chain, col.as_ref()).with_globals(&shared.0).with_vault(&shared.1);
    let effective: Auth = match (&req.auth, col.as_ref()) {
        (Auth::Inherit, Some(c)) => {
            let mut a = &c.auth;
            for f in chain.iter().rev() {
                if !matches!(f.auth, Auth::Inherit) {
                    a = &f.auth;
                    break;
                }
            }
            a.clone()
        }
        (a, _) => a.clone(),
    };
    let mut resolved = http::resolve(req, &scope)?;
    let mask = secret_values(col.as_ref(), env.as_ref(), &effective, &shared);
    let (auth, label) = match &effective {
        Auth::Inherit | Auth::None => (ActiveAuth::None, "No auth".to_string()),
        Auth::Bearer { token, header, prefix } => {
            let t = scope.text(&token.value);
            if t.is_empty() {
                return Err("The bearer token is empty. Paste a token or choose another auth type.".into());
            }
            (ActiveAuth::Static { header: header.clone(), value: format!("{prefix}{t}") }, format!("Bearer token ({header})"))
        }
        Auth::TokenEndpoint(cfg) => {
            let key = format!("{}|{}|{}", serde_json::to_string(cfg).unwrap_or_default(), collection_id.unwrap_or(""), env_id.unwrap_or(""));
            let make = || -> Result<Arc<TokenManager>, String> { Ok(Arc::new(TokenManager::new(cfg.clone(), scope.clone(), http::build_client(4, insecure)?))) };
            let tm = if fresh_tokens {
                make()?
            } else {
                let mut map = inner.tokens.lock().unwrap();
                if let Some(t) = map.get(&key) {
                    t.clone()
                } else {
                    let t = make()?;
                    map.insert(key, t.clone());
                    t
                }
            };
            (ActiveAuth::Dynamic(tm), format!("Token endpoint ({})", scope.text(&cfg.url)))
        }
        Auth::Unsupported { kind, .. } => {
            return Err(format!("This request uses \"{kind}\" authentication, which Volley does not support. It was not sent, to avoid sending it without auth."));
        }
    };
    // headers must not carry unresolved secrets silently: nothing to do here, apply auth lazily at send time
    if let ActiveAuth::Static { header, value } = &auth {
        resolved.set_header(header, value);
    }
    Ok(Prepared { resolved, auth, mask, auth_label: label })
}

/// Send with the 401 -> refresh once -> retry once flow.
pub async fn execute(client: &reqwest::Client, p: &mut Prepared, opts: &http::SendOptions) -> Result<http::HttpResponse, http::SendError> {
    use http::SendError;
    let mut used = None;
    if let ActiveAuth::Dynamic(tm) = &p.auth {
        let t = tm.ensure().await.map_err(|e| SendError::Network(format!("login failed: {e}")))?;
        volley_load::apply_auth(&mut p.resolved, &p.auth, Some(&t));
        used = Some(t);
    }
    let res = http::send(client, &p.resolved, opts).await;
    if let (Ok(r), ActiveAuth::Dynamic(tm), Some(u)) = (&res, &p.auth, used) {
        if r.status == 401 {
            let nt = tm.renew(&u).await.map_err(|e| SendError::Network(format!("token refresh failed: {e}")))?;
            volley_load::apply_auth(&mut p.resolved, &p.auth, Some(&nt));
            return http::send(client, &p.resolved, opts).await;
        }
    }
    res
}
