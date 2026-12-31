use std::collections::BTreeMap;
use std::io::{self, BufRead, IsTerminal, Write};

use anyhow::{bail, Context, Result};

use crate::eac::{in_ci, Dataset, Engine};
use crate::report;
pub use crate::schema::Phase;
use crate::schema::{
    Credential, CredentialsCheckParams, CredentialsCheckResult, CredentialsLoginParams,
    CredentialsLoginResult, Error, Mode,
};
use crate::worker::{check_interrupted, Interrupted, Worker};

pub const ALL_PHASES: &[Phase] = &[Phase::Setup, Phase::Execute, Phase::Judge];

impl Engine {
    /// Checks the credentials the phases need before any of them start. On a
    /// terminal, offers to log in to missing ones. Skipped in CI, which sets
    /// up its own.
    pub fn check_credentials(&mut self, d: &Dataset, phases: &[Phase]) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        let checked = self.check(d, phases)?;
        if checked.is_empty() {
            return Ok(());
        }
        report::phase("credentials");
        for c in &checked {
            report::checked(c.authenticated, &c.name);
        }

        let mut failures = Vec::new();
        // Each credential logged in to, with the variables its login set.
        let mut logins: Vec<(Credential, BTreeMap<String, String>)> = Vec::new();
        for c in checked.into_iter().filter(|c| !c.authenticated) {
            let log_in = !c.manual && on_terminal() && confirm(&format!("Set up {} now?", c.name))?;
            check_interrupted()?;
            if !log_in {
                failures.push(failure(&c, "missing or invalid"));
                continue;
            }
            match self.log_in(d, &c) {
                Ok(env) => logins.push((c, env)),
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => failures.push(failure(&c, &reason(&e))),
            }
        }

        if !logins.is_empty() {
            // Workers restart once, after every login, since imports can be slow.
            self.add_login_env(logins.iter().flat_map(|(_, env)| env.clone()).collect());
            let rechecked = self.check(d, phases)?;
            let mut working = BTreeMap::new();
            for (c, env) in logins {
                let ok = rechecked.iter().any(|r| r.id == c.id && r.authenticated);
                report::checked(ok, &c.name);
                if ok {
                    working.extend(env);
                } else {
                    failures.push(failure(&c, "still not set up after logging in"));
                }
            }
            self.save(&working);
        }

        if !failures.is_empty() {
            bail!("credentials aren't set up:\n{}", failures.join("\n"));
        }
        Ok(())
    }

    /// Asks the SDK which credentials the phases need and whether each works.
    fn check(&mut self, d: &Dataset, phases: &[Phase]) -> Result<Vec<Credential>> {
        let params = CredentialsCheckParams {
            dataset: &d.code,
            phases,
            cases: match d.code.mode {
                Mode::Offline => d.cases.iter().map(|c| c.name.as_str()).collect(),
                Mode::Online => vec![],
            },
            judges: &d.judges,
        };
        let res: CredentialsCheckResult =
            self.call(&d.runtime, "credentials.check", params).context("checking credentials")?;
        Ok(res.credentials)
    }

    /// Logs in on a worker started on the terminal, and returns the variables
    /// it sets.
    fn log_in(&mut self, d: &Dataset, c: &Credential) -> Result<BTreeMap<String, String>> {
        let command = self.cfg.worker_command(&d.runtime)?;
        let mut worker = Worker::spawn_attached(&format!("{} login", d.runtime), command)?;
        let params = CredentialsLoginParams { dataset: &d.code, id: &c.id };
        let res: CredentialsLoginResult = worker.call("credentials.login", params)?;
        if let Some(bad) = res.env.keys().find(|k| !is_var_name(k)) {
            bail!("login returned {bad:?}, which isn't an environment variable name");
        }
        Ok(res.env)
    }

    /// Saves variables from logins that worked, so later commands have them.
    /// A failure only warns, since this command already has them.
    fn save(&self, vars: &BTreeMap<String, String>) {
        if vars.is_empty() {
            return;
        }
        let names: Vec<&str> = vars.keys().map(String::as_str).collect();
        match self.cfg.save_credentials(vars) {
            Ok(path) => {
                let path = path.strip_prefix(&self.cfg.root).unwrap_or(&path);
                detail!("saved {} to {}", names.join(", "), path.display());
            }
            Err(e) => warning!("couldn't save {}: {e:#}", names.join(", ")),
        }
    }
}

fn is_var_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn on_terminal() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Asks a yes or no question on the terminal. Enter means yes.
fn confirm(question: &str) -> Result<bool> {
    eprint!("  {question} [Y/n] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    if io::stdin().lock().read_line(&mut answer)? == 0 {
        eprintln!();
        return Ok(false);
    }
    let answer = answer.trim().to_lowercase();
    Ok(answer.is_empty() || answer == "y" || answer == "yes")
}

/// A credential that isn't set up, and why.
fn failure(c: &Credential, why: &str) -> String {
    format!("  {}: {why}", c.name)
}

/// Why logging in failed. An SDK's error leaves out its traceback, since
/// login fails by raising with a message.
fn reason(e: &anyhow::Error) -> String {
    match e.downcast_ref::<Error>() {
        Some(err) => err.message.clone(),
        None => format!("{e:#}"),
    }
}
