//! Where a run came from: the commit, branch and CI job that produced it.

mod git;
mod github;

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub enum Trigger {
    Local,
    PullRequest,
    Cron,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    /// "local", or the CI event, e.g. "pull_request" or "schedule".
    pub trigger: Trigger, // TODO: Enum?
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    // TODO
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_url: Option<String>,
}

/// Reads GitHub Actions' environment in CI, otherwise asks git.
pub fn detect_source(root: &Path) -> Source {
    github::detect().unwrap_or_else(|| git::detect(root))
}

/// An environment variable, or None if it is unset or empty.
fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}
