//! Result upload providers, which send judged runs somewhere, such as the
//! evals platform.

use anyhow::{Context, Result};

use super::processes::{on, Providers};
use crate::eac::{aggregate, Manifest, Provider, ProviderKind, Run, RunResult, Status, Summary};
use crate::schema::{Mode, ResultUploadParams, ResultUploadResult};

impl Providers {
    /// Sends the judged run to the result upload providers its datasets use.
    /// Each provider gets the run with just the datasets that go to it.
    pub fn upload(
        &mut self,
        run: &Run,
        m: &Manifest,
        summary: &Summary,
        results: &[RunResult],
    ) -> Result<()> {
        for (p, datasets) in self.upload_routes(m) {
            let (manifest, summary, results) = only(m, summary, results, &datasets);
            let params = ResultUploadParams {
                run_id: &run.id,
                run_dir: &run.dir,
                manifest: &manifest,
                summary: &summary,
                results: &results,
            };
            let res: ResultUploadResult = self
                .call(&p, "result_upload.upload", params)
                .with_context(|| format!("uploading with {}", p.label()))?;
            match res.url {
                Some(url) => info!("{}: {url}", p.path),
                None => info!("uploaded with {}", p.path),
            }
        }
        Ok(())
    }

    /// Whether any of a judged run's datasets has a result upload provider.
    pub fn uploads(&self, m: &Manifest) -> bool {
        !self.upload_routes(m).is_empty()
    }

    /// Each result upload provider that's on, with the run's datasets that
    /// use it, in the order the datasets first name them.
    fn upload_routes(&self, m: &Manifest) -> Vec<(Provider, Vec<String>)> {
        let mode = if m.online { Mode::Online } else { Mode::Offline };
        let mut routes: Vec<(Provider, Vec<String>)> = Vec::new();
        for d in &m.datasets {
            for p in on(self.cfg.providers(ProviderKind::ResultUpload, mode, &d.name)) {
                match routes.iter_mut().find(|(q, _)| q.key() == p.key()) {
                    Some((_, names)) => names.push(d.name.clone()),
                    None => routes.push((p, vec![d.name.clone()])),
                }
            }
        }
        routes
    }
}

/// A judged run with only the named datasets, its totals counted again.
fn only(
    m: &Manifest,
    summary: &Summary,
    results: &[RunResult],
    datasets: &[String],
) -> (Manifest, Summary, Vec<RunResult>) {
    let keep = |name: &str| datasets.iter().any(|d| d == name);
    let mut m = m.clone();
    m.datasets.retain(|d| keep(&d.name));
    let mut summary = summary.clone();
    summary.results.retain(|r| keep(&r.dataset));
    let count = |status| summary.results.iter().filter(|r| r.status == status).count();
    summary.total = summary.results.len();
    summary.passed = count(Status::Passed);
    summary.failed = count(Status::Failed);
    summary.errors = count(Status::Error);
    if summary.online {
        summary.judges = aggregate(&summary.results);
    }
    let results = (results.iter())
        .filter(|r| keep(&r.dataset_name))
        .cloned()
        .collect();
    (m, summary, results)
}
