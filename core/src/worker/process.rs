use std::io::{self, PipeWriter, Write};
use std::os::fd::AsFd;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::interrupted::Interrupted;
use super::logs::{self, LogFn};
use super::pipes;
use super::responses::Responses;
use crate::schema::{Credential, Ready, Request, Response, VERSION};

/// How long a closing worker gets to exit before it is killed.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Worker {
    /// e.g. "python worker" or "result_upload_provider evals.upload:Upload", for messages.
    label: String,
    capabilities: Vec<String>,
    /// What a provider declared it needs.
    credentials: Vec<Credential>,
    child: Child,
    /// None once closed.
    requests: Option<PipeWriter>,
    responses: Responses,
    next_id: u64,
    /// The stdout/stderr forwarders, joined on close so no line is lost.
    logs: Vec<JoinHandle<()>>,
}

/// What a worker's stdin, stdout and stderr are connected to.
#[derive(Clone, Copy)]
enum Output {
    /// No stdin, and each line of output goes to the LogFn.
    Logs(LogFn),
    /// eac's terminal, so the process can prompt.
    Terminal,
}

impl Worker {
    /// Starts cmd in dir and waits for its ready line.
    pub fn spawn(
        label: &str,
        cmd: Command,
        dir: &Path,
        on_log: LogFn,
        cancel: &AtomicBool,
    ) -> Result<Worker> {
        Worker::start(label, cmd, dir, Output::Logs(on_log), cancel)
    }

    /// Like spawn, but on eac's terminal so the process can prompt, e.g. to
    /// log in. Its stdout goes to eac's stderr, which keeps eac's stdout for
    /// output meant to be piped.
    pub fn spawn_attached(
        label: &str,
        cmd: Command,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Result<Worker> {
        Worker::start(label, cmd, dir, Output::Terminal, cancel)
    }

    fn start(
        label: &str,
        mut cmd: Command,
        dir: &Path,
        output: Output,
        cancel: &AtomicBool,
    ) -> Result<Worker> {
        let program = cmd.get_program().to_string_lossy().into_owned();
        cmd.current_dir(dir);
        match output {
            Output::Logs(_) => cmd
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
            Output::Terminal => cmd
                .stdin(Stdio::inherit())
                .stdout(io::stderr().as_fd().try_clone_to_owned()?)
                .stderr(Stdio::inherit()),
        };
        let (mut child, requests, responses) =
            pipes::spawn(&mut cmd).with_context(|| format!("starting {label} ({program})"))?;
        let logs = match output {
            Output::Logs(on_log) => logs::forward_output(&mut child, on_log),
            Output::Terminal => vec![],
        };

        // From here on, an early return closes the worker via Drop.
        let mut worker = Worker {
            label: label.to_string(),
            capabilities: vec![],
            credentials: vec![],
            child,
            requests: Some(requests),
            responses: Responses::read(responses),
            next_id: 0,
            logs,
        };
        let ready = worker.ready(cancel)?;
        worker.capabilities = ready.capabilities;
        worker.credentials = ready.credentials;
        Ok(worker)
    }

    /// Waits for the ready line and checks its protocol version.
    fn ready(&self, cancel: &AtomicBool) -> Result<Ready> {
        let label = &self.label;
        let ready = match self.responses.next_line(cancel) {
            Ok(line) => line.and_then(|l| serde_json::from_str::<Ready>(&l).ok()),
            Err(e) if e.is::<Interrupted>() => return Err(e),
            Err(_) => None,
        };
        let Some(ready) = ready else {
            bail!("{label} exited before it was ready; see its output above");
        };
        if ready.protocol != VERSION {
            bail!(
                "{label} speaks protocol v{}, CLI speaks v{VERSION}: upgrade it",
                ready.protocol
            );
        }
        Ok(ready)
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
    }

    pub fn credentials(&self) -> &[Credential] {
        &self.credentials
    }

    /// Sends one request and decodes its result. A missing or null result
    /// decodes as T's default.
    pub fn call<T, P>(&mut self, cancel: &AtomicBool, method: &str, params: P) -> Result<T>
    where
        T: DeserializeOwned + Default,
        P: Serialize,
    {
        self.next_id += 1;
        let id = self.next_id;
        let mut line = serde_json::to_vec(&Request { id, method, params })?;
        line.push(b'\n');
        let requests = self
            .requests
            .as_mut()
            .ok_or_else(|| anyhow!("worker is closed"))?;
        requests
            .write_all(&line)
            .with_context(|| format!("sending {method} to {}", self.label))?;

        loop {
            let line = match self.responses.next_line(cancel) {
                Ok(Some(line)) => line,
                Ok(None) => bail!("{} exited during {method}", self.label),
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => bail!("{} exited during {method}: {e}", self.label),
            };
            // Skip anything that isn't this call's response, such as a stale
            // reply to a call that stopped waiting.
            let Ok(resp) = serde_json::from_str::<Response>(&line) else {
                continue;
            };
            if resp.id != id {
                continue;
            }
            if let Some(err) = resp.error {
                return Err(err.into());
            }
            if resp.result.is_null() {
                return Ok(T::default());
            }
            return Ok(serde_json::from_value(resp.result)?);
        }
    }
}

impl Drop for Worker {
    /// Asks the worker to exit by closing its request pipe, killing it if it
    /// hasn't within CLOSE_TIMEOUT.
    fn drop(&mut self) {
        drop(self.requests.take());
        let deadline = Instant::now() + CLOSE_TIMEOUT;
        while let Ok(None) = self.child.try_wait() {
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.wait();
        for log in self.logs.drain(..) {
            let _ = log.join();
        }
    }
}
