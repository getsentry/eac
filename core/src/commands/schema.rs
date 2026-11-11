//! `eac schema`, hidden: the protocol's JSON Schema, for `npm run generate`.

use anyhow::Result;

/// Prints the protocol's JSON Schema, which the SDKs' types are generated from.
pub fn schema() -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&crate::schema::document())?
    );
    Ok(())
}
