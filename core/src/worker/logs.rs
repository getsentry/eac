//! The worker's stdout and stderr belong to user code, so eac forwards each
//! line as a log.

use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::thread::{self, JoinHandle};

use crate::report;

/// Forwards whichever of the child's stdout ("info") and stderr ("warn") are
/// piped, each on its own thread, until they close.
pub fn forward_output(child: &mut Child) -> Vec<JoinHandle<()>> {
    let stdout = child.stdout.take().map(|s| forward(s, "info"));
    let stderr = child.stderr.take().map(|s| forward(s, "warn"));
    stdout.into_iter().chain(stderr).collect()
}

fn forward(stream: impl Read + Send + 'static, level: &'static str) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&buf);
            report::worker_log(level, line.trim_end_matches(['\n', '\r']));
            buf.clear();
        }
    })
}
