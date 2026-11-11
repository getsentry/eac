//! summary.json: a judged run's totals, and each judge's mean for online runs.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::cases::Scored;

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Summary {
    pub run_id: String,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub duration_seconds: f64,
    pub created_at: DateTime<Utc>,
    /// Online runs report each judge's mean instead of a verdict.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<JudgeStat>,
    /// Every scored case, in judge order, for printing.
    #[serde(skip)]
    pub results: Vec<Scored>,
}

impl Summary {
    /// The mean of every non-null score.
    pub fn mean_score(&self) -> Option<f64> {
        let scores: Vec<f64> = self
            .results
            .iter()
            .flat_map(|r| &r.scores)
            .filter_map(|s| s.score)
            .collect();
        (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct JudgeStat {
    pub name: String,
    pub mean: f64,
    pub count: usize,
}

pub fn aggregate(scored: &[Scored]) -> Vec<JudgeStat> {
    let mut stats: Vec<JudgeStat> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for s in scored {
        for sc in &s.scores {
            let Some(score) = sc.score else { continue };
            let i = *index.entry(&sc.name).or_insert_with(|| {
                stats.push(JudgeStat {
                    name: sc.name.clone(),
                    mean: 0.0,
                    count: 0,
                });
                stats.len() - 1
            });
            stats[i].mean += score;
            stats[i].count += 1;
        }
    }
    for stat in &mut stats {
        stat.mean /= stat.count as f64;
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eac::Status;
    use crate::schema::Score;

    fn score(value: Option<f64>) -> Score {
        Score {
            name: "j".into(),
            score: value,
            ..Default::default()
        }
    }

    #[test]
    fn aggregates_means_skipping_nulls() {
        let scored = |values: &[Option<f64>]| Scored {
            dataset: "d".into(),
            case: "c".into(),
            status: Status::Passed,
            scores: values.iter().map(|v| score(*v)).collect(),
            error: String::new(),
            duration_seconds: 0.0,
        };
        let stats = aggregate(&[scored(&[Some(1.0)]), scored(&[Some(0.0), None])]);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].mean, 0.5);
        assert_eq!(stats[0].count, 2);
    }
}
