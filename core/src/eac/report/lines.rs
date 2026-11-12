//! One-line output, such as phase headings, the info!, detail! and warning!
//! macros, and worker output.

use std::fmt;

use super::color::{paint, BOLD, DIM, GREEN, RED, YELLOW};

macro_rules! info {
    ($($arg:tt)*) => { $crate::eac::report::info(format_args!($($arg)*)) };
}

macro_rules! detail {
    ($($arg:tt)*) => { $crate::eac::report::detail(format_args!($($arg)*)) };
}

macro_rules! warning {
    ($($arg:tt)*) => { $crate::eac::report::warning(format_args!($($arg)*)) };
}

pub fn phase(name: &str) {
    eprintln!("\n{}", paint(BOLD, &name.to_uppercase()));
}

pub fn info(args: fmt::Arguments) {
    eprintln!("  {args}");
}

pub fn detail(args: fmt::Arguments) {
    eprintln!("  {}", paint(DIM, &args.to_string()));
}

pub fn warning(args: fmt::Arguments) {
    eprintln!("  {}", paint(YELLOW, &args.to_string()));
}

/// A check's result, such as whether a credential is set up.
pub fn checked(ok: bool, what: &str) {
    let mark = if ok { paint(GREEN, "✓") } else { paint(RED, "✗") };
    eprintln!("  {mark} {what}");
}

pub fn worker_log(level: &str, line: &str) {
    let color = if level == "warn" { YELLOW } else { DIM };
    eprintln!("    {}", paint(color, line));
}

pub fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap_or_default()
}
