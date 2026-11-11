//! Runs calls on several workers at once. Each worker gets its own thread and
//! answers one request at a time, so SDKs don't need to handle concurrency.

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::thread;

use anyhow::{anyhow, Result};

use super::interrupted::Interrupted;
use super::process::Worker;

/// Hands each job to the next free worker and runs `call` on that worker's
/// thread, returning results in job order. Jobs are made on this thread right
/// before a worker takes each one, so making a job can use values that aren't
/// Send. With one worker everything runs on this thread.
///
/// The first error from a job or `call` stops the rest and is returned once
/// in-flight calls finish. Ctrl-C returns Interrupted the same way.
pub fn each<J, R>(
    workers: &mut [Worker],
    cancel: &AtomicBool,
    jobs: impl IntoIterator<Item = Result<J>>,
    call: impl Fn(&mut Worker, J) -> Result<R> + Sync,
) -> Result<Vec<R>>
where
    J: Send,
    R: Send,
{
    if let [worker] = workers {
        let mut out = Vec::new();
        for job in jobs {
            if cancel.load(Ordering::Relaxed) {
                return Err(Interrupted.into());
            }
            out.push(call(worker, job?)?);
        }
        return Ok(out);
    }

    let failed = AtomicBool::new(false);
    let stopped = || failed.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed);
    // With no buffer, a job is only made once a worker is free to take it.
    let (job_tx, job_rx) = mpsc::sync_channel::<(usize, J)>(0);
    let job_rx = Mutex::new(job_rx);
    let (done_tx, done_rx) = mpsc::channel::<(usize, Result<R>)>();

    thread::scope(|s| {
        for worker in workers.iter_mut() {
            let (job_rx, done_tx, call, failed) = (&job_rx, done_tx.clone(), &call, &failed);
            s.spawn(move || loop {
                let next = job_rx.lock().expect("no thread panics holding it").recv();
                let Ok((i, job)) = next else {
                    return;
                };
                // Once stopped, a thread keeps taking jobs without running
                // them, so handing one over never waits on a thread that quit.
                if stopped() {
                    continue;
                }
                let res = panic::catch_unwind(AssertUnwindSafe(|| call(worker, job)))
                    .unwrap_or_else(|_| Err(anyhow!("{} panicked", worker.label())));
                if res.is_err() {
                    failed.store(true, Ordering::Relaxed);
                }
                let _ = done_tx.send((i, res));
            });
        }
        drop(done_tx);

        let mut first_err = None;
        let mut made = 0;
        for job in jobs {
            if cancel.load(Ordering::Relaxed) {
                first_err = Some(Interrupted.into());
                break;
            }
            if failed.load(Ordering::Relaxed) {
                break;
            }
            match job {
                Ok(job) => {
                    let _ = job_tx.send((made, job));
                    made += 1;
                }
                Err(e) => {
                    failed.store(true, Ordering::Relaxed);
                    first_err = Some(e);
                    break;
                }
            }
        }
        // The threads finish once the jobs run out.
        drop(job_tx);

        let mut out: Vec<Option<R>> = (0..made).map(|_| None).collect();
        for (i, res) in done_rx {
            match res {
                Ok(r) => out[i] = Some(r),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
        // Every job made ran unless Ctrl-C skipped some.
        out.into_iter()
            .map(|r| r.ok_or_else(|| Interrupted.into()))
            .collect()
    })
}
