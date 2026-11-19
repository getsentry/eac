//! The phases a run goes through, each a method on Engine: discover, seed,
//! collect and judge, plus the credential checks that come before them.

mod collect;
mod credentials;
mod discover;
mod judge;
mod seed;

pub use credentials::{Phase, ALL_PHASES};
pub use discover::Discovered;
