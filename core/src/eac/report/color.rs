//! Colors, which eac only uses on a terminal and when NO_COLOR is unset.

use std::io::IsTerminal;
use std::sync::LazyLock;

static COLOR: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) && std::io::stderr().is_terminal()
});

pub const RESET: &str = "\x1b[0m";
pub const DIM: &str = "\x1b[2m";
pub const BOLD: &str = "\x1b[1m";
pub const GREEN: &str = "\x1b[32m";
pub const RED: &str = "\x1b[31m";
pub const YELLOW: &str = "\x1b[33m";

pub fn paint(color: &str, s: &str) -> String {
    if *COLOR {
        format!("{color}{s}{RESET}")
    } else {
        s.to_string()
    }
}
