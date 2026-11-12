//! Checks the credentials a command's phases need before any of them starts,
//! and logs in to the ones that aren't set up.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::atomic::Ordering;

use anyhow::{bail, Context, Result};

use crate::eac::{report, Dataset, Engine, ProviderKind, SeedEntry};
use crate::schema::{
    Credential, CredentialsCheckParams, CredentialsCheckResult, CredentialsLoginParams,
    CredentialsLoginResult, Error, Mode,
};
use crate::worker::{Interrupted, Worker};

/// The phases of a run whose credentials a command checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Seed,
    Collect,
    Judge,
}

/// Whether a credential that isn't set up gets logged in to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Login {
    /// After asking, when eac runs on a terminal.
    Ask,
    /// Without asking, as `eac auth` does.
    Always,
}

/// Each credential to check once, with the runtime whose SDK checks it.
#[derive(Default)]
struct Needed {
    seen: HashSet<String>,
    list: Vec<(String, Credential)>,
}

impl Needed {
    fn add<'a>(&mut self, runtime: &str, credentials: impl IntoIterator<Item = &'a Credential>) {
        for c in credentials {
            if self.seen.insert(format!("{runtime}:{}", c.key())) {
                self.list.push((runtime.to_string(), c.clone()));
            }
        }
    }
}

