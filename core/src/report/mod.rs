//! What eac prints on stderr: phase headers, status lines and result tables.
//! stdout is kept for output meant to be piped, like run ids.

use std::fmt;
use std::io::IsTerminal;
use std::path::Path;
use std::sync::LazyLock;

// Before the submodules, so they can use them too.
macro_rules! info {
    ($($arg:tt)*) => { $crate::report::info(format_args!($($arg)*)) };
}

macro_rules! detail {
    ($($arg:tt)*) => { $crate::report::detail(format_args!($($arg)*)) };
}

macro_rules! warning {
    ($($arg:tt)*) => { $crate::report::warning(format_args!($($arg)*)) };
}

mod format;
mod tables;

pub use format::{join_or_none, plural};
pub use tables::{print_comparison, print_summary};

pub fn phase(name: &str) {
    eprintln!("{}", heading(name));
}

/// A phase's name, after a blank line.
fn heading(name: &str) -> String {
    format!("\n{}", paint(BOLD, &name.to_uppercase()))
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

/// Where a phase saved what it made. Relative to the working directory when
/// it's under it, so it's short enough to read and copy.
pub fn saved(path: &Path) {
    let cwd = std::env::current_dir().unwrap_or_default();
    let shown = path.strip_prefix(&cwd).unwrap_or(path);
    info!("saved {}", shown.display());
}

/// A check's result, such as whether a credential is set up.
pub fn checked(ok: bool, what: &str) {
    let mark = if ok { paint(GREEN, "✓") } else { paint(RED, "✗") };
    eprintln!("  {mark} {what}");
}

/// A line a worker printed: stdout is "info", stderr is "warn".
pub fn worker_log(level: &str, line: &str) {
    let color = if level == "warn" { YELLOW } else { DIM };
    eprintln!("    {}", paint(color, line));
}

pub fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or_default()
}

const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";

/// Colors are on for a terminal, unless NO_COLOR is set.
static COLOR: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) && std::io::stderr().is_terminal()
});

fn paint(color: &str, s: &str) -> String {
    if *COLOR {
        format!("{color}{s}{RESET}")
    } else {
        s.to_string()
    }
}
