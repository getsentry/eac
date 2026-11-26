//! Says when a newer eac release is out than the CLI or an SDK a worker ran
//! on. The latest release is looked up on a thread while the command runs, and
//! only reported if the lookup finished by the end. Skipped in CI, when stderr
//! isn't a terminal, or with EAC_NO_UPDATE_CHECK set.

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::thread;

use semver::Version;

use crate::schema::Sdk;

/// Redirects to the latest release's page, /releases/tag/<version>.
const LATEST: &str = "https://github.com/getsentry/eac/releases/latest";

/// Each SDK version workers reported, by language.
static SDKS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Notes the SDK a worker runs on, from its ready line.
pub fn saw_sdk(sdk: &Sdk) {
    let mut sdks = SDKS.lock().unwrap_or_else(|e| e.into_inner());
    sdks.insert(sdk.language.clone(), sdk.version.clone());
}

/// Starts looking up the latest release's version.
pub fn start() -> Option<Receiver<Version>> {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("EAC_NO_UPDATE_CHECK") || set("CI") || !std::io::stderr().is_terminal() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if let Some(version) = latest() {
            let _ = tx.send(version);
        }
    });
    Some(rx)
}

/// Prints what's older than the latest release, if the lookup has finished.
pub fn finish(latest: Option<Receiver<Version>>) {
    let Some(latest) = latest.and_then(|rx| rx.try_recv().ok()) else { return };
    let sdks = SDKS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let outdated = outdated(&latest, env!("CARGO_PKG_VERSION"), &sdks);
    if outdated.is_empty() {
        return;
    }
    eprintln!();
    warning!("There's a new version of eac:");
    for line in outdated {
        warning!("  {line}");
    }
    detail!("{LATEST}");
}

fn latest() -> Option<Version> {
    let agent: ureq::Agent = ureq::Agent::config_builder().max_redirects(0).build().into();
    let response = agent.head(LATEST).call().ok()?;
    let location = response.headers().get("location")?.to_str().ok()?;
    let (_, tag) = location.rsplit_once("/tag/")?;
    Version::parse(tag.trim_start_matches('v')).ok()
}

/// A line for the CLI and each SDK older than latest.
fn outdated(latest: &Version, cli: &str, sdks: &BTreeMap<String, String>) -> Vec<String> {
    let older = |version: &str| Version::parse(version).is_ok_and(|v| v < *latest);
    let mut lines = Vec::new();
    if older(cli) {
        lines.push(format!("CLI {latest} is out, you are using {cli}"));
    }
    for (language, version) in sdks {
        if older(version) {
            lines.push(format!("{language} SDK {latest} is out, you are using {version}"));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_for_whatever_is_older() {
        let latest = Version::new(0, 2, 0);
        let sdks = BTreeMap::from([("Python".to_string(), "0.1.0".to_string())]);
        assert_eq!(
            outdated(&latest, "0.1.0", &sdks),
            [
                "CLI 0.2.0 is out, you are using 0.1.0",
                "Python SDK 0.2.0 is out, you are using 0.1.0",
            ]
        );
        // Up to date, or a build from main ahead of the release.
        assert_eq!(
            outdated(&latest, "0.2.0", &sdks),
            ["Python SDK 0.2.0 is out, you are using 0.1.0"]
        );
        assert!(outdated(&latest, "0.3.0", &BTreeMap::new()).is_empty());
    }
}
