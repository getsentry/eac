//! The engine's phases, each adding methods to `Engine`. A run discovers
//! datasets, checks the credentials its phases need, seeds, collects outputs
//! by running cases or fetching online records, judges, then uploads.

mod collect;
mod credentials;
mod discover;
mod judge;
mod seed;

pub use credentials::Phase;
pub use discover::{Discovered, OfflineInfo};
