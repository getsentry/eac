use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Utc;

use super::seed::handles_for;
use crate::eac::{Dataset, Engine, Manifest, Output, Run, Seeds, Window};
use crate::report::first_line;
use crate::schema::{
    Case, CaseRunParams, CaseRunResult, Handle, OnlineCollectParams, OnlineCollectResult,
};
use crate::worker::{each, Interrupted, Worker};

impl Engine {
    /// Runs the system under test on each case and records its raw output,
    /// up to the dataset's concurrency at a time.
    pub fn collect(&mut self, run: &Run, m: &Manifest, seeds: &Seeds) -> Result<()> {
        for d in &m.datasets {
            let n = self.concurrency(d);
            let jobs = d.cases.iter().map(|c| Ok((c, handles_for(seeds, d, c, true)?)));
            each(self.workers(&d.runtime, n)?, jobs, |worker, (c, handles)| {
                run.write_output(&run_case(worker, d, c, handles)?)
            })?;
        }
        Ok(())
    }

    /// Collects each dataset's production runs in window as its cases, and
    /// returns their outputs, so an online run is judged like any other.
    pub fn collect_online(
        &mut self,
        datasets: &mut [Dataset],
        window: &Window,
    ) -> Result<Vec<Output>> {
        let mut outputs = Vec::new();
        for d in datasets {
            let params = OnlineCollectParams {
                dataset: &d.code,
                since: &window.since,
                until: &window.until,
                limit: window.limit,
                args: &d.args,
            };
            let res: OnlineCollectResult = self
                .call(&d.runtime, "online.collect", params)
                .with_context(|| format!("collecting {}", d.name))?;
            info!("{:<24} {} cases", d.name, res.cases.len());

            for c in res.cases {
                outputs.push(Output {
                    dataset: d.name.clone(),
                    case: c.name.clone(),
                    input: c.input.clone(),
                    output: c.output.clone(),
                    conversation_id: c.conversation_id.clone(),
                    ..Default::default()
                });
                // Outputs are saved on their own, so the manifest's cases leave them out.
                d.cases.push(Case { output: None, conversation_id: None, ..c });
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
    seeds: BTreeMap<&str, &Handle>,
) -> Result<Output> {
    // Tags the agent run so its trace can be found later.
    let conversation_id = format!("eval-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let started_at = Utc::now();
    let start = Instant::now();
    let params = CaseRunParams {
        dataset: &d.code,
        case: c,
        seeds,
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
            out.output = res.output;
            out.metrics = res.metrics;
            out.conversation_id = res.conversation_id.or(out.conversation_id);
            detail!("{}/{} ran in {:.2}s", d.name, c.name, out.duration_seconds);
        }
        Err(e) if e.is::<Interrupted>() => return Err(e),
        Err(e) => {
            out.error = format!("{e:#}");
            warning!("{}/{} errored: {}", d.name, c.name, first_line(&out.error));
        }
    }
    Ok(out)
}
