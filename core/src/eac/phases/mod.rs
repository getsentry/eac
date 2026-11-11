//! The phases the engine runs, each adding its methods to `Engine`:
//! discovering datasets, seeding, executing cases (or fetching records, when
//! online), and judging, which ends in uploading.

mod discover;
mod execute;
mod judge;
mod seed;

pub use discover::{Discovered, OfflineInfo};
