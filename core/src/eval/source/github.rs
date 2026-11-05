//! A GitHub Actions job: the event, ref and run that triggered it.

use super::{env, Source};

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
    Some(Source {
        trigger: env("GITHUB_EVENT_NAME").unwrap_or_else(|| "push".to_string()),
        actor: env("GITHUB_ACTOR"),
        branch: env("GITHUB_HEAD_REF").or_else(|| env("GITHUB_REF_NAME")),
        sha: env("GITHUB_SHA"),
        pr_number,
        run_url,
    })
}
