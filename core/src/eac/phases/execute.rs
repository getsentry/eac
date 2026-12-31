use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;

use super::setup::fixture_results_for;
use crate::eac::{Dataset, Engine, Fixtures, Manifest, Output, Run};
use crate::report::first_line;
use crate::schema::{
    AtifTrajectoriesDocument, Case, CaseRunParams, CaseRunResult, Object, OnlineExecuteParams,
    OnlineExecuteResult, Window,
};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Runs the system under test on each case and records its raw output,
    /// up to the dataset's concurrency at a time.
    pub fn execute(&mut self, run: &Run, m: &Manifest, fixtures: &Fixtures) -> Result<()> {
        let d = &m.dataset;
        let n = self.concurrency(d);
        each(self.workers(&d.runtime, n)?, d.cases.iter().collect(), |worker, c| {
            run.write_output(&run_case(worker, d, c, fixture_results_for(fixtures, d, c, true)?)?)
        })?;
        Ok(())
    }

    /// Collects the dataset's production runs in window as its cases, and
    /// returns their outputs, so an online run is judged like any other.
    pub fn execute_online(&mut self, d: &mut Dataset, window: &Window) -> Result<Vec<Output>> {
        let mut outputs = Vec::new();
        let params = OnlineExecuteParams { dataset: &d.code, window, args: &d.args };
        let res: OnlineExecuteResult = self
            .call(&d.runtime, "online.execute", params)
            .with_context(|| format!("executing {}", d.name))?;
        info!("{:<24} {} cases", d.name, res.cases.len());

        for collected in res.cases {
            let c = collected.case;
            let mut out = Output {
                dataset: d.name.clone(),
                case: c.name.clone(),
                input: c.input.clone(),
                run_results: c.run_results.clone(),
                conversation_id: c.conversation_id.clone(),
                ..Default::default()
            };
            record_atif(&mut out, collected.atif);
            outputs.push(out);
            // Outputs are saved on their own, so the manifest's cases leave them out.
            d.cases.push(Case { run_results: None, conversation_id: None, ..c });
        }
        Ok(outputs)
    }
}

/// Runs one case. Its failure is recorded in the output rather than
/// returned, so one bad case doesn't stop the run.
fn run_case(
    worker: &mut Worker,
    d: &Dataset,
    c: &Case,
    fixture_results: BTreeMap<&str, &Object>,
) -> Result<Output> {
    let started_at = Utc::now();
    let start = Instant::now();
    let params = CaseRunParams { dataset: &d.code, case: c, fixture_results, args: &d.args };
    let res = worker.call::<CaseRunResult>("case.run", params);

    let mut out = Output {
        dataset: d.name.clone(),
        case: c.name.clone(),
        input: c.input.clone(),
        started_at: Some(started_at),
        ended_at: Some(Utc::now()),
        duration_seconds: start.elapsed().as_secs_f64(),
        ..Default::default()
    };
    match res {
        Ok(res) => {
            out.run_results = res.run_results;
            record_atif(&mut out, res.atif);
            if out.error.is_empty() {
                detail!("{}/{} ran in {:.2}s", d.name, c.name, out.duration_seconds);
            }
        }
        Err(e) if e.is::<Interrupted>() => return Err(e),
        Err(e) => {
            out.error = format!("{e:#}");
            warning!("{}/{} errored: {}", d.name, c.name, first_line(&out.error));
        }
    }
    Ok(out)
}

/// Keeps the run's ATIF document if it's valid, and its conversation ID if the
/// case has none. Otherwise the case errors, and keeps its run results to look
/// at.
fn record_atif(out: &mut Output, atif: Value) {
    match AtifTrajectoriesDocument::parse(&atif) {
        Ok(t) => {
            if out.conversation_id.is_none() {
                out.conversation_id = t.conversation_id().map(str::to_string);
            }
            out.atif = Some(atif);
        }
        Err(e) => {
            out.error = format!("{e:#}");
            warning!("{}/{} errored: {}", out.dataset, out.case, first_line(&out.error));
        }
    }
}
