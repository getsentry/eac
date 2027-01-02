//! Scores every recorded output.

use std::time::Instant;

use anyhow::{Context, Result};

use super::setup::fixture_results_for;
use crate::eac::{
    case_result, run_result, CaseResult, Dataset, Engine, Fixtures, Manifest, Output, Run,
    RunResult, Scored, Summary,
};
use crate::schema::{
    AtifTrajectoriesDocument, Case, CaseJudgeParams, CaseJudgeResult, Metrics, Score,
};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Scores every recorded output, passing judges the case's fixtures and its
    /// ATIF document. Judges up to the dataset's concurrency at a time.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, RunResult)> {
        let fixtures = if m.online { Fixtures::default() } else { run.read_fixtures()? };
        let start = Instant::now();

        let d = &m.dataset;
        let n = self.concurrency(d);
        let judging = Judging { run, d, fixtures: &fixtures };
        let judged = each(self.workers(&d.runtime, n)?, d.cases.iter().collect(), |worker, c| {
            judging.case(worker, c)
        })?;
        let (scored, cases): (Vec<Scored>, Vec<CaseResult>) = judged.into_iter().unzip();

        let duration_seconds = start.elapsed().as_secs_f64();
        let summary = Summary::new(run.id.clone(), m.online, scored, duration_seconds);
        Ok((summary, run_result(m, d, cases, duration_seconds)))
    }
}

/// What judging a dataset's cases needs, shared by every worker's thread.
struct Judging<'a> {
    run: &'a Run,
    d: &'a Dataset,
    fixtures: &'a Fixtures,
}

impl Judging<'_> {
    /// Judges one case's recorded output and ATIF document. A case whose
    /// runner failed has nothing to judge.
    fn case(&self, worker: &mut Worker, c: &Case) -> Result<(Scored, CaseResult)> {
        let (run, d) = (self.run, self.d);
        let out = run.read_output(&d.name, &c.name).with_context(|| {
            format!(
                "can't read the recorded output for {}/{}, run 'eac offline execute' to record it",
                d.name, c.name
            )
        })?;
        let mut scored = Scored {
            dataset: d.name.clone(),
            case: c.name.clone(),
            scores: vec![],
            error: out.error.clone(),
            duration_seconds: out.duration_seconds,
        };
        let mut metrics = Metrics::default();
        if out.error.is_empty() {
            match self.judged(worker, c, &out) {
                Ok((scores, m)) => {
                    scored.scores = scores;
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

    /// Scores the case with its ATIF document, and returns the scores and the
    /// LLM usage it records.
    fn judged(&self, worker: &mut Worker, c: &Case, out: &Output) -> Result<(Vec<Score>, Metrics)> {
        let d = self.d;
        let atif = out
            .atif
            .as_ref()
            .context("no ATIF document recorded: run 'eac offline execute' again")?;
        let metrics = AtifTrajectoriesDocument::parse(atif)?.metrics();
        let case = Case {
            output: out.output.clone(),
            conversation_id: out.conversation_id.clone(),
            ..c.clone()
        };
        let params = CaseJudgeParams {
            dataset: &d.code,
            case,
            judges: &d.judges,
            fixture_results: fixture_results_for(self.fixtures, d, c, false)?,
            judge_args: &d.judge_args,
            atif,
        };
        let res: CaseJudgeResult = worker.call("case.judge", params).context("judge failed")?;
        Ok((res.scores, metrics))
    }
}
