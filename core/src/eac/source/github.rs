//! A GitHub Actions job: the event, ref and run that triggered it.

use super::detect::{env, Source, Trigger};

/// None outside GitHub Actions.
pub fn detect() -> Option<Source> {
    if env("GITHUB_ACTIONS").as_deref() != Some("true") {
        return None;
    }
    let pr_number = env("GITHUB_REF").and_then(|r| {
        r.strip_prefix("refs/pull/")?
            .split('/')
            .next()?
            .parse()
            .ok()
    });
    let run_url = match (
        env("GITHUB_SERVER_URL"),
        env("GITHUB_REPOSITORY"),
        env("GITHUB_RUN_ID"),
    ) {
        (Some(server), Some(repo), Some(id)) => Some(format!("{server}/{repo}/actions/runs/{id}")),
        _ => None,
    };
    // An event with no trigger of its own, or none named, counts as a push.
    let trigger = match env("GITHUB_EVENT_NAME").as_deref() {
        Some("pull_request" | "pull_request_target") => Trigger::PullRequest,
        Some("workflow_dispatch") => Trigger::WorkflowDispatch,
        Some("schedule") => Trigger::Schedule,
        _ => Trigger::Push,
    };
    Some(Source {
        trigger,
        actor: env("GITHUB_ACTOR"),
        branch: env("GITHUB_HEAD_REF").or_else(|| env("GITHUB_REF_NAME")),
        sha: env("GITHUB_SHA"),
        // TODO: the pull request's base, from $GITHUB_EVENT_PATH
        base_sha: None,
        pr_number,
        run_url,
    })
}
