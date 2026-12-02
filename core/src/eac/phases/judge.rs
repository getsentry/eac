//! Scores every recorded output.

use std::time::Instant;

use anyhow::{anyhow, Context, Result};

use super::seed::seed_results_for;
use crate::eac::{
    aggregate, case_result, run_result, status_for, CaseResult, Dataset, Engine, Manifest, Output,
    Run, RunResult, Scored, Seeds, Status, Summary,
};
use crate::schema::{
    AgentTrajectory, Case, CaseJudgeParams, CaseJudgeResult, Metrics, OnlineJudgeParams, Score,
};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Scores every recorded output, passing judges the case's seeds and its
    /// agent trajectory. Judges up to the dataset's concurrency at a time.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, Vec<RunResult>)> {
        let seeds = if m.online { Seeds::default() } else { run.read_seeds()? };
        let mut summary =
            Summary { run_id: run.id.clone(), online: m.online, ..Default::default() };
        let mut results = Vec::new();
        let start = Instant::now();

        for d in &m.datasets {
            let dataset_start = Instant::now();
            let n = self.concurrency(d);
            let judging = Judging { run, online: m.online, d, seeds: &seeds };
            let judged =
                each(self.workers(&d.runtime, n)?, d.cases.iter().collect(), |worker, c| {
                    judging.case(worker, c)
                })?;

            let mut cases = Vec::new();
            for (scored, case) in judged {
                summary.add(scored);
                cases.push(case);
            }
            results.push(run_result(m, d, cases, dataset_start.elapsed().as_secs_f64()));
        }

        summary.duration_seconds = start.elapsed().as_secs_f64();
        if summary.online {
            summary.judges = aggregate(&summary.results);
        }
        Ok((summary, results))
    }
}

/// What judging a dataset's cases needs, shared by every worker's thread.
struct Judging<'a> {
    run: &'a Run,
    online: bool,
    d: &'a Dataset,
    seeds: &'a Seeds,
}

impl Judging<'_> {
    /// Judges one case's recorded output and agent trajectory. A case whose
    /// runner failed has nothing to judge.
    fn case(&self, worker: &mut Worker, c: &Case) -> Result<(Scored, CaseResult)> {
        let (run, d) = (self.run, self.d);
        let out = run.read_output(&d.name, &c.name).map_err(|_| {
            anyhow!("no recorded output for {}/{}: run 'eac offline execute' first", d.name, c.name)
        })?;
        let mut scored = Scored {
            dataset: d.name.clone(),
            case: c.name.clone(),
            status: Status::Error,
            judge_results: vec![],
            error: out.error.clone(),
            duration_seconds: out.duration_seconds,
        };
        let mut metrics = Metrics::default();
        if out.error.is_empty() {
            match self.judged(worker, c, &out) {
                Ok((judge_results, m)) => {
                    scored.status = status_for(&judge_results, &out.error);
                    scored.judge_results = judge_results;
                    metrics = m;
                }
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => scored.error = format!("{e:#}"),
            }
        }
        detail!("{}/{} judged", d.name, c.name);
        let case = case_result(c, &out, &scored, metrics);
        Ok((scored, case))
    }

    /// Scores the case with its trajectory, and returns the scores and the
    /// LLM usage the trajectory records.
    fn judged(&self, worker: &mut Worker, c: &Case, out: &Output) -> Result<(Vec<Score>, Metrics)> {
        let d = self.d;
        let trajectory = out
            .trajectory
            .as_ref()
            .context("no agent trajectory recorded: run 'eac offline execute' again")?;
        let metrics = AgentTrajectory::parse(trajectory)?.metrics();
        let case = Case {
            run_results: out.run_results.clone(),
            conversation_id: out.conversation_id.clone(),
            ..c.clone()
        };
        let res: CaseJudgeResult = if self.online {
            let params = OnlineJudgeParams {
                dataset: &d.code,
                case,
                judges: &d.judges,
                judge_args: &d.judge_args,
                trajectory,
            };
            worker.call("online.judge", params)
        } else {
            let params = CaseJudgeParams {
                dataset: &d.code,
                case,
                judges: &d.judges,
                seed_results: seed_results_for(self.seeds, d, c, false)?,
                judge_args: &d.judge_args,
                trajectory,
            };
            worker.call("case.judge", params)
        }
        .context("judge failed")?;
        Ok((res.judge_results, metrics))
    }
}
