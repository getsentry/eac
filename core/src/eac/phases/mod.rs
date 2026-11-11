//! The engine's phases, each adding methods to `Engine`. A run discovers
//! datasets, seeds, executes cases or fetches online records, judges, then
//! uploads.

mod discover;
mod execute;
mod judge;
mod seed;

pub use discover::{Discovered, OfflineInfo};
