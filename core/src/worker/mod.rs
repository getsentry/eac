//! Runs a process that speaks the worker protocol (an SDK worker or a plugin)
//! and calls methods on it.
//!
//! Requests go to the process on fd 3 and responses come back on fd 4, one
//! JSON object per line. stdout and stderr stay free for user code and are
//! forwarded as logs. Closing fd 3 tells the process to exit.

use std::io::{self, BufRead, BufReader, PipeWriter, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::schema::{Ready, Request, Response, VERSION};

/// Receives one line of the worker's stdout ("info") or stderr ("warn").
pub type LogFn = fn(level: &str, line: &str);

/// How often a blocked call checks whether the user interrupted.
const POLL: Duration = Duration::from_millis(100);
/// How long a closing worker gets to exit before it is killed.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Returned when the user interrupts eac mid-call.
#[derive(Debug)]
pub struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrupted")
    }
}

impl std::error::Error for Interrupted {}

pub struct Worker {
    /// e.g. "python worker" or "sentry plugin", for messages.
    label: String,
    capabilities: Vec<String>,
    child: Child,
    /// None once closed.
    requests: Option<PipeWriter>,
    /// Raw lines from fd 4; disconnects when the worker closes it.
    responses: Receiver<io::Result<String>>,
    next_id: u64,
    /// The stdout/stderr forwarders, joined on close so no line is lost.
    logs: Vec<JoinHandle<()>>,
}

impl Worker {
    /// Starts cmd in dir and waits for its ready line.
    pub fn spawn(
        label: &str,
        mut cmd: Command,
        dir: &Path,
        on_log: LogFn,
        cancel: &AtomicBool,
    ) -> Result<Worker> {
        let program = cmd.get_program().to_string_lossy().into_owned();
        let (req_read, req_write) = io::pipe()?;
        let (resp_read, resp_write) = io::pipe()?;
        let (req_fd, resp_fd) = (req_read.as_raw_fd(), resp_write.as_raw_fd());

        cmd.current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: only async-signal-safe libc calls run between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                // Copy both ends clear of 3 and 4 first so neither dup2
                // clobbers the other, then place them. dup2 clears
                // close-on-exec, so only fds 3 and 4 survive the exec.
                let high_req = libc::fcntl(req_fd, libc::F_DUPFD_CLOEXEC, 10);
                let high_resp = libc::fcntl(resp_fd, libc::F_DUPFD_CLOEXEC, 10);
                if high_req < 0
                    || high_resp < 0
                    || libc::dup2(high_req, 3) < 0
                    || libc::dup2(high_resp, 4) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let spawned = cmd.spawn();
        // The child has its own copies of these ends.
        drop(req_read);
        drop(resp_write);
        let mut child = spawned.with_context(|| format!("starting {label} ({program})"))?;

        let logs = vec![
            forward(
                child.stdout.take().expect("stdout is piped"),
                "info",
                on_log,
            ),
            forward(
                child.stderr.take().expect("stderr is piped"),
                "warn",
                on_log,
            ),
        ];
        let (tx, responses) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(resp_read);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => return,
                    Ok(_) if tx.send(Ok(line)).is_ok() => {}
                    Ok(_) => return,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
        });

        // From here on, an early return closes the worker via Drop.
        let mut worker = Worker {
            label: label.to_string(),
            capabilities: vec![],
            child,
            requests: Some(req_write),
            responses,
            next_id: 0,
            logs,
        };
        let ready = match worker.next_line(cancel) {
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
        worker.capabilities = ready.capabilities;
        Ok(worker)
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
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
            let line = match self.next_line(cancel) {
                Ok(Some(line)) => line,
                Ok(None) => bail!("{} exited during {method}", self.label),
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => bail!("{} exited during {method}: {e}", self.label),
            };
            // Anything else is a stale reply to a call we stopped waiting on.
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

    /// Waits for the next response line. None means the worker closed fd 4.
    fn next_line(&self, cancel: &AtomicBool) -> Result<Option<String>> {
        loop {
            match self.responses.recv_timeout(POLL) {
                Ok(Ok(line)) => return Ok(Some(line)),
                Ok(Err(e)) => return Err(e.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                    return Err(Interrupted.into())
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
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

/// Passes each line read from stream to on_log until it closes.
fn forward(
    stream: impl Read + Send + 'static,
    level: &'static str,
    on_log: LogFn,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&buf);
            on_log(level, line.trim_end_matches(&['\n', '\r'][..]));
            buf.clear();
        }
    })
}
