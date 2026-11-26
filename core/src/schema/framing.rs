//! How messages are framed: the ready line, requests and responses.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::nullable;
use super::types::Object;

/// Workers must report exactly this in their ready line.
pub const VERSION: i64 = 1;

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

/// The first line a worker sends.
#[derive(Deserialize, JsonSchema)]
pub struct Ready {
    #[schemars(extend("const" = VERSION))]
    pub protocol: i64,
    /// For the CLI's notice when a newer eac release is out.
    #[serde(default)]
    pub sdk: Option<Sdk>,
}

/// The SDK package a worker runs on.
#[derive(Deserialize, JsonSchema)]
pub struct Sdk {
    /// As shown to users, e.g. "Python".
    pub language: String,
    pub version: String,
}
