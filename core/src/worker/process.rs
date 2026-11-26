use std::io::{self, PipeWriter, Write};
use std::os::fd::AsFd;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::responses::Responses;
use super::{check_interrupted, logs, pipes, Interrupted};
use crate::schema::{Ready, Request, Response, VERSION};

/// How long a closing worker gets to exit before it is killed.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Worker {
    /// e.g. "python worker 2", for messages.
    label: String,
    child: Child,
    /// None once closed.
    requests: Option<PipeWriter>,
    responses: Responses,
    next_id: u64,
    /// The stdout/stderr forwarders, joined on close so no line is lost.
    logs: Vec<JoinHandle<()>>,
}

impl Worker {
    /// Starts cmd and waits for its ready line. Its stdout and stderr are
    /// forwarded as logs.
    pub fn spawn(label: &str, mut cmd: Command) -> Result<Worker> {
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        Worker::start(label, cmd)
    }

    /// Like spawn, but on eac's terminal so the process can prompt, e.g. to
    /// log in. Its stdout goes to eac's stderr, which keeps eac's stdout for
    /// output meant to be piped.
    pub fn spawn_attached(label: &str, mut cmd: Command) -> Result<Worker> {
        let stdout = io::stderr().as_fd().try_clone_to_owned()?;
        cmd.stdin(Stdio::inherit()).stdout(stdout).stderr(Stdio::inherit());
        Worker::start(label, cmd)
    }

    fn start(label: &str, mut cmd: Command) -> Result<Worker> {
        let program = cmd.get_program().to_string_lossy().into_owned();
        let (mut child, requests, responses) =
            pipes::spawn(&mut cmd).with_context(|| format!("starting {label} ({program})"))?;
        // From here on, an early return closes the worker via Drop.
        let worker = Worker {
            label: label.to_string(),
            logs: logs::forward_output(&mut child),
            child,
            requests: Some(requests),
            responses: Responses::read(responses),
            next_id: 0,
        };
        worker.ready()?;
        Ok(worker)
    }

    /// Waits for the ready line, checks its protocol version and notes its SDK.
    fn ready(&self) -> Result<()> {
        let ready = match self.responses.next_line() {
            Ok(line) => line.and_then(|l| serde_json::from_str::<Ready>(&l).ok()),
            Err(e) if e.is::<Interrupted>() => return Err(e),
            Err(_) => None,
        };
        let Some(ready) = ready else {
            bail!("{} exited before it was ready; see its output above", self.label);
        };
        // Before the protocol check, since an SDK on another protocol most
        // needs the notice that a newer release is out.
        if let Some(sdk) = &ready.sdk {
            crate::update::saw_sdk(sdk);
        }
        if ready.protocol != VERSION {
            bail!(
                "{} speaks protocol v{}, CLI speaks v{VERSION}: upgrade it",
                self.label,
                ready.protocol
            );
        }
        Ok(())
    }

    /// Sends one request and decodes its result. A missing or null result
    /// decodes as T's default. Fails if the worker sends anything but the
    /// response.
    pub fn call<T: DeserializeOwned + Default>(
        &mut self,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        self.next_id += 1;
        let id = self.next_id;
        let mut line = serde_json::to_vec(&Request { id, method, params })?;
        line.push(b'\n');
        let requests = self.requests.as_mut().expect("open until dropped");
        requests.write_all(&line).with_context(|| format!("sending {method} to {}", self.label))?;

        let line = match self.responses.next_line() {
            Ok(Some(line)) => line,
            Ok(None) => bail!("{} exited during {method}", self.label),
            Err(e) if e.is::<Interrupted>() => return Err(e),
            Err(e) => bail!("{} exited during {method}: {e}", self.label),
        };
        // Requests go one at a time, so the next line is this one's response.
        let resp = match serde_json::from_str::<Response>(&line) {
            Ok(resp) if resp.id == id => resp,
            parsed => {
                // After Ctrl-C, this can be the late reply to the call that
                // was interrupted.
                check_interrupted()?;
                let why = match parsed {
                    Ok(resp) => format!("it answers request {}, not {id}", resp.id),
                    Err(e) => e.to_string(),
                };
                bail!(
                    "{} sent an invalid response to {method} ({why}): {}",
                    self.label,
                    excerpt(&line)
                );
            }
        };
        if let Some(err) = resp.error {
            return Err(err.into());
        }
        if resp.result.is_null() {
            return Ok(T::default());
        }
        Ok(serde_json::from_value(resp.result)?)
    }
}

/// The start of a line, short enough for an error message.
fn excerpt(line: &str) -> String {
    match line.char_indices().nth(200) {
        Some((end, _)) => format!("{}...", &line[..end]),
        None => line.to_string(),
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
