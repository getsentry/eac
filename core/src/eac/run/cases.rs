//! The output, ATIF document, scores and status a run records for each case.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::{is_empty, nullable, Object, Score};

/// `passed` when every score reaches its threshold, 1 unless the judge sets
/// one, `failed` when any is lower, `error` when
/// the runner or a judge failed, and `skipped` when there are no scores. Null
/// scores and metrics don't count.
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

/// An error, the runner's or a judge's, always wins. A case with no non-null
/// score is skipped, otherwise every non-null score must reach its threshold
/// to pass.
pub fn status_for(judge_results: &[Score], exec_err: &str) -> Status {
    let errored = judge_results.iter().any(|s| s.error.is_some());
    let passed: Vec<bool> = judge_results.iter().filter_map(Score::passed).collect();
    if !exec_err.is_empty() || errored {
        Status::Error
    } else if passed.is_empty() {
        Status::Skipped
    } else if passed.iter().all(|&p| p) {
        Status::Passed
    } else {
        Status::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{MetricItem, ScoreType};

    fn score(value: Option<f64>) -> Score {
        Score { name: "j".into(), score: value, ..Default::default() }
    }

    fn metric(count: f64) -> Score {
        let items = vec![MetricItem { name: "search".into(), count }];
        Score { name: "tools".into(), kind: ScoreType::Metric, items, ..Default::default() }
    }

    #[test]
    fn status() {
        assert_eq!(status_for(&[score(Some(1.0))], ""), Status::Passed);
        assert_eq!(status_for(&[score(Some(1.0)), score(None)], ""), Status::Passed);
        assert_eq!(status_for(&[score(Some(0.5))], ""), Status::Failed);
        assert_eq!(status_for(&[score(None)], ""), Status::Skipped);
        assert_eq!(status_for(&[], ""), Status::Skipped);
        assert_eq!(status_for(&[], "boom"), Status::Error);
        assert_eq!(status_for(&[score(Some(1.0))], "boom"), Status::Error);
        let raised = Score { error: Some("TimeoutError".into()), ..score(None) };
        assert_eq!(status_for(&[score(Some(1.0)), raised], ""), Status::Error);
        assert_eq!(status_for(&[score(Some(1.0)), metric(0.0)], ""), Status::Passed);
        assert_eq!(status_for(&[metric(3.0)], ""), Status::Skipped);
    }

    #[test]
    fn status_with_threshold() {
        let at =
            |value: f64, threshold: f64| Score { threshold: Some(threshold), ..score(Some(value)) };
        assert_eq!(status_for(&[at(0.75, 0.75)], ""), Status::Passed);
        assert_eq!(status_for(&[at(0.9, 0.75), score(Some(1.0))], ""), Status::Passed);
        assert_eq!(status_for(&[at(0.5, 0.75)], ""), Status::Failed);
        assert_eq!(status_for(&[at(0.9, 0.75), score(Some(0.9))], ""), Status::Failed);
    }
}
