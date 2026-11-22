use std::collections::BTreeSet;

use anyhow::{bail, Result};

use super::{Dataset, Discovered};
use crate::report::join_or_none;
use crate::schema::{Case, Mode};

/// Which offline cases a command runs, from --case and --split.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub cases: Vec<String>,
    pub splits: Vec<String>,
}

/// Picks each offline dataset's cases named by --case, or all of them, then
/// filters by --split. A bare run skips disabled cases, but naming a case or
/// one of its splits opts it in.
pub fn select(found: &[Discovered], sel: &Selection) -> Result<Vec<Dataset>> {
    let offline: Vec<&Discovered> = found.iter().filter(|d| d.config.offline.is_some()).collect();
    if offline.is_empty() {
        bail!("no selected dataset has offline cases");
    }

    let cases = || offline.iter().flat_map(|d| &d.cases);
    let known_cases: BTreeSet<&str> = cases().map(|c| c.name.as_str()).collect();
    let known_splits: BTreeSet<&str> =
        cases().flat_map(|c| &c.splits).map(String::as_str).collect();
    check_known("case", &sel.cases, &known_cases)?;
    check_known("split", &sel.splits, &known_splits)?;

    let explicit = !sel.cases.is_empty() || !sel.splits.is_empty();

    let mut out = Vec::new();
    for d in offline {
        let picked: Vec<Case> = (d.cases.iter())
            .filter(|c| sel.cases.is_empty() || sel.cases.contains(&c.name))
            .filter(|c| sel.splits.is_empty() || c.splits.iter().any(|s| sel.splits.contains(s)))
            .filter(|c| c.enabled || explicit)
            .cloned()
            .collect();
        if !picked.is_empty() {
            out.push(d.to_dataset(Mode::Offline, picked));
        }
    }

    if out.is_empty() {
        bail!("no cases matched");
    }
    Ok(out)
}

fn check_known(what: &str, wanted: &[String], known: &BTreeSet<&str>) -> Result<()> {
    let unknown: Vec<&str> =
        wanted.iter().map(String::as_str).filter(|w| !known.contains(w)).collect();
    if !unknown.is_empty() {
        bail!("unknown {what} {}; available: {}", unknown.join(", "), join_or_none(known));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eac::DatasetConfig;

    fn case(name: &str, splits: &[&str], enabled: bool) -> Case {
        Case {
            name: name.to_string(),
            splits: splits.iter().map(|s| s.to_string()).collect(),
            enabled,
            ..Default::default()
        }
    }

    fn found(cases: Vec<Case>) -> Vec<Discovered> {
        let yaml = "{name: chat, runtime: python, offline: {runner: 'evals.chat:Runner', cases: 'evals.chat:CASES'}}";
        let config: DatasetConfig = serde_yaml::from_str(yaml).unwrap();
        vec![Discovered { config, cases }]
    }

    fn names(found: &[Discovered], sel: Selection) -> Vec<String> {
        select(found, &sel).unwrap()[0].cases.iter().map(|c| c.name.clone()).collect()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn disabled_cases_need_opting_in() {
        let f = found(vec![
            case("a", &["smoke"], true),
            case("b", &["smoke"], false),
            case("c", &[], true),
        ]);
        assert_eq!(names(&f, Selection::default()), ["a", "c"]);
        assert_eq!(
            names(&f, Selection { splits: strings(&["smoke"]), ..Default::default() }),
            ["a", "b"]
        );
        assert_eq!(names(&f, Selection { cases: strings(&["b"]), ..Default::default() }), ["b"]);
    }

    #[test]
    fn cases_and_splits_intersect() {
        let f = found(vec![case("a", &["smoke"], true), case("c", &["slow"], true)]);
        let both = |cases, splits| Selection { cases: strings(cases), splits: strings(splits) };
        assert_eq!(names(&f, both(&["a"], &["smoke"])), ["a"]);
        assert!(select(&f, &both(&["a"], &["slow"])).is_err());
        assert!(select(&f, &both(&["smoke"], &[])).is_err(), "a split is not a case");
    }
}
