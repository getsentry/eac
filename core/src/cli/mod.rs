//! Clap definitions and dispatch to `commands`.

mod args;
mod dispatch;
mod flags;
mod parse;

pub use args::Cli;
pub use dispatch::dispatch;
pub use flags::{
    Concurrency, JudgeArgs, JudgedRunArgs, KeepSeeds, NoUpload, Project, RunArgs, RunRef, Scope,
    Select, ShardArgs, WindowArgs,
};
