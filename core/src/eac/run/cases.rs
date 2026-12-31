//! The output, ATIF document, scores and status a run records for each case.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::{is_empty, nullable, Object, Score, ScoreConclusion};

/// The worst of its scores' conclusions: `error`, then `failed`, then
/// `passed`. `error` too when the runner failed, and `skipped` when no score
/// has a conclusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Passed,
    Failed,
    Error,
    Skipped,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::Error => "error",
            Status::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Output {
    pub dataset: String,
    pub case: String,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default)]
    pub run_results: Option<Object>,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The run's ATIF document, which eac has checked is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atif: Option<Value>,
    /// Absent for collected production runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub duration_seconds: f64,
}

/// A judged case, for the summary.
#[derive(Clone, Debug)]
pub struct Scored {
    pub dataset: String,
    pub case: String,
    pub status: Status,
    pub judge_results: Vec<Score>,
    pub error: String,
    pub duration_seconds: f64,
}

/// The runner's error wins. Otherwise the case gets its worst score's
/// conclusion, or is skipped when no score has one.
pub fn status_for(judge_results: &[Score], exec_err: &str) -> Status {
    if !exec_err.is_empty() {
        return Status::Error;
    }
    match judge_results.iter().filter_map(|s| s.conclusion).max() {
        Some(ScoreConclusion::Error) => Status::Error,
        Some(ScoreConclusion::Failed) => Status::Failed,
        Some(ScoreConclusion::Passed) => Status::Passed,
        None => Status::Skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{MetricItem, ScoreType};

    fn score(conclusion: Option<ScoreConclusion>) -> Score {
        Score { name: "j".into(), score: Some(1.0), conclusion, ..Default::default() }
    }

    fn metric(conclusion: Option<ScoreConclusion>) -> Score {
        let items = vec![MetricItem { name: "search".into(), count: 3.0 }];
        Score {
            name: "tools".into(),
            kind: ScoreType::Metric,
            items,
            conclusion,
            ..Default::default()
        }
    }

    #[test]
    fn status() {
        use ScoreConclusion::{Error, Failed, Passed};
        assert_eq!(status_for(&[score(Some(Passed))], ""), Status::Passed);
        assert_eq!(status_for(&[score(Some(Passed)), score(None)], ""), Status::Passed);
        assert_eq!(status_for(&[score(Some(Passed)), score(Some(Failed))], ""), Status::Failed);
        assert_eq!(status_for(&[score(Some(Failed)), score(Some(Error))], ""), Status::Error);
        assert_eq!(status_for(&[score(None)], ""), Status::Skipped);
        assert_eq!(status_for(&[], ""), Status::Skipped);
        assert_eq!(status_for(&[], "boom"), Status::Error);
        assert_eq!(status_for(&[score(Some(Passed))], "boom"), Status::Error);
    }

    #[test]
    fn metrics_count_only_with_a_conclusion() {
        use ScoreConclusion::{Failed, Passed};
        assert_eq!(status_for(&[metric(None)], ""), Status::Skipped);
        assert_eq!(status_for(&[score(Some(Passed)), metric(None)], ""), Status::Passed);
        assert_eq!(status_for(&[score(Some(Passed)), metric(Some(Failed))], ""), Status::Failed);
    }
}
