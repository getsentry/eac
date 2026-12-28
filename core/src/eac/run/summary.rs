//! A judged run's totals, and each judge's and metric item's mean for online
//! runs, for printing.

use super::cases::{Scored, Status};
use crate::schema::ScoreType;

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub run_id: String,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    /// Cases no judge applied to.
    pub skipped: usize,
    pub duration_seconds: f64,
    /// Online runs report each judge's mean instead of a verdict.
    pub online: bool,
    pub judges: Vec<JudgeStat>,
    pub metrics: Vec<MetricStat>,
    /// Every scored case, in judge order.
    pub results: Vec<Scored>,
}

impl Summary {
    /// Counts a judged case.
    pub fn add(&mut self, scored: Scored) {
        self.total += 1;
        match scored.status {
            Status::Passed => self.passed += 1,
            Status::Failed => self.failed += 1,
            Status::Error => self.errors += 1,
            Status::Skipped => self.skipped += 1,
        }
        self.results.push(scored);
    }

    /// The mean of every non-null score.
    pub fn mean_score(&self) -> Option<f64> {
        let scores: Vec<f64> =
            self.results.iter().flat_map(|r| &r.judge_results).filter_map(|s| s.score).collect();
        (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64)
    }
}

#[derive(Clone, Debug)]
pub struct JudgeStat {
    pub name: String,
    pub mean: f64,
    pub count: usize,
}

/// Each judge's mean non-null score, in the order the judges first appear.
pub fn aggregate(scored: &[Scored]) -> Vec<JudgeStat> {
    let mut stats: Vec<JudgeStat> = Vec::new();
    for sc in scored.iter().flat_map(|s| &s.judge_results) {
        let Some(score) = sc.score else { continue };
        let i = match stats.iter().position(|s| s.name == sc.name) {
            Some(i) => i,
            None => {
                stats.push(JudgeStat { name: sc.name.clone(), mean: 0.0, count: 0 });
                stats.len() - 1
            }
        };
        stats[i].mean += score;
        stats[i].count += 1;
    }
    for stat in &mut stats {
        stat.mean /= stat.count as f64;
    }
    stats
}

/// One item of a metric, over the cases that list it.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricStat {
    pub metric: String,
    pub item: String,
    pub mean: f64,
    pub count: usize,
    /// Every count is 0 or 1, so the mean is the share of cases it happened in.
    pub binary: bool,
}

/// Each metric item's mean count, in the order they first appear. A case that
/// doesn't list an item doesn't count toward its mean.
pub fn aggregate_metrics(scored: &[Scored]) -> Vec<MetricStat> {
    let mut stats: Vec<MetricStat> = Vec::new();
    let scores = scored.iter().flat_map(|s| &s.judge_results);
    for metric in scores.filter(|s| s.kind == ScoreType::Metric) {
        for item in &metric.items {
            let found = stats.iter().position(|s| s.metric == metric.name && s.item == item.name);
            let i = found.unwrap_or_else(|| {
                stats.push(MetricStat {
                    metric: metric.name.clone(),
                    item: item.name.clone(),
                    mean: 0.0,
                    count: 0,
                    binary: true,
                });
                stats.len() - 1
            });
            stats[i].mean += item.count;
            stats[i].count += 1;
            stats[i].binary &= item.count == 0.0 || item.count == 1.0;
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
    use crate::schema::{MetricItem, Score};

    fn score(value: Option<f64>) -> Score {
        Score { name: "j".into(), score: value, ..Default::default() }
    }

    #[test]
    fn aggregates_means_skipping_nulls() {
        let scored = |values: &[Option<f64>]| Scored {
            dataset: "d".into(),
            case: "c".into(),
            status: Status::Passed,
            judge_results: values.iter().map(|v| score(*v)).collect(),
            error: String::new(),
            duration_seconds: 0.0,
        };
        let stats = aggregate(&[scored(&[Some(1.0)]), scored(&[Some(0.0), None])]);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].mean, 0.5);
        assert_eq!(stats[0].count, 2);
    }

    #[test]
    fn aggregates_metric_items_over_the_cases_that_list_them() {
        let metric = |items: &[(&str, f64)]| Scored {
            dataset: "d".into(),
            case: "c".into(),
            status: Status::Skipped,
            judge_results: vec![Score {
                name: "tools".into(),
                kind: ScoreType::Metric,
                items: (items.iter())
                    .map(|(name, count)| MetricItem { name: name.to_string(), count: *count })
                    .collect(),
                ..Default::default()
            }],
            error: String::new(),
            duration_seconds: 0.0,
        };
        let stats = aggregate_metrics(&[
            metric(&[("search", 1.0), ("read", 3.0)]),
            metric(&[("search", 0.0)]),
        ]);
        let stat = |item: &str, mean: f64, count: usize, binary: bool| MetricStat {
            metric: "tools".into(),
            item: item.into(),
            mean,
            count,
            binary,
        };
        assert_eq!(stats, [stat("search", 0.5, 2, true), stat("read", 3.0, 1, false)]);
    }
}
