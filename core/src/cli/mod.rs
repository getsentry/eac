//! The command line, and dispatch to `commands`.

mod args;
mod flags;
mod parse;

use anyhow::Result;

pub use args::*;
pub use flags::{RunFlags, Scope, WindowFlags};

use crate::commands::{self, offline, online};

pub fn dispatch(command: Command) -> Result<()> {
    match command {
        Command::List(a) => commands::list(&a),
        Command::Catalog(a) => commands::catalog(&a),
        Command::Auth(scope) => commands::auth(&scope),
        Command::Schema { which } => commands::schema(which),
        Command::Offline(Offline::Seed(a)) if a.teardown => offline::teardown(&a),
        Command::Offline(Offline::Seed(a)) => offline::seed(&a),
        Command::Offline(Offline::Collect(a)) => offline::collect(&a),
        Command::Offline(Offline::Judge(a)) => offline::judge(&a),
        Command::Offline(Offline::Run(a)) => offline::run(&a),
        Command::Offline(Offline::Compare(a)) => commands::compare(&a),
        Command::Offline(Offline::Shards(a)) => offline::shards(&a),
        Command::Offline(Offline::Prune(a)) => offline::prune(&a),
        Command::Online(Online::Collect(a)) => online::collect(&a),
        Command::Online(Online::Judge(a)) => online::judge(&a),
        Command::Online(Online::Run(a)) => online::run(&a),
    }
}
