//! `{{variable}}` interpolation with precedence: environment > folders (inner first) > collection.
use crate::model::*;
use rand::RngExt;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct VarScope {
    /// Highest priority first.
    layers: Vec<HashMap<String, String>>,
    /// Shared secrets, referenced as `{{vault:name}}`.
    vault: HashMap<String, String>,
}

fn layer(vars: &[Variable]) -> HashMap<String, String> {
    vars.iter().filter(|v| v.enabled && !v.key.is_empty()).map(|v| (v.key.clone(), v.value.clone())).collect()
}

impl VarScope {
    pub fn new() -> Self {
        Self::default()
    }
    /// Build from an optional environment, ancestor folders (outermost first) and the collection.
    pub fn build(env: Option<&Environment>, chain: &[&Folder], col: Option<&Collection>) -> Self {
        let mut layers = Vec::new();
        if let Some(e) = env {
            layers.push(layer(&e.variables));
        }
        for f in chain.iter().rev() {
            layers.push(layer(&f.variables));
        }
        if let Some(c) = col {
            layers.push(layer(&c.variables));
        }
        VarScope { layers, vault: HashMap::new() }
    }
    /// Global variables: shared by every collection and environment, lowest precedence.
    pub fn with_globals(mut self, globals: &[Variable]) -> Self {
        self.layers.push(layer(globals));
        self
    }
    /// Vault entries, available as `{{vault:name}}` everywhere.
    pub fn with_vault(mut self, vault: &[Variable]) -> Self {
        self.vault = layer(vault);
        self
    }
    pub fn with_layer(mut self, m: HashMap<String, String>) -> Self {
        self.layers.insert(0, m);
        self
    }
    pub fn get(&self, k: &str) -> Option<&String> {
        self.layers.iter().find_map(|l| l.get(k))
    }

    /// Interpolate; unresolved names are kept verbatim and reported.
    pub fn interpolate(&self, s: &str) -> (String, Vec<String>) {
        let mut missing = Vec::new();
        let mut cur = s.to_string();
        for _ in 0..5 {
            if !cur.contains("{{") {
                break;
            }
            let (next, changed) = self.pass(&cur, &mut missing);
            cur = next;
            if !changed {
                break;
            }
        }
        missing.sort();
        missing.dedup();
        (cur, missing)
    }
    pub fn text(&self, s: &str) -> String {
        self.interpolate(s).0
    }

    fn pass(&self, s: &str, missing: &mut Vec<String>) -> (String, bool) {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        let mut changed = false;
        while let Some(i) = rest.find("{{") {
            out.push_str(&rest[..i]);
            let after = &rest[i + 2..];
            match after.find("}}") {
                Some(j) => {
                    let name = after[..j].trim();
                    let found = match name.strip_prefix("vault:") {
                        Some(k) => self.vault.get(k.trim()),
                        None => self.get(name),
                    };
                    if let Some(v) = found {
                        out.push_str(v);
                        changed = true;
                    } else if let Some(v) = dynamic(name) {
                        out.push_str(&v);
                        changed = true;
                    } else {
                        missing.push(name.to_string());
                        out.push_str(&rest[i..i + 2 + j + 2]);
                    }
                    rest = &after[j + 2..];
                }
                None => {
                    out.push_str(&rest[i..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        (out, changed)
    }
}

fn dynamic(name: &str) -> Option<String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    match name {
        "$guid" | "$randomUUID" => Some(new_id()),
        "$timestamp" => Some(now.as_secs().to_string()),
        "$isoTimestamp" => Some(iso(now.as_secs())),
        "$randomInt" => Some(rand::rng().random_range(0..1000).to_string()),
        _ => None,
    }
}

fn iso(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn var(k: &str, v: &str) -> Variable {
        Variable { key: k.into(), value: v.into(), enabled: true, ..Default::default() }
    }
    #[test]
    fn env_overrides_collection() {
        let col = Collection { name: "c".into(), variables: vec![var("a", "col"), var("b", "colb")], ..Default::default() };
        let env = Environment { name: "e".into(), variables: vec![var("a", "env")], ..Default::default() };
        let s = VarScope::build(Some(&env), &[], Some(&col));
        assert_eq!(s.text("{{a}}-{{b}}"), "env-colb");
        let (t, m) = s.interpolate("{{nope}}/{{a}}");
        assert_eq!(t, "{{nope}}/env");
        assert_eq!(m, vec!["nope"]);
    }
    #[test]
    fn globals_are_lowest_and_vault_is_prefixed() {
        let col = Collection { name: "c".into(), variables: vec![var("a", "col")], ..Default::default() };
        let globals = vec![var("a", "glob"), var("g", "only-global")];
        let vault = vec![var("token", "s3cret"), Variable { enabled: false, ..var("off", "x") }];
        let s = VarScope::build(None, &[], Some(&col)).with_globals(&globals).with_vault(&vault);
        assert_eq!(s.text("{{a}}/{{g}}"), "col/only-global");
        assert_eq!(s.text("Bearer {{vault:token}}"), "Bearer s3cret");
        assert_eq!(s.text("{{ vault: token }}"), "s3cret");
        let (t, m) = s.interpolate("{{vault:off}} {{vault:nope}} {{token}}");
        assert_eq!(t, "{{vault:off}} {{vault:nope}} {{token}}");
        assert_eq!(m, vec!["token", "vault:nope", "vault:off"]);
    }
    #[test]
    fn nested_and_dynamic() {
        let col = Collection { name: "c".into(), variables: vec![var("host", "h{{p}}"), var("p", "1")], ..Default::default() };
        let s = VarScope::build(None, &[], Some(&col));
        assert_eq!(s.text("{{host}}"), "h1");
        assert_eq!(s.text("{{$guid}}").len(), 36);
        assert!(s.text("{{$isoTimestamp}}").ends_with('Z'));
    }
}
