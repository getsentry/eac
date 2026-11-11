//! The worker's responses, read from fd 4 on a thread so a call can wait for
//! one and still notice the user interrupting.

use std::io::{self, BufRead, BufReader, PipeReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::Result;

use super::interrupted::Interrupted;

/// How often a blocked call checks whether the user interrupted.
const POLL: Duration = Duration::from_millis(100);

pub struct Responses {
    /// Raw lines from fd 4; disconnects when the worker closes it.
    lines: Receiver<io::Result<String>>,
}

impl Responses {
    /// Starts reading the response pipe on a thread of its own.
    pub fn read(pipe: PipeReader) -> Responses {
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => return,
                    Ok(_) if tx.send(Ok(line)).is_ok() => {}
                    Ok(_) => return,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
        });
        Responses { lines }
    }

    /// Waits for the next response line. None means the worker closed fd 4.
    pub fn next_line(&self, cancel: &AtomicBool) -> Result<Option<String>> {
        loop {
            match self.lines.recv_timeout(POLL) {
                Ok(Ok(line)) => return Ok(Some(line)),
                Ok(Err(e)) => return Err(e.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                    return Err(Interrupted.into())
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}
