//! The worker protocol's types, and the JSON Schema built from them.
//!
//! `npm run generate` writes `document()` to protocol.schema.json, next to
//! this file, and generates the SDKs' protocol types from it, so these Rust
//! types are the one definition of the protocol.

//!
//! The protocol, v1, which SDK workers and providers speak; PROTOCOL.md
//! describes each method.

mod document;
mod fields;
mod framing;
mod provider_methods;
mod types;
mod worker_methods;

pub use document::document;
pub use fields::{is_empty, nullable};
pub use framing::*;
pub use provider_methods::*;
pub use types::*;
pub use worker_methods::*;
