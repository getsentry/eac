//! The engine's phases, each adding methods to `Engine`. A run discovers
//! datasets, seeds, collects outputs by running cases or fetching online
//! records, judges, then uploads.

mod collect;
mod discover;
mod judge;
mod seed;

pub use discover::{Discovered, OfflineInfo};
