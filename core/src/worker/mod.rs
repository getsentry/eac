//! Runs a process that speaks the worker protocol (an SDK worker or a provider)
//! and calls methods on it.
//!
//! Requests go to the process on fd 3 and responses come back on fd 4, one
//! JSON object per line. stdout and stderr stay free for user code and are
//! forwarded as logs. Closing fd 3 tells the process to exit.

mod interrupted;
mod logs;
mod pipes;
mod process;
mod responses;

pub use interrupted::Interrupted;
pub use process::Worker;
