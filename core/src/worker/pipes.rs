//! The request and response pipes, which the child gets as fds 3 and 4.

use std::io::{self, PipeReader, PipeWriter};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

/// Spawns cmd with a request pipe as its fd 3 and a response pipe as its fd 4.
/// Returns the child with eac's ends: where to write requests, and where to
/// read responses.
pub fn spawn(cmd: &mut Command) -> io::Result<(Child, PipeWriter, PipeReader)> {
    let (req_read, req_write) = io::pipe()?;
    let (resp_read, resp_write) = io::pipe()?;
    let (req_fd, resp_fd) = (req_read.as_raw_fd(), resp_write.as_raw_fd());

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
    Ok((spawned?, req_write, resp_read))
}
