//! Scores every recorded output.

use std::time::Instant;

use anyhow::{anyhow, Result};

use super::seed::handles_for;
use crate::eac::{
    aggregate, case_result, run_result, status_for, Engine, Manifest, Run, RunResult, Scored,
    Seeds, Status, Summary, TraceFile,
};
use crate::schema::{CaseJudgeParams, CaseJudgeResult, OnlineJudgeParams, Record};
use crate::worker::{each, Interrupted};

impl Engine {
    /// Scores every recorded output, passing judges the case's seeds and the
    /// agent trace an earlier judge phase saved. A trace the judges fetch is
    /// saved for the next one. Judges up to the dataset's concurrency at a
    /// time.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, Vec<RunResult>)> {
        let seeds = if m.online {
            Seeds::default()
        } else {
            run.read_seeds()?
        };
        let mut summary = Summary {
            run_id: run.id.clone(),
            created_at: m.created_at,
            online: m.online,
            ..Default::default()
        };
        let mut results = Vec::new();
        let start = Instant::now();
        let cancel = self.cancel;

        for d in &m.datasets {
            let dataset_start = Instant::now();
            let n = self.concurrency(d);
            let workers = self.workers.first(&d.runtime, n)?;
            let jobs = d.cases.iter().map(|c| {
                let out = run.read_output(&d.name, &c.name).map_err(|_| {
                    anyhow!(
                        "no recorded output for {}/{}: run 'eac offline collect' first",
                        d.name,
                        c.name
                    )
                })?;
                Ok((c, out, run.read_trace(&d.name, &c.name)))
            });
            let judged = each(workers, cancel, jobs, |worker, (c, out, mut trace)| {
                let saved = trace.as_ref().map(|t| &t.trace);
                let agent = d.agent.as_deref();

                let res: Result<CaseJudgeResult> = if m.online {
                    let record = Record {
                        id: c.name.clone(),
                        conversation_id: out.conversation_id.clone(),
                        input: out.input.clone(),
                        output: out.output.clone(),
                    };
                    let params = OnlineJudgeParams {
                        dataset: &d.code,
                        record,
                        judges: &d.judges,
                        judge_args: &d.judge_args,
                        trace: saved,
                        agent,
                    };
                    worker.call(cancel, "online.judge", params)
                } else {
                    let params = CaseJudgeParams {
                        dataset: &d.code,
                        case: c,
                        judges: &d.judges,
                        output: &out.output,
                        error: Some(out.error.as_str()).filter(|e| !e.is_empty()),
                        seeds: handles_for(&seeds, d, c, false)?,
                        judge_args: &d.judge_args,
                        trace: saved,
                        conversation_id: out.conversation_id.as_deref(),
                        agent,
                        started_at: out.started_at,
                        ended_at: out.ended_at,
                    };
                    worker.call(cancel, "case.judge", params)
                };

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
                    Err(e) => {
                        if scored.error.is_empty() {
                            scored.error = format!("judge failed: {e:#}");
                        }
                    }
                }
                run.write_scored(&scored)?;
                if !m.online {
                    detail!("{}/{} judged", d.name, c.name);
                }
                let row = case_result(c, &out, &scored, trace.and_then(|t| t.metrics));
                Ok((scored, row))
            })?;

            let mut rows = Vec::new();
            for (scored, row) in judged {
                summary.total += 1;
                match scored.status {
                    Status::Passed => summary.passed += 1,
                    Status::Error => summary.errors += 1,
                    Status::Failed => summary.failed += 1,
                }
                rows.push(row);
                summary.results.push(scored);
            }
            results.push(run_result(
                m,
                d,
                rows,
                dataset_start.elapsed().as_secs_f64(),
            ));
        }

        summary.duration_seconds = start.elapsed().as_secs_f64();
        if summary.online {
            summary.judges = aggregate(&run.read_scores()?);
        }
        Ok((summary, results))
    }
}
