//! What a run records for each case: its output, its agent trace, and its
//! scores and status.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use chrono::{DateTime, Utc};

use crate::schema::{is_empty, nullable, Metrics, Object, Score};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Passed,
    Failed,
    Error,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::Error => "error",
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
    pub output: Option<Object>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "String::is_empty"
    )]
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Metrics>,
    /// Absent for fetched production records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub duration_seconds: f64,
}

/// An agent trace, saved so a re-judge doesn't fetch it again.
#[derive(Debug, Serialize, Deserialize)]
pub struct TraceFile {
    pub conversation_id: String,
    pub trace: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Metrics>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scored {
    pub dataset: String,
    pub case: String,
    pub status: Status,
    #[serde(default, deserialize_with = "nullable")]
    pub scores: Vec<Score>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "String::is_empty"
    )]
    pub error: String,
    #[serde(default)]
    pub duration_seconds: f64,
}

/// An error always wins, otherwise there must be at least one non-null score
/// and all of them must be 1.0.
pub fn status_for(scores: &[Score], exec_err: &str) -> Status {
    if !exec_err.is_empty() {
        return Status::Error;
    }
    let mut scored = 0;
    for score in scores.iter().filter_map(|s| s.score) {
        scored += 1;
        if score != 1.0 {
            return Status::Failed;
        }
    }
    if scored == 0 {
        return Status::Failed;
    }
    Status::Passed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(value: Option<f64>) -> Score {
        Score {
            name: "j".into(),
            score: value,
            ..Default::default()
        }
    }

    #[test]
    fn status() {
        assert_eq!(status_for(&[score(Some(1.0))], ""), Status::Passed);
        assert_eq!(
            status_for(&[score(Some(1.0)), score(None)], ""),
            Status::Passed
        );
        assert_eq!(status_for(&[score(Some(0.5))], ""), Status::Failed);
        assert_eq!(status_for(&[score(None)], ""), Status::Failed);
        assert_eq!(status_for(&[], ""), Status::Failed);
        assert_eq!(status_for(&[score(Some(1.0))], "boom"), Status::Error);
    }
}
