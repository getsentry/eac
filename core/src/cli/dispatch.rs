//! Runs the command the user typed.

use anyhow::Result;

use super::args::{Command, Offline, Online};
use super::flags::RunArgs;
use crate::commands;

pub fn dispatch(command: Command) -> Result<()> {
    match command {
        // TODO
        Command::List { scope, select } => commands::list(&scope, &select),
        // TODO
        Command::Catalog { scope, output } => commands::catalog(&scope, output.as_deref()),
        Command::Upload { project, run } => commands::upload(&project, &run),
        Command::Schema => commands::schema(),
        Command::Offline(Offline::Seed {
            scope,
            select,
            shard,
            run_args,
            teardown,
            run,
        }) => {
            if teardown {
                commands::teardown(&scope.project, &run)
            } else {
                commands::seed(&scope, &select, &shard, &run_args)
            }
        }
        Command::Offline(Offline::Run { project, run }) => commands::run(&project, &run),
        Command::Offline(Offline::Judge {
            project,
            run,
            upload,
        }) => commands::judge(&project, &run, &upload),
        Command::Offline(Offline::Execute {
            scope,
            select,
            shard,
            run_args,
            keep,
            upload,
        }) => commands::execute(&scope, &select, &shard, &run_args, &keep, &upload),
        Command::Offline(Offline::Compare {
            comparison,
            scope,
            select,
            args,
            judge_args,
            meta,
            keep,
            upload,
        }) => {
            // Every arm starts from these; each arm's own args override them.
            let run_args = RunArgs {
                args: Some(args.unwrap_or_default()),
                judge_args: Some(judge_args.unwrap_or_default()),
                variant: None,
                meta,
            };
            commands::compare(&comparison, &scope, &select, &run_args, &keep, &upload)
        }
        Command::Offline(Offline::Shards { scope, select }) => commands::shards(&scope, &select),
        Command::Offline(Offline::Prune { project, all }) => commands::prune(&project, all),
        Command::Online(Online::Judge {
            scope,
            judges,
            since,
            window_end,
            limit,
            run_args,
            upload,
        }) => {
            let window = commands::OnlineWindow {
                since,
                end: window_end,
                limit,
            };
            commands::online_judge(&scope, &judges, &window, &run_args, &upload)
        }
    }
}
