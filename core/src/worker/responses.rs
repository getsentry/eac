//! Responses are read from fd 4 on a thread so a waiting call can still
//! notice an interrupt.

use std::io::{self, BufRead, BufReader, PipeReader};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::Result;

use super::{interrupted, Interrupted};

/// How often a blocked call checks whether the user interrupted.
const POLL: Duration = Duration::from_millis(100);

pub struct Responses {
    /// Raw lines from fd 4. Disconnects when the worker closes it.
    lines: Receiver<io::Result<String>>,
}

impl Responses {
    /// Starts reading the response pipe on a thread of its own.
    pub fn read(pipe: PipeReader) -> Responses {
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(pipe).lines() {
                let failed = line.is_err();
                if tx.send(line).is_err() || failed {
                    return;
                }
            }
        });
        Responses { lines }
    }

    /// Waits for the next response line. None means the worker closed fd 4.
    pub fn next_line(&self) -> Result<Option<String>> {
        loop {
            match self.lines.recv_timeout(POLL) {
                Ok(line) => return Ok(Some(line?)),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) if interrupted() => return Err(Interrupted.into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}
