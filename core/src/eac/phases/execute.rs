use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;

use super::seed::seed_results_for;
use crate::eac::{Dataset, Engine, Manifest, Output, Run, Seeds};
use crate::report::first_line;
use crate::schema::{
    AgentTrajectory, Case, CaseRunParams, CaseRunResult, Object, OnlineExecuteParams,
    OnlineExecuteResult, Window,
};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Runs the system under test on each case and records its raw output,
    /// up to the dataset's concurrency at a time.
    pub fn execute(&mut self, run: &Run, m: &Manifest, seeds: &Seeds) -> Result<()> {
        for d in &m.datasets {
            let n = self.concurrency(d);
            each(self.workers(&d.runtime, n)?, d.cases.iter().collect(), |worker, c| {
                run.write_output(&run_case(worker, d, c, seed_results_for(seeds, d, c, true)?)?)
            })?;
        }
        Ok(())
    }

    /// Collects each dataset's production runs in window as its cases, and
    /// returns their outputs, so an online run is judged like any other.
    pub fn execute_online(
        &mut self,
        datasets: &mut [Dataset],
        window: &Window,
    ) -> Result<Vec<Output>> {
        let mut outputs = Vec::new();
        for d in datasets {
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
                record_trajectory(&mut out, collected.trajectory);
                outputs.push(out);
                // Outputs are saved on their own, so the manifest's cases leave them out.
                d.cases.push(Case { run_results: None, conversation_id: None, ..c });
            }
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
    seed_results: BTreeMap<&str, &Object>,
) -> Result<Output> {
    // Tags the agent run so its trace can be found later.
    let conversation_id = format!("eval-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let started_at = Utc::now();
    let start = Instant::now();
    let params = CaseRunParams {
        dataset: &d.code,
        case: c,
        seed_results,
        args: &d.args,
        conversation_id: &conversation_id,
    };
    let res = worker.call::<CaseRunResult>("case.run", params);

    let mut out = Output {
        dataset: d.name.clone(),
        case: c.name.clone(),
        input: c.input.clone(),
        conversation_id: Some(conversation_id),
        started_at: Some(started_at),
        ended_at: Some(Utc::now()),
        duration_seconds: start.elapsed().as_secs_f64(),
        ..Default::default()
    };
    match res {
        Ok(res) => {
            out.run_results = res.run_results;
            out.conversation_id = res.conversation_id.or(out.conversation_id);
            record_trajectory(&mut out, res.trajectory);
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

/// Keeps the agent's trajectory if it's ATIF. Otherwise the case errors, and
/// keeps its run results to look at.
fn record_trajectory(out: &mut Output, trajectory: Value) {
    match AgentTrajectory::parse(&trajectory) {
        Ok(_) => out.trajectory = Some(trajectory),
        Err(e) => {
            out.error = format!("{e:#}");
            warning!("{}/{} errored: {}", out.dataset, out.case, first_line(&out.error));
        }
    }
}
