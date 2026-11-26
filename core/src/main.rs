// First, so its macros are visible in the modules after it.
#[macro_use]
mod report;
mod cli;
mod commands;
mod eac;
mod schema;
mod update;
mod worker;

use std::process::ExitCode;

use clap::Parser;

use cli::Cli;
use commands::FailedRun;

fn main() -> ExitCode {
    let update = update::start();
    let code = run();
    update::finish(update);
    code
}

fn run() -> ExitCode {
    let args = match Cli::try_parse() {
        Ok(args) => args,
        // --help, --version or a usage error.
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(e.exit_code() as u8);
        }
    };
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
