#[macro_use]
mod eac;
mod cli;
mod commands;
mod schema;
mod worker;

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Parser;

use cli::Cli;
use commands::FailedRun;

/// Set on Ctrl-C or SIGTERM; in-flight worker calls give up when they see it.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

fn main() -> ExitCode {
    let args = Cli::parse();
    let _ = ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::Relaxed));
    match cli::dispatch(args.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is::<FailedRun>() => ExitCode::from(1),
        Err(e) => {
            eprintln!("\n{e:#}");
            ExitCode::from(2)
        }
    }
}
