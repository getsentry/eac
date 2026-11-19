//! Where a run came from: the commit, branch and CI job that produced it.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What started the run: the workflow's event on GitHub Actions, `ci` on
/// other CI services, and `local` outside CI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Local,
    Ci,
    PullRequest,
    Push,
    WorkflowDispatch,
    Schedule,
}

/// The commit, pull request and CI job a run came from.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    pub trigger: Trigger,
    /// Who started the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// The commit tested. For a pull request, its head commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// The pull request's base commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_url: Option<String>,
    /// The pull request author's GitHub login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_url: Option<String>,
    /// The GitHub Actions run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_url: Option<String>,
}

/// Reads GitHub Actions' environment there, otherwise asks git.
pub fn detect_source(root: &Path) -> Source {
    from_github_actions().unwrap_or_else(|| from_git(root))
}

/// Whether eac is running in CI. Most CI services set $CI.
pub fn in_ci() -> bool {
    std::env::var("CI").is_ok_and(|v| !v.is_empty() && v != "false" && v != "0")
}

/// None outside GitHub Actions.
fn from_github_actions() -> Option<Source> {
    if env("GITHUB_ACTIONS").as_deref() != Some("true") {
        return None;
    }
    let event = env("GITHUB_EVENT_PATH")
        .and_then(|path| fs::read(path).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or(Value::Null);
    let pr = &event["pull_request"];
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let pr_number: Option<u64> = env("GITHUB_REF")
        .and_then(|r| r.strip_prefix("refs/pull/")?.split('/').next()?.parse().ok());
    // On a pull request $GITHUB_SHA is a merge commit that exists only in CI,
    // so the run is attributed to the pull request's head instead.
    let sha = text(&pr["head"]["sha"]).or_else(|| env("GITHUB_SHA"));
    let repo = env("GITHUB_SERVER_URL")
        .zip(env("GITHUB_REPOSITORY"))
        .map(|(server, repo)| format!("{server}/{repo}"));
    let repo_url = |path: String| repo.as_ref().map(|repo| format!("{repo}/{path}"));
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
        base_sha: text(&pr["base"]["sha"]),
        pr_url: pr_number.and_then(|n| repo_url(format!("pull/{n}"))),
        pr_author: text(&pr["user"]["login"]),
        commit_url: sha.as_ref().and_then(|sha| repo_url(format!("commit/{sha}"))),
        run_url: env("GITHUB_RUN_ID").and_then(|id| repo_url(format!("actions/runs/{id}"))),
        sha,
        pr_number,
    })
}

fn from_git(root: &Path) -> Source {
    Source {
        trigger: if in_ci() { Trigger::Ci } else { Trigger::Local },
        actor: env("USER"),
        branch: git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|b| b != "HEAD"),
        sha: git(root, &["rev-parse", "HEAD"]),
        ..Default::default()
    }
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(args).stdin(Stdio::null()).stderr(Stdio::null());
    let out = cmd.output().ok()?;
    let value = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !value.is_empty()).then_some(value)
}

/// An environment variable, or None if it is unset or empty.
fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}
