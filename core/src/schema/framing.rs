//! How messages are framed: the ready line, requests and responses.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::nullable;
use super::types::{Credential, Object};

/// Workers and providers must report exactly this in their ready line.
pub const VERSION: i64 = 1;

/// The provider kinds a ready line can declare. Each is also the prefix of
/// the methods that kind answers.
pub mod capability {
    use schemars::{json_schema, Schema, SchemaGenerator};

    pub const SEED_CACHE: &str = "seed_cache";
    pub const AGENT_TRACE: &str = "agent_trace";
    pub const RESULT_UPLOAD: &str = "result_upload";

    /// Lists the capabilities, so generated types can check a ready line.
    pub fn schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "array",
            "items": {"enum": [SEED_CACHE, AGENT_TRACE, RESULT_UPLOAD]}
        })
    }
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "Request", bound = "")]
pub struct Request<'a, P> {
    pub id: u64,
    pub method: &'a str,
    #[schemars(with = "Object")]
    pub params: P,
}

#[derive(Deserialize, JsonSchema)]
pub struct Response {
    pub id: u64,
    #[serde(default)]
    pub result: Value,
    #[serde(default)]
    pub error: Option<Error>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Error {
    pub message: String,
    #[serde(default, deserialize_with = "nullable")]
    pub traceback: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.traceback.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}\n{}", self.message, self.traceback)
        }
    }
}

impl std::error::Error for Error {}

/// The first line a worker or provider sends.
#[derive(Deserialize, JsonSchema)]
pub struct Ready {
    #[schemars(extend("const" = VERSION))]
    pub protocol: i64,
    /// The provider's kinds. Workers leave it empty.
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(schema_with = "capability::schema")]
    pub capabilities: Vec<String>,
    /// What the provider needs. Workers leave it empty.
    #[serde(default, deserialize_with = "nullable")]
    pub credentials: Vec<Credential>,
}
