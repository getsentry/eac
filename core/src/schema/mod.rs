//! The protocol SDK workers and providers speak. PROTOCOL.md describes each
//! method.
//!
//! These types are the protocol's only definition. `make generate` writes
//! `document()` to protocol.schema.json and generates the Python SDK's
//! protocol types from it.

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
