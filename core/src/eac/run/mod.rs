//! A run directory holds the files that connect the phases, so each phase can
//! run as a separate command:
//!
//!     manifest.json             what was discovered and selected
//!     seeds.json                seed id -> handle, for every seed the run used
//!     outputs/<ds>/<case>.json  raw output, no scores
//!     traces/<ds>/<case>.json   agent traces from the agent trace providers
//!     scores/<ds>/<case>.json   scores and status
//!     results/<ds>.json         each dataset's results, for scripts to upload
//!     summary.json              totals
//!
//! Cached seeds outlive runs, in <artifacts>/seed-cache.json.

mod cases;
mod dir;
mod manifest;
mod results;
mod seeds;
mod summary;

pub use cases::*;
pub use dir::{Run, LATEST};
pub use manifest::*;
pub use results::*;
pub use seeds::*;
pub use summary::*;
