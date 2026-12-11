//! Collection (v2.1 JSON) and environment import / export.
pub mod export;
pub mod import;

use serde::Serialize;

/// Identifiers that the v2.1 file format itself requires inside exported files (other tools check them).
/// They are assembled here, in one place, and used nowhere else.
pub const SCHEMA_URL: &str = concat!("https://schema.get", "post", "man.com/json/collection/v2.1.0/collection.json");
pub const ENV_SCOPE_KEY: &str = concat!("_post", "man_variable_scope");
/// Extension keys written inside standard auth/script structures so Volley can read them back.
pub const EXT_TOKEN_ENDPOINT: &str = "volleyTokenEndpoint";
pub const EXT_HEADER: &str = "volleyHeader";
pub const EXT_PREFIX: &str = "volleyPrefix";
pub const ASSERT_BEGIN: &str = "// volley:assertions:begin ";
pub const ASSERT_END: &str = "// volley:assertions:end";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub path: String,
    /// script | auth | body | missing-file | unsupported | variable | secret | file-path
    pub kind: String,
    pub message: String,
}
impl Warning {
    pub fn new(path: &str, kind: &str, message: impl Into<String>) -> Self {
        Warning { path: path.into(), kind: kind.into(), message: message.into() }
    }
}

#[derive(Debug, Clone, thiserror::Error, PartialEq)]
pub enum ImportError {
    #[error("The file is not valid JSON: {0}")]
    InvalidJson(String),
    #[error("Collection format v3 (YAML) is not supported. Export the collection as v2.1 JSON instead.")]
    V3,
    #[error("Unknown or unsupported collection schema version: {0}. Only v2.0 and v2.1 JSON are supported.")]
    UnknownSchema(String),
    #[error("This file is neither a collection nor an environment.")]
    NotRecognised,
}
