//! Where a run came from: the commit, branch and CI job that produced it.

mod detect;
mod git;
mod github;

pub use detect::{detect_source, Source};
