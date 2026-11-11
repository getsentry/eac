//! Serde helpers for the protocol types' fields.

use serde::{Deserialize, Deserializer};
use serde_json::Map;

use super::types::Object;

/// Reads null as the default value.
pub fn nullable<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Leaves out a missing or empty object.
pub fn is_empty(o: &Option<Object>) -> bool {
    o.as_ref().is_none_or(Map::is_empty)
}

pub(super) fn is_true(b: &bool) -> bool {
    *b
}

pub(super) fn yes() -> bool {
    true
}

pub(super) fn no_object(o: &&Object) -> bool {
    o.is_empty()
}

pub(super) fn no_strings(v: &&[String]) -> bool {
    v.is_empty()
}
