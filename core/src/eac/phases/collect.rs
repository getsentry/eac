//! Collects each case's output by running the system under test offline, or
//! by fetching production records online.

use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Utc;

use super::seed::handles_for;
use crate::eac::report::first_line;
use crate::eac::{Dataset, Engine, Manifest, Output, Run, Seeds, Window};
use crate::schema::{Case, CaseExecuteParams, CaseExecuteResult, OnlineFetchParams, OnlineFetchResult};
use crate::worker::{each, Interrupted};

impl Engine {
    /// Runs the system under test on each case and records its raw output,
    /// up to the dataset's concurrency at a time.
    pub fn collect(&mut self, run: &Run, m: &Manifest, seeds: &Seeds) -> Result<()> {
        let cancel = self.cancel;
        for d in &m.datasets {
            let n = self.concurrency(d);
            let workers = self.workers.first(&d.runtime, n)?;
            let jobs = d.cases.iter().map(|c| handles_for(seeds, d, c, true).map(|h| (c, h)));
            each(workers, cancel, jobs, |worker, (c, handles)| {
                let conversation_id = new_conversation_id();

                let started_at = Utc::now();
                let start = Instant::now();
                let params = CaseExecuteParams {
                    dataset: &d.code,
                    case: c,
                    seeds: handles,
                    args: &d.args,
                    conversation_id: &conversation_id,
                };
                let res: Result<CaseExecuteResult> = worker.call(cancel, "case.execute", params);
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
                        if res.conversation_id.is_some() {
                            out.conversation_id = res.conversation_id;
                        }
                        detail!("{}/{} ran in {:.2}s", d.name, c.name, out.duration_seconds);
                    }
                    Err(e) if e.is::<Interrupted>() => return Err(e),
                    Err(e) => {
                        // Recorded as an error output so one bad case doesn't
                        // stop the run.
                        out.error = format!("{e:#}");
                        warning!("{}/{} errored: {}", d.name, c.name, first_line(&out.error));
                    }
                }
                run.write_output(&out)
            })?;
        }
        Ok(())
    }

    /// Pulls each dataset's production records in window and returns them as
    /// outputs, so an online run is judged like any other.
    pub fn fetch(&mut self, datasets: &mut [Dataset], window: &Window) -> Result<Vec<Output>> {
        let mut outputs = Vec::new();
        for d in datasets.iter_mut() {
            let params = OnlineFetchParams {
                dataset: &d.code,
                since: &window.since,
                until: &window.until,
                limit: window.limit,
                args: &d.args,
            };
            let res: OnlineFetchResult = self
                .call(&d.runtime, "online.fetch", params)
                .with_context(|| format!("fetching {}", d.name))?;
            info!("{:<24} {} records", d.name, res.records.len());

            d.cases = res
                .records
                .iter()
                .map(|r| Case::named(r.id.clone(), r.input.clone()))
                .collect();
            outputs.extend(res.records.into_iter().map(|r| Output {
                dataset: d.name.clone(),
                case: r.id,
                input: r.input,
                output: r.output,
                conversation_id: r.conversation_id,
                ..Default::default()
            }));
        }
        Ok(outputs)
    }
}

/// Tags the agent run so its trace can be found later.
fn new_conversation_id() -> String {
    format!("eval-{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}
