//! The phases a run goes through, each a method on Engine: discover, seed,
//! execute and judge, plus the credential checks that come before them.

mod credentials;
mod discover;
mod execute;
mod judge;
mod seed;

pub use credentials::{Phase, ALL_PHASES};
pub use discover::Discovered;
