use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, IsTerminal, Write};

use anyhow::{bail, Context, Result};

use crate::eac::{in_ci, Dataset, Engine, SeedEntry};
use crate::report;
use crate::schema::{
    Credential, CredentialsCheckParams, CredentialsCheckResult, CredentialsLoginParams,
    CredentialsLoginResult, Error,
};
use crate::worker::{check_interrupted, Interrupted, Worker};

/// The phases of a run whose credentials a command checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Seed,
    Collect,
    Judge,
}

pub const ALL_PHASES: &[Phase] = &[Phase::Seed, Phase::Collect, Phase::Judge];

/// A credential to check, with the runtime whose SDK checks it.
type Needed = (String, Credential);

/// Whether to log in to the credentials that aren't set up.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Login {
    /// Only on a terminal, after asking.
    Ask,
    Always,
}

impl Engine {
    /// Checks what the datasets need for phases before any phase starts. On a
    /// terminal, offers to log in to the credentials that aren't set up. CI
    /// sets credentials up itself, and checking them takes time, so they
    /// aren't checked there.
    pub fn check_credentials(&mut self, datasets: &[Dataset], phases: &[Phase]) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        self.ensure(needed(datasets, phases), Login::Ask)
    }

    /// Checks what tearing down the seeds needs.
    pub fn check_seed_credentials<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a SeedEntry>,
    ) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        let mut needed = Vec::new();
        for e in entries {
            add(&mut needed, &e.runtime, &e.seed.credentials);
        }
        self.ensure(needed, Login::Ask)
    }

    /// Checks everything the datasets need in any phase, and logs in to the
    /// credentials that aren't set up without asking.
    pub fn set_up_credentials(&mut self, datasets: &[Dataset]) -> Result<()> {
        let needed = needed(datasets, ALL_PHASES);
        if needed.is_empty() {
            info!("no dataset needs credentials");
            return Ok(());
        }
        self.ensure(needed, Login::Always)
    }

    /// Checks each credential and logs in to the ones that aren't set up as
    /// `login` allows. Fails listing the ones that still aren't.
    fn ensure(&mut self, needed: Vec<Needed>, login: Login) -> Result<()> {
        if needed.is_empty() {
            return Ok(());
        }
        report::phase("credentials");
        let checked = self.check(&needed)?;
        for ((_, c), &ok) in needed.iter().zip(&checked) {
            report::checked(ok, &c.name);
        }

        let mut failures = Vec::new();
        // Each credential logged in to, with the variables its login set.
        let mut logins: Vec<(Needed, BTreeMap<String, String>)> = Vec::new();
        for ((runtime, c), ok) in needed.into_iter().zip(checked) {
            if ok {
                continue;
            }
            let log_in = !c.manual
                && (login == Login::Always
                    || (on_terminal() && confirm(&format!("Set up {} now?", c.name))?));
            check_interrupted()?;
            if !log_in {
                failures.push(failure(&c, "missing or invalid"));
                continue;
            }
            match self.log_in(&runtime, &c) {
                Ok(env) => logins.push(((runtime, c), env)),
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => failures.push(failure(&c, &reason(&e))),
            }
        }

        if !logins.is_empty() {
            // Workers restart once, after every login, since imports can be slow.
            self.add_login_env(logins.iter().flat_map(|(_, env)| env.clone()).collect());
            let logged_in: Vec<Needed> = logins.iter().map(|(n, _)| n.clone()).collect();
            let rechecked = self.check(&logged_in)?;
            let mut working = BTreeMap::new();
            for (((_, c), env), ok) in logins.into_iter().zip(rechecked) {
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

    /// Whether each credential works, asking the SDK of each one's runtime.
    fn check(&mut self, needed: &[Needed]) -> Result<Vec<bool>> {
        let mut ok = vec![false; needed.len()];
        let runtimes: BTreeSet<&str> = needed.iter().map(|(r, _)| r.as_str()).collect();
        for runtime in runtimes {
            let indices: Vec<usize> =
                (0..needed.len()).filter(|&i| needed[i].0 == runtime).collect();
            let credentials: Vec<Credential> =
                indices.iter().map(|&i| needed[i].1.clone()).collect();
            let params = CredentialsCheckParams { credentials: &credentials };
            let res: CredentialsCheckResult =
                self.call(runtime, "credentials.check", params).context("checking credentials")?;
            if res.authenticated.len() != credentials.len() {
                bail!(
                    "the {runtime} worker checked {} credentials, but eac sent {}",
                    res.authenticated.len(),
                    credentials.len()
                );
            }
            for (i, authenticated) in indices.into_iter().zip(res.authenticated) {
                ok[i] = authenticated;
            }
        }
        Ok(ok)
    }

    /// Logs in on a worker started on the terminal, and returns the variables
    /// it sets.
    fn log_in(&mut self, runtime: &str, c: &Credential) -> Result<BTreeMap<String, String>> {
        let mut worker =
            Worker::spawn_attached(&format!("{runtime} login"), self.cfg.worker_command(runtime)?)?;
        let res: CredentialsLoginResult =
            worker.call("credentials.login", CredentialsLoginParams { credential: c })?;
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

/// What the datasets need for phases, each credential once.
fn needed(datasets: &[Dataset], phases: &[Phase]) -> Vec<Needed> {
    let mut needed = Vec::new();
    for d in datasets {
        if phases.contains(&Phase::Seed) {
            let seeds = d.cases.iter().flat_map(|c| &c.seeds);
            add(&mut needed, &d.runtime, seeds.flat_map(|s| &s.credentials));
        }
        if phases.contains(&Phase::Collect) {
            add(&mut needed, &d.runtime, &d.runner_credentials);
        }
        if phases.contains(&Phase::Judge) {
            let judges = d.used_judges().into_iter().filter_map(|j| d.judge_credentials.get(j));
            add(&mut needed, &d.runtime, judges.flatten());
        }
    }
    needed
}

/// Adds the credentials needed doesn't have yet. Credentials with the same
/// key are the same, and each runtime checks its own.
fn add<'a>(
    needed: &mut Vec<Needed>,
    runtime: &str,
    credentials: impl IntoIterator<Item = &'a Credential>,
) {
    for c in credentials {
        if !needed.iter().any(|(r, n)| r == runtime && n.key() == c.key()) {
            needed.push((runtime.to_string(), c.clone()));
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

/// A credential that isn't set up, with how to set it up by hand.
fn failure(c: &Credential, why: &str) -> String {
    let mut failure = format!("  {}: {why}", c.name);
    if !c.setup_instructions.is_empty() {
        failure += &format!("\n    {}", c.setup_instructions);
    }
    failure
}

/// Why logging in failed. An SDK's error leaves out its traceback, since
/// login fails by raising with a message.
fn reason(e: &anyhow::Error) -> String {
    match e.downcast_ref::<Error>() {
        Some(err) => err.message.clone(),
        None => format!("{e:#}"),
    }
}
