//! The output, ATIF document and scores a run records for each case.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::{is_empty, nullable, Object, Score};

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
#[derive(Clone, Debug, Default)]
pub struct Scored {
    pub dataset: String,
    pub case: String,
    pub judge_results: Vec<Score>,
    /// Why the runner, or judging the case, failed.
    pub error: String,
    pub duration_seconds: f64,
}
