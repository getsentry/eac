// First, so its macros are visible in the modules after it.
#[macro_use]
mod report;
mod cli;
mod commands;
mod eac;
mod schema;
mod worker;

use std::process::ExitCode;

use clap::Parser;

use cli::Cli;
use commands::FailedRun;

fn main() -> ExitCode {
    let args = Cli::parse();
    let _ = ctrlc::set_handler(worker::interrupt);
    match cli::dispatch(args.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is::<FailedRun>() => ExitCode::from(1),
        Err(e) => {
            eprintln!("\n{e:#}");
            ExitCode::from(2)
        }
    }
}
