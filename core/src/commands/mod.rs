//! What each command does. `cli::dispatch` routes each command here.

mod compare;
mod list;
pub mod offline;
pub mod online;
mod runs;

use anyhow::Result;

pub use compare::compare;
pub use list::list;
pub use runs::FailedRun;

use crate::cli::SchemaKind;

/// Prints a JSON Schema, for `make schema-generate`.
pub fn schema(which: SchemaKind) -> Result<()> {
    let schema = match which {
        SchemaKind::Protocol => crate::schema::document(),
        SchemaKind::Results => crate::eac::results_schema(),
    };
    println!("{}", serde_json::to_string_pretty(&schema)?);
    Ok(())
}
