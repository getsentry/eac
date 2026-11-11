//! The worker's stdout and stderr belong to user code; eac forwards each line
//! as a log.

use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::thread::{self, JoinHandle};

/// Receives one line of the worker's stdout ("info") or stderr ("warn").
pub type LogFn = fn(level: &str, line: &str);

/// Forwards the child's stdout as "info" lines and its stderr as "warn"
/// lines, each on its own thread, until they close.
pub fn forward_output(child: &mut Child, on_log: LogFn) -> Vec<JoinHandle<()>> {
    vec![
        forward(
            child.stdout.take().expect("stdout is piped"),
            "info",
            on_log,
        ),
        forward(
            child.stderr.take().expect("stderr is piped"),
            "warn",
            on_log,
        ),
    ]
}

/// Passes each line read from stream to on_log until it closes.
fn forward(
    stream: impl Read + Send + 'static,
    level: &'static str,
    on_log: LogFn,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&buf);
            on_log(level, line.trim_end_matches(&['\n', '\r'][..]));
            buf.clear();
        }
    })
}
