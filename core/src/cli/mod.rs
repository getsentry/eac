//! The command line: its flags (clap), the values they parse, and dispatching
//! each command to `commands`, which does the work.

mod args;
mod dispatch;
mod flags;
mod parse;

pub use args::Cli;
pub use dispatch::dispatch;
pub use flags::{KeepSeeds, NoUpload, Project, RunArgs, RunRef, Scope, Select, ShardArgs};
