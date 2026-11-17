//! The protocol SDK workers speak. PROTOCOL.md describes each method.
//!
//! These types are the protocol's only definition. `make generate` writes
//! `document()` to protocol.schema.json and generates the Python SDK's
//! protocol types from it.

mod document;
mod fields;
mod framing;
mod types;
mod worker_methods;

pub use document::document;
pub use fields::{is_empty, nullable};
pub use framing::*;
pub use types::*;
pub use worker_methods::*;
