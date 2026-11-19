//! Runs an SDK worker process and calls methods on it over the worker
//! protocol.
//!
//! Requests go to the process on fd 3 and responses come back on fd 4, one
//! JSON object per line. stdout and stderr stay free for user code and are
//! forwarded as logs. Closing fd 3 tells the process to exit.

mod logs;
mod pipes;
mod pool;
mod process;
mod responses;

use std::sync::atomic::{AtomicBool, Ordering};

pub use pool::each;
pub use process::Worker;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Called on Ctrl-C/SIGTERM. In-flight worker calls give up once it's set.
pub fn interrupt() {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

/// Returned when the user interrupts eac mid-call.
#[derive(Debug)]
pub struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrupted")
    }
}

impl std::error::Error for Interrupted {}

/// Fails with Interrupted once the user has interrupted eac.
pub fn check_interrupted() -> anyhow::Result<()> {
    if interrupted() {
        return Err(Interrupted.into());
    }
    Ok(())
}
