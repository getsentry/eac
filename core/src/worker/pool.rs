//! Runs calls on several workers at once. Each worker gets its own thread and
//! answers one request at a time, so SDKs don't need to handle concurrency.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;

use anyhow::Result;

use super::{interrupted, Interrupted, Worker};

/// Runs `call` on each job, on the thread of the next free worker, and
/// returns the results in job order. The first error, or Ctrl-C, stops the
/// jobs that haven't started, and is returned once the running ones finish.
pub fn each<J: Send, R: Send>(
    workers: &mut [Worker],
    jobs: Vec<J>,
    call: impl Fn(&mut Worker, J) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let total = jobs.len();
    let jobs = Mutex::new(jobs.into_iter().enumerate());
    let done = Mutex::new(Vec::new());
    let failed = AtomicBool::new(false);
    thread::scope(|s| {
        for worker in workers {
            let (jobs, done, failed, call) = (&jobs, &done, &failed, &call);
            s.spawn(move || loop {
                // A separate statement, so the lock is released before the call.
                let next = jobs.lock().expect("no thread panics holding it").next();
                let Some((i, job)) = next else { return };
                if failed.load(Ordering::Relaxed) || interrupted() {
                    return;
                }
                let res = call(worker, job);
                failed.fetch_or(res.is_err(), Ordering::Relaxed);
                done.lock().expect("no thread panics holding it").push((i, res));
            });
        }
    });
    let mut done = done.into_inner().expect("no thread panics holding it");
    done.sort_by_key(|(i, _)| *i);
    let out = done.into_iter().map(|(_, res)| res).collect::<Result<Vec<R>>>()?;
    // Every job ran unless Ctrl-C stopped some.
    if out.len() < total {
        return Err(Interrupted.into());
    }
    Ok(out)
}
