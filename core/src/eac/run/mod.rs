//! A run directory holds the files that connect the phases, so each phase can
//! run as a separate command:
//!
//!     manifest.json             what was discovered and selected
//!     fixtures.json                fixture id -> fixture results, for every fixture the run used
//!     outputs/<ds>/<case>.json  raw output and ATIF document, no scores
//!     results/<ds>.json         each dataset's scores, for scripts to upload
//!
//! Cached fixtures outlive runs, in <artifacts>/fixture-cache.json.

mod cases;
mod dir;
mod fixtures;
mod manifest;
mod results;
mod summary;

pub use cases::*;
pub use dir::{Run, LATEST};
pub use fixtures::*;
pub use manifest::*;
pub use results::*;
pub use summary::*;
