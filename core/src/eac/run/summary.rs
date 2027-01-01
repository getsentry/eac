//! A judged run's cases, each judge's conclusions and mean score, and each
//! metric item's mean for online runs, for printing.

use super::cases::Scored;
use crate::schema::{ScoreConclusion, ScoreType};

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub run_id: String,
    pub duration_seconds: f64,
    pub online: bool,
    pub judges: Vec<JudgeStat>,
    /// Online only.
    pub metrics: Vec<MetricStat>,
    /// Every scored case, in judge order.
    pub results: Vec<Scored>,
}

impl Summary {
    pub fn new(
        run_id: String,
        online: bool,
        results: Vec<Scored>,
        duration_seconds: f64,
    ) -> Summary {
        let judges = aggregate(&results);
        let metrics = if online { aggregate_metrics(&results) } else { vec![] };
        Summary { run_id, duration_seconds, online, judges, metrics, results }
    }

    /// Cases whose runner, or judging, failed.
    pub fn errors(&self) -> usize {
        self.results.iter().filter(|r| !r.error.is_empty()).count()
    }

    /// Whether a case errored or a judge concluded failed or error.
    pub fn failed(&self) -> bool {
        self.errors() > 0 || self.judges.iter().any(|j| j.failed > 0 || j.errored > 0)
    }
}

/// A judge's conclusions over the cases it scored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JudgeStat {
    pub name: String,
    pub passed: usize,
    pub failed: usize,
    pub errored: usize,
    /// Of its non-null scores.
    pub mean: Option<f64>,
    /// Its non-null scores.
    pub count: usize,
}

/// Each judge's conclusions and mean non-null score, in the order the judges
/// first appear.
fn aggregate(scored: &[Scored]) -> Vec<JudgeStat> {
    let mut stats: Vec<JudgeStat> = Vec::new();
    let scores = scored.iter().flat_map(|s| &s.judge_results);
    for sc in scores.filter(|s| s.conclusion.is_some() || s.score.is_some()) {
        let i = stats.iter().position(|s| s.name == sc.name).unwrap_or_else(|| {
            stats.push(JudgeStat { name: sc.name.clone(), ..JudgeStat::default() });
            stats.len() - 1
        });
        match sc.conclusion {
            Some(ScoreConclusion::Passed) => stats[i].passed += 1,
            Some(ScoreConclusion::Failed) => stats[i].failed += 1,
            Some(ScoreConclusion::Error) => stats[i].errored += 1,
            None => {}
        }
        if let Some(score) = sc.score {
            *stats[i].mean.get_or_insert(0.0) += score;
            stats[i].count += 1;
        }
    }
    for stat in &mut stats {
        stat.mean = stat.mean.map(|sum| sum / stat.count as f64);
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
fn aggregate_metrics(scored: &[Scored]) -> Vec<MetricStat> {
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
    use ScoreConclusion::{Error, Failed, Passed};

    fn scored(judge_results: Vec<Score>) -> Scored {
        Scored { judge_results, ..Scored::default() }
    }

    fn score(name: &str, value: Option<f64>, conclusion: Option<ScoreConclusion>) -> Score {
        Score { name: name.into(), score: value, conclusion, ..Default::default() }
    }

    fn metric(items: &[(&str, f64)]) -> Score {
        let items = (items.iter())
            .map(|(name, count)| MetricItem { name: name.to_string(), count: *count })
            .collect();
        Score { name: "tools".into(), kind: ScoreType::Metric, items, ..Default::default() }
    }

    #[test]
    fn aggregates_each_judges_conclusions_and_mean() {
        let failed_metric = Score { conclusion: Some(Failed), ..metric(&[("search", 3.0)]) };
        let stats = aggregate(&[
            scored(vec![score("j", Some(1.0), Some(Passed)), metric(&[("search", 3.0)])]),
            scored(vec![score("j", Some(0.0), Some(Failed)), failed_metric]),
            scored(vec![score("j", None, None), score("k", None, Some(Error))]),
        ]);
        let stat = |name: &str, passed, failed, errored, mean, count| JudgeStat {
            name: name.into(),
            passed,
            failed,
            errored,
            mean,
            count,
        };
        assert_eq!(
            stats,
            [
                stat("j", 1, 1, 0, Some(0.5), 2),
                stat("tools", 0, 1, 0, None, 0),
                stat("k", 0, 0, 1, None, 0),
            ]
        );
    }

    #[test]
    fn fails_on_a_failed_or_errored_judge_or_case() {
        let failed = |judge_results: Vec<Score>, error: &str| {
            let results = vec![Scored { error: error.into(), ..scored(judge_results) }];
            Summary::new(String::new(), false, results, 0.0).failed()
        };
        assert!(!failed(vec![score("j", Some(1.0), Some(Passed))], ""));
        assert!(failed(vec![score("j", Some(0.0), Some(Failed))], ""));
        assert!(failed(vec![score("j", None, Some(Error))], ""));
        assert!(failed(vec![], "RuntimeError: the agent crashed"));
    }

    #[test]
    fn aggregates_metric_items_over_the_cases_that_list_them() {
        let stats = aggregate_metrics(&[
            scored(vec![metric(&[("search", 1.0), ("read", 3.0)])]),
            scored(vec![metric(&[("search", 0.0)])]),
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
