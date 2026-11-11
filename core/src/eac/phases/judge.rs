//! Judging: scoring every recorded output, then uploading the judged run.

use std::time::Instant;

use anyhow::{anyhow, Result};

use super::seed::handles_for;
use crate::eac::{
    aggregate, case_result, run_result, status_for, Engine, Manifest, Run, RunResult, Scored,
    Seeds, Status, Summary,
};
use crate::schema::{CaseJudgeParams, CaseJudgeResult, Mode, OnlineJudgeParams, Record};
use crate::worker::Interrupted;

impl Engine {
    /// Scores every recorded output in the run, handing judges the case's
    /// seeds and agent trace.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, Vec<RunResult>)> {
        let seeds = if m.online {
            Seeds::default()
        } else {
            run.read_seeds()?
        };
        let mode = if m.online { Mode::Online } else { Mode::Offline };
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
            let mut rows = Vec::new();
            for c in &d.cases {
                self.check_interrupted()?;
                let out = run.read_output(&d.name, &c.name).map_err(|_| {
                    anyhow!(
                        "no recorded output for {}/{}: run 'eac offline run' first",
                        d.name,
                        c.name
                    )
                })?;
                let trace = self.providers.trace(run, mode, d, &c.name, &out)?;
                let conversation = trace.as_ref().map(|t| &t.trace);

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
                        conversation,
                    };
                    self.call(&d.runtime, "online.judge", params)
                } else {
                    let params = CaseJudgeParams {
                        dataset: &d.code,
                        case: c,
                        judges: &d.judges,
                        output: &out.output,
                        error: Some(out.error.as_str()).filter(|e| !e.is_empty()),
                        seeds: handles_for(&seeds, d, c, false)?,
                        conversation,
                        judge_args: &d.judge_args,
                    };
                    self.call(&d.runtime, "case.judge", params)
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

                summary.total += 1;
                match scored.status {
                    Status::Passed => summary.passed += 1,
                    Status::Error => summary.errors += 1,
                    Status::Failed => summary.failed += 1,
                }
                rows.push(case_result(c, &out, &scored, trace.and_then(|t| t.metrics)));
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

    /// Sends the judged run to the result upload providers its datasets use.
    pub fn upload(
        &mut self,
        run: &Run,
        m: &Manifest,
        summary: &Summary,
        results: &[RunResult],
    ) -> Result<()> {
        self.providers.upload(run, m, summary, results)
    }

    /// Whether any of a judged run's datasets has a result upload provider.
    pub fn uploads(&self, m: &Manifest) -> bool {
        self.providers.uploads(m)
    }
}
