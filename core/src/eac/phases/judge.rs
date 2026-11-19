//! Scores every recorded output.

use std::time::Instant;

use anyhow::{anyhow, Result};

use super::seed::handles_for;
use crate::eac::{
    aggregate, case_result, run_result, status_for, CaseResult, Dataset, Engine, Manifest, Output,
    Run, RunResult, Scored, Seeds, Status, Summary, TraceFile,
};
use crate::schema::{Case, CaseJudgeParams, CaseJudgeResult, OnlineJudgeParams};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Scores every recorded output, passing judges the case's seeds and the
    /// agent trace an earlier judge phase saved. A trace the judges fetch is
    /// saved for the next one. Judges up to the dataset's concurrency at a
    /// time.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, Vec<RunResult>)> {
        let seeds = if m.online { Seeds::default() } else { run.read_seeds()? };
        let mut summary = Summary {
            run_id: run.id.clone(),
            created_at: m.created_at,
            online: m.online,
            ..Default::default()
        };
        let mut results = Vec::new();
        let start = Instant::now();

        for d in &m.datasets {
            let dataset_start = Instant::now();
            let n = self.concurrency(d);
            let jobs = d.cases.iter().map(|c| {
                let out = run.read_output(&d.name, &c.name).map_err(|_| {
                    anyhow!(
                        "no recorded output for {}/{}: run 'eac offline execute' first",
                        d.name,
                        c.name
                    )
                })?;
                Ok((c, out, run.read_trace(&d.name, &c.name)))
            });
            let judging = Judging { run, online: m.online, d, seeds: &seeds };
            let judged = each(self.workers(&d.runtime, n)?, jobs, |worker, (c, out, trace)| {
                judging.case(worker, c, out, trace)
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
            summary.judges = aggregate(&run.read_scores()?);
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
    /// Judges one case's recorded output, and saves its scores and any trace
    /// the judges fetched.
    fn case(
        &self,
        worker: &mut Worker,
        c: &Case,
        out: Output,
        mut trace: Option<TraceFile>,
    ) -> Result<(Scored, CaseResult)> {
        let (run, d) = (self.run, self.d);
        let res = self.call(worker, c, &out, trace.as_ref().map(|t| &t.trace));
        let mut scored = Scored {
            dataset: d.name.clone(),
            case: c.name.clone(),
            status: Status::Error,
            scores: vec![],
            error: out.error.clone(),
            duration_seconds: out.duration_seconds,
        };
        match res {
            Ok(res) => {
                // Saved, so judging again doesn't fetch it again.
                if !res.trace.is_null() {
                    let fetched = TraceFile {
                        conversation_id: out.conversation_id.clone().unwrap_or_default(),
                        trace: res.trace,
                        metrics: res.trace_metrics,
                    };
                    run.write_trace(&d.name, &c.name, &fetched)?;
                    trace = Some(fetched);
                }
                scored.status = status_for(&res.scores, &out.error);
                scored.scores = res.scores;
            }
            Err(e) if e.is::<Interrupted>() => return Err(e),
            // A runner error is the more useful one to report.
            Err(e) if scored.error.is_empty() => scored.error = format!("judge failed: {e:#}"),
            Err(_) => {}
        }
        run.write_scored(&scored)?;
        if !self.online {
            detail!("{}/{} judged", d.name, c.name);
        }
        let case = case_result(c, &out, &scored, trace.and_then(|t| t.metrics));
        Ok((scored, case))
    }

    /// Asks the worker to judge the case with its recorded output, along with
    /// its seeds offline.
    fn call(
        &self,
        worker: &mut Worker,
        c: &Case,
        out: &Output,
        saved_trace: Option<&serde_json::Value>,
    ) -> Result<CaseJudgeResult> {
        let d = self.d;
        let case = Case {
            output: out.output.clone(),
            conversation_id: out.conversation_id.clone(),
            ..c.clone()
        };
        if self.online {
            let params = OnlineJudgeParams {
                dataset: &d.code,
                case,
                judges: &d.judges,
                judge_args: &d.judge_args,
                trace: saved_trace,
                agent: d.agent.as_deref(),
            };
            return worker.call("online.judge", params);
        }
        let params = CaseJudgeParams {
            dataset: &d.code,
            case,
            judges: &d.judges,
            error: Some(out.error.as_str()).filter(|e| !e.is_empty()),
            seeds: handles_for(self.seeds, d, c, false)?,
            judge_args: &d.judge_args,
            trace: saved_trace,
            agent: d.agent.as_deref(),
            started_at: out.started_at,
            ended_at: out.ended_at,
        };
        worker.call("case.judge", params)
    }
}
