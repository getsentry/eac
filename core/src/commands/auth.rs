use anyhow::Result;

use crate::cli::Scope;
use crate::schema::{Mode, Object};

/// Checks every credential the selected datasets need, in any phase of
/// either mode, and logs in to the ones that aren't set up. Runners are
/// asked with their default args.
pub fn auth(scope: &Scope) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover_all(&mut engine)?;
    let mut datasets = Vec::new();
    for f in &found {
        if let Some(o) = &f.offline {
            let mut d = f.to_dataset(Mode::Offline, o.cases.clone());
            engine.validate_args(&mut d, Mode::Offline, &Object::new())?;
            datasets.push(d);
        }
        if let Some(o) = &f.online {
            let mut d = f.to_dataset(Mode::Online, vec![]);
            d.judges = o.judges.clone();
            engine.validate_args(&mut d, Mode::Online, &Object::new())?;
            datasets.push(d);
        }
    }
    engine.set_up_credentials(&datasets)
}
