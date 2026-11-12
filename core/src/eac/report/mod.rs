//! Terminal output goes to stderr so stdout stays clean for piping.

#[macro_use]
mod lines;
mod color;
mod format;
mod tables;

pub use lines::{checked, detail, first_line, info, phase, warning, worker_log};
pub use tables::{print_comparison, print_summary};
