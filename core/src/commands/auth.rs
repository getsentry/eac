use anyhow::Result;

use crate::cli::Scope;
use crate::schema::{Mode, Object};

/// Checks every credential the selected datasets need, in any phase of
/// either mode, and logs in to the ones that aren't set up. Runners are
/// asked with their default args.
pub fn auth(scope: &Scope) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let mut datasets = Vec::new();
    for d in scope.discover(&mut engine, None)? {
        if d.config.offline.is_some() {
            datasets.push(d.to_dataset(Mode::Offline, d.cases.clone()));
        }
        if let Some(o) = &d.config.online {
            let mut online = d.to_dataset(Mode::Online, vec![]);
            online.judges = o.judges.iter().map(|j| j.name.clone()).collect();
            datasets.push(online);
        }
    }
    for d in &mut datasets {
        engine.validate_args(d, &Object::new())?;
    }
    engine.set_up_credentials(&datasets)
}