impl Engine {
    /// Checks what the datasets need for phases, and for uploading results if
    /// uploading, before any phase starts. On a terminal, offers to log in to
    /// the credentials that aren't set up.
    pub fn check_credentials(
        &mut self,
        datasets: &[Dataset],
        phases: &[Phase],
        uploading: bool,
    ) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        let needed = self.needed(datasets, phases, uploading)?;
        self.ensure(needed, Login::Ask)
    }

    /// Checks what tearing down the seeds needs.
    pub fn check_seed_credentials<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a SeedEntry>,
    ) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        let mut needed = Needed::default();
        for e in entries {
            needed.add(&e.runtime, &e.seed.credentials);
        }
        self.ensure(needed, Login::Ask)
    }

    /// Checks what pruning needs: every seed cache provider's credentials,
    /// since prune lists and deletes seeds in all of them, and what tearing
    /// down the seeds needs.
    pub fn check_prune_credentials<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a SeedEntry>,
    ) -> Result<()> {
        if in_ci() {
            return Ok(());
        }
        let mut needed = Needed::default();
        let caches = self.providers.all_credentials(ProviderKind::SeedCache, Mode::Offline)?;
        for (runtime, c) in &caches {
            needed.add(runtime, [c]);
        }
        for e in entries {
            needed.add(&e.runtime, &e.seed.credentials);
        }
        self.ensure(needed, Login::Ask)
    }

    /// Checks everything the datasets need in any phase, and logs in to the
    /// credentials that aren't set up without asking.
    pub fn set_up_credentials(&mut self, datasets: &[Dataset]) -> Result<()> {
        let needed = self.needed(datasets, &[Phase::Seed, Phase::Collect, Phase::Judge], true)?;
        if needed.list.is_empty() {
            info!("no dataset needs credentials");
            return Ok(());
        }
        self.ensure(needed, Login::Always)
    }

    fn needed(
        &mut self,
        datasets: &[Dataset],
        phases: &[Phase],
        uploading: bool,
    ) -> Result<Needed> {
        let mut kinds = Vec::new();
        if phases.contains(&Phase::Seed) {
            kinds.push(ProviderKind::SeedCache);
        }
        if phases.contains(&Phase::Judge) {
            kinds.push(ProviderKind::AgentTrace);
        }
        if uploading {
            kinds.push(ProviderKind::ResultUpload);
        }
        let mut needed = Needed::default();
        for d in datasets {
            if phases.contains(&Phase::Seed) {
                let seeds = d.cases.iter().flat_map(|c| &c.seeds);
                needed.add(&d.runtime, seeds.flat_map(|s| &s.credentials));
            }
            if phases.contains(&Phase::Collect) {
                needed.add(&d.runtime, &d.runner_credentials);
            }
            if phases.contains(&Phase::Judge) {
                // A run's own judges replace each case's.
                let judges: Vec<&String> = if d.judges.is_empty() {
                    d.cases.iter().flat_map(|c| &c.judges).collect()
                } else {
                    d.judges.iter().collect()
                };
                let credentials = judges
                    .into_iter()
                    .filter_map(|j| d.judge_credentials.get(j));
                needed.add(&d.runtime, credentials.flatten());
            }
            for &kind in &kinds {
                for (runtime, c) in self.providers.credentials(kind, d.code.mode, &d.name)? {
                    needed.add(&runtime, [&c]);
                }
            }
        }
        Ok(needed)
    }

    /// Checks each credential and logs in to the ones that aren't set up as
    /// login allows. Fails listing the ones that still aren't.
    fn ensure(&mut self, needed: Needed, login: Login) -> Result<()> {
        let needed = needed.list;
        if needed.is_empty() {
            return Ok(());
        }
        report::phase("credentials");
        let checked = self.check(&needed)?;
        for ((_, c), &ok) in needed.iter().zip(&checked) {
            report::checked(ok, &c.name);
        }

        let mut failures = Vec::new();
        let mut logged_in = Vec::new();
        let mut env = BTreeMap::new();
        for ((runtime, c), ok) in needed.iter().zip(checked) {
            if ok {
                continue;
            }
            let attempt = !c.manual
                && match login {
                    Login::Always => true,
                    Login::Ask => on_terminal() && confirm(&format!("Set up {} now?", c.name))?,
                };
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Interrupted.into());
            }
            if !attempt {
                failures.push(failure(c, "missing or invalid"));
                continue;
            }
            match self.log_in(runtime, c) {
                Ok(returned) => {
                    env.extend(returned.clone());
                    logged_in.push(((runtime.clone(), c.clone()), returned));
                }
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => failures.push(failure(c, &reason(&e))),
            }
        }
        if !logged_in.is_empty() {
            // Restarted once, after every login, since imports can be slow.
            self.add_login_env(env);
            let (credentials, returned): (Vec<_>, Vec<_>) = logged_in.into_iter().unzip();
            let rechecked = self.check(&credentials)?;
            let mut working = BTreeMap::new();
            for (((_, c), env), ok) in credentials.iter().zip(returned).zip(rechecked) {
                report::checked(ok, &c.name);
                if ok {
                    working.extend(env);
                } else {
                    failures.push(failure(c, "still not set up after logging in"));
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
    fn check(&mut self, needed: &[(String, Credential)]) -> Result<Vec<bool>> {
        let mut ok = vec![false; needed.len()];
        let mut runtimes: Vec<&str> = needed.iter().map(|(r, _)| r.as_str()).collect();
        runtimes.sort_unstable();
        runtimes.dedup();
        for runtime in runtimes {
            let (indices, credentials): (Vec<usize>, Vec<Credential>) = (needed.iter().enumerate())
                .filter(|(_, (r, _))| r == runtime)
                .map(|(i, (_, c))| (i, c.clone()))
                .unzip();
            let res: CredentialsCheckResult = self
                .call(
                    runtime,
                    "credentials.check",
                    CredentialsCheckParams {
                        credentials: &credentials,
                    },
                )
                .context("checking credentials")?;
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
        let cmd = self.cfg.worker_command(runtime)?;
        let label = format!("{runtime} login");
        let res: CredentialsLoginResult = {
            let mut worker = Worker::spawn_attached(&label, cmd, &self.cfg.root, self.cancel)?;
            worker.call(
                self.cancel,
                "credentials.login",
                CredentialsLoginParams { credential: c },
            )?
        };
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
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// CI sets credentials up itself, and checking them takes time, so they're
/// only checked outside it. Most CI services set CI.
fn in_ci() -> bool {
    std::env::var("CI").is_ok_and(|v| !v.is_empty() && v != "false" && v != "0")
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
