//! `eac upload`: send a judged run to its result upload providers again.

use anyhow::{bail, Result};

use super::runs::mode_of;
use crate::cli::{Project, RunRef};
use crate::eac::{report, CONFIG_FILE, DATASET_FILE};

/// Uploads an already-judged run again.
pub fn upload(project: &Project, run_ref: &RunRef) -> Result<()> {
    let mut engine = project.engine()?;
    let (run, m) = run_ref.open(&engine)?;
    let mode = mode_of(&m);
    if !engine.uploads(&m) {
        let section = if m.online { "online" } else { "offline" };
        bail!(
            "run {} has nowhere to go: add a result_upload_provider under {section} in {CONFIG_FILE}, or in its datasets' {DATASET_FILE}",
            run.id
        );
    }
    let mut summary = run.read_summary()?;
    // The saved summary leaves out its cases; uploads count them per provider.
    summary.results = run.read_scores()?;
    let results = run.read_results()?;
    engine.check_providers(mode, true)?;
    report::phase("upload");
    engine.upload(&run, &m, &summary, &results)
}
