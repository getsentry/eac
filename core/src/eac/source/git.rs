use std::path::Path;
use std::process::{Command, Stdio};

use super::detect::{env, Source, Trigger};

// TODO: Don't assume local
pub fn detect(root: &Path) -> Source {
    Source {
        trigger: Trigger::Local,
        actor: env("USER"),
        branch: git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|b| b != "HEAD"),
        sha: git(root, &["rev-parse", "HEAD"]),
        base_sha: None,
        pr_number: None,
        run_url: None,
    }
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    let value = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !value.is_empty()).then_some(value)
}
