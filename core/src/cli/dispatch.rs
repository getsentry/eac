use anyhow::Result;

use super::args::{Command, Offline, Online};
use super::flags::{JudgeArgs, JudgedRunArgs, RunArgs};
use crate::commands;

pub fn dispatch(command: Command) -> Result<()> {
    match command {
        // TODO
        Command::List { scope, select } => commands::list(&scope, &select),
        // TODO
        Command::Catalog { scope, output } => commands::catalog(&scope, output.as_deref()),
        Command::Auth { scope } => commands::auth(&scope),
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
        Command::Offline(Offline::Collect {
            project,
            run,
            concurrency,
        }) => commands::collect(&project, &run, &concurrency),
        Command::Offline(Offline::Judge {
            project,
            run,
            concurrency,
            upload,
        }) => commands::judge(&project, &run, &concurrency, &upload),
        Command::Offline(Offline::Run {
            scope,
            select,
            shard,
            run_args,
            concurrency,
            keep,
            upload,
        }) => commands::run(
            &scope,
            &select,
            &shard,
            &run_args,
            &concurrency,
            &keep,
            &upload,
        ),
        Command::Offline(Offline::Compare {
            comparison,
            scope,
            select,
            args,
            judge_args,
            meta,
            concurrency,
            keep,
            upload,
        }) => {
            // Base args for every arm. Each arm's own args override them.
            let run_args = JudgedRunArgs {
                run: RunArgs {
                    args: Some(args.unwrap_or_default()),
                    variant: None,
                    meta,
                },
                judge: JudgeArgs {
                    judge_args: Some(judge_args.unwrap_or_default()),
                },
            };
            commands::compare(
                &comparison,
                &scope,
                &select,
                &run_args,
                &concurrency,
                &keep,
                &upload,
            )
        }
        Command::Offline(Offline::Shards { scope, select }) => commands::shards(&scope, &select),
        Command::Offline(Offline::Prune { project, all }) => commands::prune(&project, all),
        Command::Online(Online::Collect {
            scope,
            window,
            run_args,
        }) => commands::online_collect(&scope, &window, &run_args),
        Command::Online(Online::Judge {
            project,
            run,
            judges,
            judge_args,
            concurrency,
            upload,
        }) => commands::online_judge(&project, &run, &judges, &judge_args, &concurrency, &upload),
        Command::Online(Online::Run {
            scope,
            judges,
            window,
            run_args,
            concurrency,
            upload,
        }) => commands::online_run(&scope, &judges, &window, &run_args, &concurrency, &upload),
    }
}
