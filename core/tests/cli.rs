//! Runs the eac binary against tests/fixtures/project, whose stand-in worker
//! logs every call it gets.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use std::{ptr, thread};

use serde_json::{json, Value};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/project");

/// The fixture's eac.yml. The chat dataset is in evals/dataset.yml.
fn base() -> String {
    String::from("runtimes:\n  python:\n    command: [python3]\n")
}

/// A second dataset that behaves like chat under another name.
const MORE: &str = "from evals.chat_eval import *  # noqa: F403\n";
const MORE_DATASET: &str = "name: more\nruntime: python\noffline:\n  runner: ./more_eval.py:Runner\n  cases: ./more_eval.py:CASES\n";

struct Project {
    dir: tempfile::TempDir,
}

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Ran {
    fn code(&self, want: i32) -> &Ran {
        assert_eq!(self.code, want, "stdout:\n{}\nstderr:\n{}", self.stdout, self.stderr);
        self
    }

    fn says(&self, text: &str) -> &Ran {
        assert!(self.stderr.contains(text), "{text:?} not in stderr:\n{}", self.stderr);
        self
    }
}

impl Project {
    fn new(eac_yml: &str) -> Project {
        let dir = tempfile::tempdir().unwrap();
        copy_dir(Path::new(FIXTURE), dir.path());
        fs::write(dir.path().join("eac.yml"), eac_yml).unwrap();
        Project { dir }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Replaces from with to in a project file, which must have from once.
    fn edit(&self, rel: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.path(rel)).unwrap();
        assert_eq!(text.matches(from).count(), 1, "{from:?} in {rel}");
        self.write(rel, &text.replacen(from, to, 1));
    }

    fn eac(&self, args: &[&str]) -> Ran {
        self.eac_in(".", args)
    }

    fn eac_in(&self, dir: &str, args: &[&str]) -> Ran {
        self.eac_with(dir, &[], args)
    }

    /// Runs eac in dir with env set on top of the tests' environment.
    fn eac_with(&self, dir: &str, env: &[(&str, &str)], args: &[&str]) -> Ran {
        let out = self.command(dir, env, args).output().unwrap();
        Ran {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    /// Runs eac as someone at a terminal would, typing the next of `answers`
    /// each time it asks a yes or no question. What eac shows on the terminal
    /// comes back as stderr.
    fn eac_on_terminal(&self, env: &[(&str, &str)], args: &[&str], answers: &[&str]) -> Ran {
        let (mut terminal, tty) = pty();
        let mut child = self
            .command(".", env, args)
            .stdin(tty.try_clone().unwrap())
            .stderr(tty.try_clone().unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Reads as eac writes, so it never blocks on a full terminal. Holding
        // tty open until eac exits keeps its last output from being dropped.
        let mut shown = Vec::new();
        let mut chunk = [0; 4096];
        let mut answered = 0;
        loop {
            let exited = child.try_wait().unwrap().is_some();
            match terminal.read(&mut chunk) {
                Ok(n) if n > 0 => shown.extend_from_slice(&chunk[..n]),
                _ if exited => break,
                _ => thread::sleep(Duration::from_millis(10)),
            }
            let asked = String::from_utf8_lossy(&shown).matches("[Y/n] ").count();
            if asked > answers.len() {
                child.kill().unwrap();
                panic!("eac asked more than {answers:?}:\n{}", String::from_utf8_lossy(&shown));
            }
            for answer in &answers[answered..asked] {
                terminal.write_all(format!("{answer}\n").as_bytes()).unwrap();
            }
            answered = asked;
        }
        drop(tty);
        let mut stdout = String::new();
        child.stdout.take().unwrap().read_to_string(&mut stdout).unwrap();
        Ran {
            code: child.wait().unwrap().code().unwrap_or(-1),
            stdout,
            stderr: String::from_utf8_lossy(&shown).replace("\r\n", "\n"),
        }
    }

    fn command(&self, dir: &str, env: &[(&str, &str)], args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_eac"));
        command
            .args(args)
            .current_dir(self.path(dir))
            .env("NO_COLOR", "1")
            // Tests edit Python files between commands, often within a second
            // and keeping their size, which a cached .pyc can't tell apart.
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("EAC_PYTHON")
            .env_remove("PYTHONPATH")
            .env_remove("GITHUB_ACTIONS")
            .env_remove("CI")
            .env_remove("TOKEN_A")
            .env_remove("TOKEN_B")
            .env_remove("TOKEN_C")
            .env_remove("TOKEN_REFUSED")
            .envs(env.iter().copied());
        command
    }

    fn lines(&self, file: &str) -> Vec<Value> {
        let Ok(raw) = fs::read_to_string(self.path(file)) else {
            return vec![];
        };
        raw.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// The worker's log entries for event.
    fn events(&self, event: &str) -> Vec<Value> {
        self.lines("worker-log.jsonl").into_iter().filter(|e| e["event"] == event).collect()
    }

    fn runs(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.path(".eac/runs")) else {
            return vec![];
        };
        let mut runs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        runs.sort();
        runs
    }

    fn latest(&self) -> PathBuf {
        self.runs().pop().expect("a run")
    }

    fn json(&self, path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "__pycache__" {
                copy_dir(&entry.path(), &target);
            }
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A pseudo-terminal: the test reads and types on the first file, and eac
/// gets the second as its terminal. Reading the first never blocks.
fn pty() -> (File, File) {
    let (mut terminal, mut tty) = (0, 0);
    let opened = unsafe {
        libc::openpty(&mut terminal, &mut tty, ptr::null_mut(), ptr::null_mut(), ptr::null_mut())
    };
    assert_eq!(opened, 0, "openpty: {}", std::io::Error::last_os_error());
    let (terminal, tty) = unsafe { (File::from_raw_fd(terminal), File::from_raw_fd(tty)) };
    let flags = unsafe { libc::fcntl(terminal.as_raw_fd(), libc::F_GETFL) };
    assert_ne!(
        unsafe { libc::fcntl(terminal.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) },
        -1
    );
    (terminal, tty)
}

/// Snapshots the section eac printed under heading, up to the next one,
/// with timings and the run id, which change every run, left out.
fn assert_section_snapshot(name: &str, ran: &Ran, heading: &str) {
    let lines: Vec<&str> = ran.stderr.lines().skip_while(|l| *l != heading).collect();
    assert!(!lines.is_empty(), "no {heading} in stderr:\n{}", ran.stderr);
    let next = lines[1..].iter().position(|l| !l.is_empty() && !l.starts_with(' '));
    let section = lines[..next.map_or(lines.len(), |i| i + 1)].join("\n");
    insta::with_settings!({
        filters => vec![(r"\b\d+\.\d\ds\b", "0.00s"), (r"run \S+", "run [id]")],
    }, {
        insta::assert_snapshot!(name, section.trim_end());
    });
}

fn names<'a>(values: &'a [Value], key: &str) -> Vec<&'a str> {
    values.iter().map(|v| v[key].as_str().unwrap()).collect()
}

fn case_names(results: &Value) -> Vec<&str> {
    names(results["cases"].as_array().unwrap(), "name")
}

#[test]
fn run_writes_results_and_fails_on_a_failed_judge() {
    let p = Project::new(&base());
    let ran = p.eac(&["offline", "run", "chat"]);
    ran.code(1).says("chat/wrong › matches: replied 'nope'");
    // The run id is printed even though a judge failed, so a script can find
    // the results.
    let id = p.latest().file_name().unwrap().to_str().unwrap().to_string();
    assert_eq!(ran.stdout.trim(), id);

    let results = p.json(&p.latest().join("results/chat.json"));
    // Disabled cases stay out of a bare run.
    assert_eq!(case_names(&results), ["greets", "wrong"]);
    let greets = &results["cases"][0];
    assert_eq!(greets["scores"][0]["conclusion"], "passed");
    assert_eq!(results["cases"][1]["scores"][0]["conclusion"], "failed");
    // From the ATIF document.
    assert_eq!(greets["llm_metrics"]["total_tokens"], 99.0);
    assert_eq!(greets["expected_output"], json!({"reply": "hello"}));
    assert_eq!(greets["attributes"], json!({"turns": 1, "splits": ["smoke"]}));
    // From the ATIF document too.
    assert_eq!(greets["conversation_id"], "conv-greets");
    assert_eq!(results["run_id"], id);
    assert_eq!(
        results["args"],
        json!({
            "mode": "offline",
            "runner_args": {},
            "judges": [],
            "judge_args": {},
            "comparison": null,
            "arm": null,
        })
    );
    assert_eq!(results["metadata"], json!({"team": "chat", "tier": 1}));
    assert_eq!(results["schema_version"], 1);
    assert_eq!(results["source"]["trigger"], "local");
    assert!(results.get("summary").is_none(), "totals come from the cases");

    // The worker got the dataset's code references from its dataset.yml,
    // made relative to the project root, where it runs.
    let discovered = &p.events("discover")[0]["dataset"];
    assert_eq!(
        *discovered,
        json!({"name": "chat", "mode": "offline", "runner": "./evals/chat_eval.py:Runner", "cases": "./evals/chat_eval.py:CASES"})
    );
    let judged = p.events("judge");
    assert_eq!(judged[1]["fixture_results"], json!(["project", "scratch"]));
    // The uncached fixture is torn down with the run and the cached one stays.
    assert_eq!(names(&p.events("fixture_teardown"), "name"), ["scratch"]);
    let cache = p.json(&p.path(".eac/fixture-cache.json"));
    assert!(cache["fixtures"]["python:project-1"].is_object());
    assert!(cache["fixtures"].get("python:scratch-1").is_none());
}

#[test]
fn phases_run_separately() {
    let p = Project::new(&base());
    let setup = p.eac(&["offline", "setup", "chat", "--case", "wrong"]);
    setup.code(0);
    let id = setup.stdout.trim().to_string();
    p.eac(&["offline", "execute", "--run", &id]).code(0);
    let judged = p.eac(&["offline", "judge"]);
    judged.code(1);
    assert_eq!(judged.stdout.trim(), id, "judge prints the id of the run it judged");
    assert!(p.events("fixture_teardown").is_empty());
}

#[test]
fn judging_an_unreadable_output_says_why() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--case", "greets"]).code(0);
    let output = p.latest().join("outputs/chat/greets.json");

    fs::write(&output, "{").unwrap();
    p.eac(&["offline", "judge"]).code(2).says("greets.json: EOF while parsing");

    fs::remove_file(&output).unwrap();
    p.eac(&["offline", "judge"])
        .code(2)
        .says("run 'eac offline execute'")
        .says("greets.json: No such file");
}

#[test]
fn judging_again_can_change_the_judge_args() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--case", "greets"]).code(0);
    let strict = json!({"matches": {"strict": true}});
    p.eac(&["offline", "judge", "--judge-args", &strict.to_string()]).code(0);
    // The SDK checks them, and the run records them for its results and the
    // next re-judge.
    assert_eq!(p.events("validate").last().unwrap()["judge_args"], strict);
    let judge_args =
        |p: &Project| p.json(&p.latest().join("results/chat.json"))["args"]["judge_args"].clone();
    assert_eq!(judge_args(&p), strict);
    p.eac(&["offline", "judge"]).code(0);
    assert_eq!(judge_args(&p), strict);

    p.eac(&["offline", "judge", "--judge-args", r#"{"politeness": {}}"#])
        .code(2)
        .says("--judge-args names politeness");
}

#[test]
fn each_phase_says_where_it_saved_its_output() {
    let p = Project::new(&base());
    let setup = p.eac(&["offline", "setup", "chat", "--case", "wrong"]);
    let id = setup.stdout.trim().to_string();
    setup.says(&format!("saved .eac/runs/{id}/fixtures.json"));
    p.eac(&["offline", "execute", "--run", &id]).says(&format!("saved .eac/runs/{id}/outputs"));
    p.eac(&["offline", "judge", "--run", &id])
        .says(&format!("saved .eac/runs/{id}/results/chat.json"));

    let online = p.eac(&["online", "run", "chat", "--judge", "nonempty"]);
    let id = online.stdout.trim().to_string();
    online
        .says(&format!("saved .eac/runs/{id}/outputs"))
        .says(&format!("saved .eac/runs/{id}/results/chat.json"));
}

#[test]
fn cached_fixtures_are_reused_until_pruned() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--split", "smoke"]).code(0);
    p.eac(&["offline", "run", "chat", "--split", "smoke"])
        .code(0)
        .says("project (project-) cached");
    assert_eq!(p.events("fixture_setup").len(), 1);

    // A case still uses it, so only --all tears it down.
    p.eac(&["offline", "prune", "chat"]).code(0).says("tore down 0 unused cached fixtures");
    assert!(p.events("fixture_teardown").is_empty());
    p.eac(&["offline", "prune", "chat", "--all"]).code(0).says("tore down 1 cached fixture");
    assert_eq!(names(&p.events("fixture_teardown"), "name"), ["project"]);
    assert_eq!(p.json(&p.path(".eac/fixture-cache.json"))["fixtures"], json!({}));
}

#[test]
fn prune_tears_down_cached_fixtures_no_case_uses() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--split", "smoke"]).code(0);

    // Changing the project fixture's key leaves the cached one unused.
    let dataset = p.path("evals/chat_eval.py");
    let source = fs::read_to_string(&dataset).unwrap();
    fs::write(&dataset, source.replace("project-1", "project-2")).unwrap();

    p.eac(&["offline", "prune", "chat"]).code(0).says("tore down 1 unused cached fixture");
    // It's torn down as cached, with the key it was set up with, so the fixture
    // can remove that key from its own cache.
    let torn = p.events("fixture_teardown");
    assert_eq!(names(&torn, "name"), ["project"]);
    assert_eq!((&torn[0]["key"], &torn[0]["cache"]), (&json!("project-1"), &json!(true)));
    assert_eq!(p.json(&p.path(".eac/fixture-cache.json"))["fixtures"], json!({}));
}

#[test]
fn selection_checks_case_and_dataset_names() {
    let p = Project::new(&base());
    let listed = p.eac(&["list", "--split", "smoke"]);
    listed.code(0).says("chat/greets  [smoke]").says("chat/slow  [smoke]  (disabled)");
    assert!(!listed.stderr.contains("chat/wrong"));

    p.eac(&["offline", "run", "chat", "--case", "smoke"])
        .code(2)
        .says("unknown case smoke; available: greets, slow, wrong");
    p.eac(&["offline", "run", "nope"])
        .code(2)
        .says("unknown offline dataset \"nope\"; try one of: chat");
}

#[test]
fn concurrency_runs_cases_at_once_on_workers_of_their_own() {
    let p = Project::new(&base());
    p.edit("evals/dataset.yml", "  comparisons:", "  concurrency: 4\n  comparisons:");
    p.write("rendezvous", "2");
    let ran = p.eac(&["offline", "run", "chat"]);
    ran.code(1).says("starting python worker 2");
    assert!(!ran.stderr.contains("python worker 3"), "no more workers than cases");
    // Both cases ran at once, then were judged at once, each on its own worker.
    for event in ["run", "judge"] {
        let calls = p.events(event);
        assert_eq!(calls.len(), 2, "{event}");
        assert!(calls.iter().all(|c| c["together"] == true), "{event}: {calls:?}");
        assert_ne!(calls[0]["pid"], calls[1]["pid"], "{event}");
    }
    // Results keep the cases' order.
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(case_names(&results), ["greets", "wrong"]);
    assert_eq!(results["cases"][0]["scores"][0]["conclusion"], "passed");
    assert_eq!(results["cases"][1]["scores"][0]["conclusion"], "failed");

    // --concurrency overrides dataset.yml.
    fs::remove_file(p.path("rendezvous")).unwrap();
    fs::remove_file(p.path("worker-log.jsonl")).unwrap();
    p.eac(&["offline", "run", "chat", "--concurrency", "1"]).code(1);
    let discovered = &p.events("discover")[0];
    for call in p.events("run").iter().chain(&p.events("judge")) {
        assert_eq!(call["pid"], discovered["pid"], "one worker for everything");
    }
    p.eac(&["offline", "run", "chat", "--concurrency", "0"]).code(2).says("at least 1");
}

#[test]
fn online_cases_are_judged_at_once_with_concurrency() {
    let p = Project::new(&base());
    p.write("rendezvous", "2");
    let args = ["online", "run", "chat", "--judge", "nonempty", "--concurrency", "2"];
    p.eac(&args).code(0).says("chat/run_0 judged").says("chat/run_1 judged");
    let calls = p.events("online_judge");
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c["together"] == true), "{calls:?}");
    assert_ne!(calls[0]["pid"], calls[1]["pid"]);
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(case_names(&results), ["run_0", "run_1"]);
}

#[test]
fn invalid_args_fail_before_anything_is_set_up() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--args", r#"{"temperature": 1}"#])
        .code(2)
        .says("validating dataset chat: ValueError: unknown args: temperature");
    assert!(p.runs().is_empty());
    assert!(p.events("fixture_setup").is_empty());
}

#[test]
fn args_and_metadata_reach_the_runner_and_results() {
    let p = Project::new(&base());
    let args = ["--args", r#"{"model": "big"}"#, "--meta", "team=evals"];
    p.eac(&[&["offline", "run", "chat", "--split", "smoke"][..], &args].concat()).code(0);

    assert!(p.events("run").iter().all(|e| e["args"] == json!({"model": "big"})));
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(results["args"]["runner_args"], json!({"model": "big"}));
    // --meta goes over the dataset.yml's metadata.
    assert_eq!(results["metadata"], json!({"team": "evals", "tier": 1}));
}

#[test]
fn scores_without_a_conclusion_dont_fail_the_run() {
    let p = Project::new(&base());
    p.edit(
        "evals/chat_eval.py",
        "\"conclusion\": \"passed\" if ok else \"failed\",",
        "\"conclusion\": None,",
    );
    p.eac(&["offline", "run", "chat"]).code(0).says("2 cases");

    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(results["cases"][0]["scores"][0]["conclusion"], Value::Null);
    assert_eq!(results["cases"][1]["scores"][0]["conclusion"], Value::Null);
}

#[test]
fn metrics_are_recorded_but_dont_count_without_a_conclusion() {
    let p = Project::new(&base());
    p.write("metric-judge", "");
    // greets passes with a 0 in its metric.
    p.eac(&["offline", "run", "chat", "--case", "greets"]).code(0);

    let greets = &p.json(&p.latest().join("results/chat.json"))["cases"][0];
    assert_eq!(greets["scores"][0]["type"], "standard");
    assert_eq!(greets["scores"][0]["conclusion"], "passed");
    assert_eq!(
        greets["scores"][1],
        json!({
            "name": "reply",
            "type": "metric",
            "score": null,
            "conclusion": null,
            "items": [{"name": "thanked", "count": 0.0}, {"name": "characters", "count": 5.0}],
        })
    );
}

#[test]
fn a_metric_that_concludes_failed_fails_the_run() {
    let p = Project::new(&base());
    p.write("metric-judge", "");
    p.write("failing-metric", "");
    // greets' own judge passes it, but its metric's judge fails it.
    p.eac(&["offline", "run", "chat", "--case", "greets"])
        .code(1)
        .says("chat/greets › reply: didn't say thanks");

    let greets = &p.json(&p.latest().join("results/chat.json"))["cases"][0];
    assert_eq!(greets["scores"][0]["conclusion"], "passed");
    assert_eq!(greets["scores"][1]["conclusion"], "failed");
}

#[test]
fn online_runs_report_each_metric_items_mean() {
    let p = Project::new(&base());
    p.write("metric-judge", "");
    // run_0 replied "thanks!" and run_1 nothing.
    let ran = p.eac(&["online", "run", "chat", "--judge", "nonempty"]);
    ran.code(0);
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(results["cases"][0]["scores"][1]["items"][0]["count"], 1.0);
}

// The results_table tests snapshot what eac prints, in tests/snapshots/.
// `make cli-format-update` rewrites them after a change to the output.

#[test]
fn results_table_offline() {
    let p = Project::new(&base());
    p.write("metric-judge", "");
    let ran = p.eac(&["offline", "run", "chat"]);
    ran.code(1);
    assert_section_snapshot("offline_run", &ran, "RESULTS");
}

#[test]
fn results_table_online() {
    let p = Project::new(&base());
    p.write("metric-judge", "");
    let ran = p.eac(&["online", "run", "chat", "--judge", "nonempty"]);
    ran.code(0);
    assert_section_snapshot("online_run", &ran, "RESULTS");
}

#[test]
fn a_judge_that_raises_concludes_error_and_fails_the_run() {
    let p = Project::new(&base());
    p.write("broken-judge", "");
    p.eac(&["offline", "run", "chat", "--case", "greets"])
        .code(1)
        .says("chat/greets › flaky: TimeoutError: the LLM timed out");
    let greets = &p.json(&p.latest().join("results/chat.json"))["cases"][0];
    assert_eq!(greets["scores"][0]["score"], 1.0);
    assert_eq!(greets["scores"][1]["conclusion"], "error");
    assert_eq!(greets["scores"][1]["explanation"], "TimeoutError: the LLM timed out");
}

#[test]
fn a_worker_that_breaks_the_protocol_fails_instead_of_hanging() {
    let p = Project::new(&base());
    p.write("bad-response", r#"{"id": "1", "result": {}}"#);
    p.eac(&["list"])
        .code(2)
        .says(r#"python worker sent an invalid response to discover (invalid type: string "1""#);
    p.write("bad-response", r#"{"id": 7, "result": {}}"#);
    p.eac(&["list"]).code(2).says("(it answers request 7, not 1)");
}

#[test]
fn a_pull_request_run_records_its_source_from_github_actions() {
    let p = Project::new(&base());
    p.write(
        "event.json",
        r#"{"pull_request": {"head": {"sha": "head"}, "base": {"sha": "base"}, "user": {"login": "author"}}}"#,
    );
    let event = p.path("event.json");
    let env = [
        ("GITHUB_ACTIONS", "true"),
        ("GITHUB_EVENT_NAME", "pull_request"),
        ("GITHUB_EVENT_PATH", event.to_str().unwrap()),
        ("GITHUB_REF", "refs/pull/7/merge"),
        ("GITHUB_SHA", "merge"),
        ("GITHUB_HEAD_REF", "feature"),
        ("GITHUB_ACTOR", "actor"),
        ("GITHUB_SERVER_URL", "https://github.com"),
        ("GITHUB_REPOSITORY", "getsentry/eac"),
        ("GITHUB_RUN_ID", "42"),
    ];
    p.eac_with(".", &env, &["offline", "run", "chat", "--case", "greets"]).code(0);

    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(
        results["source"],
        json!({
            "trigger": "pull_request",
            "actor": "actor",
            "sha": "head",
            "base_sha": "base",
            "branch": "feature",
            "pr_number": 7,
            "pr_url": "https://github.com/getsentry/eac/pull/7",
            "pr_author": "author",
            "commit_url": "https://github.com/getsentry/eac/commit/head",
            "run_url": "https://github.com/getsentry/eac/actions/runs/42",
        })
    );
    // It isn't repeated in metadata.
    let meta = results["metadata"].as_object().unwrap();
    for key in ["sha", "branch_name", "pr_number", "pr_url", "ci_run_url"] {
        assert!(!meta.contains_key(key), "{key} in metadata");
    }
}

#[test]
fn the_runners_atif_is_saved_for_judging_again() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "chat", "--case", "greets"]).code(0);

    // eac saved it with the output, as it was, with its own fields, and the
    // judges got it.
    let run = p.latest();
    let saved = p.json(&run.join("outputs/chat/greets.json"));
    let atif = saved["atif"].clone();
    assert_eq!(atif["custom"], "kept");
    assert_eq!(atif["trajectories"][0]["session_id"], saved["conversation_id"]);
    assert_eq!(p.events("judge")[0]["atif"], atif);
    // The LLM usage it records is the case's.
    let metrics = |p: &Project| {
        let results = p.json(&run.join("results/chat.json"));
        let m = &results["cases"][0]["llm_metrics"];
        (
            m["total_tokens"].clone(),
            m["cost_usd"].clone(),
            m["llm_calls"].clone(),
            m["tool_calls"].clone(),
            m["llm_duration_seconds"].clone(),
        )
    };
    let expected = (json!(99.0), json!(0.5), json!(1), json!(1), json!(2.0));
    assert_eq!(metrics(&p), expected);

    // Judging again reads the saved one, without running the case.
    p.eac(&["offline", "judge"]).code(0);
    assert_eq!(p.events("run").len(), 1);
    assert_eq!(p.events("judge")[1]["atif"], atif);
    assert_eq!(metrics(&p), expected);
}

#[test]
fn a_case_without_a_valid_atif_errors_without_being_judged() {
    let p = Project::new(&base());
    p.write("no-atif", "");
    p.eac(&["offline", "run", "chat", "--case", "greets"])
        .code(1)
        .says("LookupError: no ATIF of conv-greets")
        .says("1 case  1 errored");
    assert!(p.events("judge").is_empty());

    fs::remove_file(p.path("no-atif")).unwrap();
    p.write("bad-atif", "");
    p.eac(&["offline", "run", "chat", "--case", "greets"]).code(1).says(
        "the ATIF document isn't valid: trajectories[0].steps[0].start_time: 'yesterday' is not valid date-time",
    );
    assert!(p.events("judge").is_empty());
    // The output is kept to look at.
    let saved = p.json(&p.latest().join("outputs/chat/greets.json"));
    assert_eq!(saved["output"]["reply"], "hello");
    assert!(saved.get("atif").is_none());
}

#[test]
fn a_fixture_can_come_from_its_own_cache() {
    let p = Project::new(&base());
    p.write("shared-fixtures.json", r#"{"project-1": {"id": "shared"}}"#);
    p.eac(&["offline", "run", "chat", "--split", "smoke"])
        .code(0)
        .says("project came from its own cache");
    assert!(p.events("fixture_setup").is_empty());
    let cache = p.json(&p.path(".eac/fixture-cache.json"));
    assert_eq!(cache["fixtures"]["python:project-1"]["fixture_results"], json!({"id": "shared"}));

    // It's in the local fixture cache now, so the next run doesn't ask for it.
    p.eac(&["offline", "run", "chat", "--split", "smoke"])
        .code(0)
        .says("project (project-) cached");
    assert_eq!(p.events("fixture_load").len(), 1);
}

#[test]
fn compare_runs_each_arm_with_its_args() {
    let p = Project::new(&base());
    p.eac(&["offline", "compare", "chat", "models", "--split", "smoke"])
        .code(0)
        .says("COMPARE CHAT.MODELS");

    let runs = p.runs();
    assert_eq!(runs.len(), 2);
    let manifests: Vec<Value> = runs.iter().map(|r| p.json(&r.join("manifest.json"))).collect();
    assert_eq!(manifests[0]["comparison"]["arm"], "small");
    assert_eq!(manifests[1]["comparison"], json!({"comparison": "models", "arm": "big"}));
    assert_eq!(manifests[1]["dataset"]["args"], json!({"model": "big"}));
    let args = &p.json(&runs[1].join("results/chat.json"))["args"];
    assert_eq!(args["comparison"], "models");
    assert_eq!(args["arm"], "big");
    assert_eq!(args["runner_args"], json!({"model": "big"}));
    // The cached fixture was set up once and shared by both arms.
    assert_eq!(p.events("fixture_setup").len(), 1);
    // The comparison names no judges, so each case keeps its own.
    assert!(p.events("judge").iter().all(|e| e["judges"] == json!([])));

    p.eac(&["offline", "compare", "chat", "nope"])
        .code(2)
        .says("dataset chat has no comparison named \"nope\"; available: models, strict");
}

#[test]
fn a_comparisons_judges_score_every_case() {
    let p = Project::new(&base());
    p.eac(&["offline", "compare", "chat", "strict", "--split", "smoke"]).code(0);
    assert!(p.events("judge").iter().all(|e| e["judges"] == json!(["matches"])));
    assert!(p.events("validate").iter().all(|e| e["judges"] == json!(["matches"])));
    let manifest = p.json(&p.latest().join("manifest.json"));
    assert_eq!(manifest["dataset"]["judges"], json!(["matches"]));

    let p = Project::new(&base());
    p.edit("evals/dataset.yml", "judges: [matches]", "judges: [exact]");
    p.eac(&["offline", "compare", "chat", "strict"]).code(2).says(
        "chat.strict judges with exact, which no case it compares uses; their judges: matches",
    );
}

#[test]
fn judge_args_must_name_a_judge_in_the_run() {
    let p = Project::new(&base());
    let args = [
        "online",
        "run",
        "chat",
        "--judge",
        "polite",
        "--judge-args",
        r#"{"politeness": {"strict": true}}"#,
    ];
    p.eac(&args).code(2).says("--judge-args names politeness").says("its judges: polite");
}

#[test]
fn online_run_fetches_the_window_with_judge_args() {
    let p = Project::new(&base());
    let args = [
        "online",
        "run",
        "chat",
        "--judge",
        "nonempty",
        "--judge",
        "polite",
        "--judge-args",
        r#"{"polite": {"strict": true}}"#,
        "--since",
        "2h",
        "--window-end",
        "2026-10-31T12:00:00Z",
        "--limit",
        "5",
    ];
    p.eac(&args).code(0).says("polite").says("0.5");

    // The online section's code, with its judges by their dataset.yml names.
    let discovered = &p.events("discover")[0]["dataset"];
    assert_eq!(discovered["mode"], "online");
    assert_eq!(discovered["runner"], "./evals/chat_eval.py:Prod");
    assert_eq!(names(discovered["judges"].as_array().unwrap(), "name"), ["nonempty", "polite"]);
    let fetched = &p.events("collect")[0];
    assert_eq!(fetched["since"], "2026-10-31T10:00:00Z");
    assert_eq!(fetched["until"], "2026-10-31T12:00:00Z");
    assert_eq!(fetched["limit"], 5);
    assert_eq!(fetched["sample_rate"], 1.0);
    assert_eq!(fetched["args"], json!({}));
    assert!(p
        .events("online_judge")
        .iter()
        .all(|e| e["judge_args"] == json!({"polite": {"strict": true}})));

    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(case_names(&results), ["run_0", "run_1"]);
    assert_eq!(
        results["args"],
        json!({
            "mode": "online",
            "runner_args": {},
            "judges": ["nonempty", "polite"],
            "judge_args": {"polite": {"strict": true}},
            "window": {
                "since": "2026-10-31T10:00:00Z",
                "until": "2026-10-31T12:00:00Z",
                "limit": 5,
                "sample_rate": 1.0,
            },
        })
    );
    // Each collected run's ATIF document reached the judges and gave its usage.
    let judged = p.events("online_judge");
    let conversations: Vec<_> =
        judged.iter().map(|e| e["atif"]["trajectories"][0]["session_id"].clone()).collect();
    assert_eq!(conversations, [json!("conv-0"), json!("conv-1")]);
    assert_eq!(results["cases"][1]["llm_metrics"]["total_tokens"], 99.0);

    p.eac(&["online", "run", "chat", "--judge", "rude"]).code(2).says("has no online judge rude");
}

#[test]
fn online_runs_ask_for_a_sample_and_record_its_rate() {
    let p = Project::new(&base());
    let executed = p.eac(&["online", "execute", "chat", "--sample-rate", "0.25"]);
    executed.code(0).says("sample rate 0.25");
    assert_eq!(p.events("collect")[0]["sample_rate"], 0.25);

    let id = executed.stdout.trim().to_string();
    p.eac(&["online", "judge", "--run", &id, "--judge", "nonempty"]).code(0);
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(results["args"]["window"]["sample_rate"], 0.25);

    for bad in ["0", "1.5", "-1", "half"] {
        p.eac(&["online", "run", "chat", "--judge", "nonempty", "--sample-rate", bad])
            .code(2)
            .says("expected a fraction more than 0 and at most 1");
    }
    assert_eq!(p.events("collect").len(), 1);
}

#[test]
fn online_runs_can_execute_then_judge() {
    let p = Project::new(&base());
    let executed = p.eac(&["online", "execute", "chat", "--limit", "5"]);
    executed.code(0);
    let id = executed.stdout.trim().to_string();
    assert_eq!(p.events("collect").len(), 1);
    assert!(p.events("online_judge").is_empty());

    p.eac(&["online", "judge", "--run", &id]).code(2).says("--judge is required, since run");
    let judged = p.eac(&["online", "judge", "--run", &id, "--judge", "nonempty"]);
    judged.code(0).says("nonempty");
    assert_eq!(judged.stdout.trim(), id);
    let manifest = p.json(&p.path(&format!(".eac/runs/{id}/manifest.json")));
    assert_eq!(manifest["dataset"]["judges"], json!(["nonempty"]));

    // A re-judge uses the run's last judges, without fetching again.
    p.eac(&["online", "judge", "--run", &id]).code(0);
    let calls = p.events("online_judge");
    assert_eq!(calls.len(), 4);
    assert!(calls.iter().all(|c| c["judges"] == json!(["nonempty"])));
    assert_eq!(p.events("collect").len(), 1);

    // Each mode's commands only work on its runs.
    p.eac(&["offline", "judge", "--run", &id])
        .code(2)
        .says("is an online run, and 'eac offline judge' only works on offline runs");
    p.eac(&["offline", "execute", "--run", &id])
        .code(2)
        .says("'eac offline execute' only works on offline runs");
}

#[test]
fn runs_name_their_dataset() {
    let p = Project::new(&base());
    p.write("more/more_eval.py", MORE);
    p.write("more/dataset.yml", MORE_DATASET);

    p.eac(&["list"]).code(0).says("chat/greets").says("more/greets").says("evals/dataset.yml");
    let named = p.eac(&["list", "more"]);
    named.code(0).says("more/greets");
    assert!(!named.stderr.contains("chat/"));
    p.eac(&["list", "nope"]).code(2).says("unknown dataset \"nope\"; try one of: chat, more");
    p.eac(&["list", "--split", "smoke"]).code(2).says("--case and --split need a dataset");

    // A run needs exactly one dataset.
    p.eac(&["offline", "run"]).code(2).says("<DATASET>");
    p.eac(&["offline", "run", "chat", "more"]).code(2);
    let ran = p.eac(&["offline", "run", "more", "--split", "smoke"]);
    ran.code(0).says("more/greets");
    assert!(!ran.stderr.contains("chat/"));
}

#[test]
fn every_dataset_needs_its_own_name() {
    let p = Project::new(&base());
    p.write("more/more_eval.py", MORE);
    p.write("more/dataset.yml", &MORE_DATASET.replace("name: more", "name: chat"));
    p.eac(&["list"])
        .code(2)
        .says("evals/dataset.yml and more/dataset.yml both define a dataset named \"chat\"");
}

#[test]
fn credentials_are_checked_before_the_phases_that_need_them() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"fixture": ["TOKEN_A"], "runner": ["TOKEN_B"]}"#);
    p.eac(&["offline", "run", "chat"])
        .code(2)
        .says("✗ token_a")
        .says("token_a: missing or invalid");
    assert!(p.runs().is_empty(), "nothing is set up");
    // Both fixtures need TOKEN_A, which is checked once.
    let checks = p.events("credentials_check");
    assert_eq!(checks[0]["names"], json!(["token_a", "token_b"]));

    // Only the picked cases' fixtures count, and slow has none.
    p.eac(&["offline", "setup", "chat", "--case", "slow"]).code(0);

    // Setting up needs only the fixtures' credentials, and executing the runner's.
    p.write(".env", "TOKEN_A=good\n");
    let setup = p.eac(&["offline", "setup", "chat", "--split", "smoke"]);
    setup.code(0).says("✓ token_a");
    let id = setup.stdout.trim().to_string();
    p.eac(&["offline", "execute", "--run", &id]).code(2).says("token_b: missing or invalid");
    assert!(p.events("run").is_empty());
    p.write(".env", "TOKEN_A=good\nTOKEN_B=good\n");
    p.eac(&["offline", "execute", "--run", &id]).code(0);
}

#[test]
fn credentials_arent_checked_in_ci() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"fixture": ["TOKEN_A"]}"#);
    p.eac_with(".", &[("CI", "true")], &["offline", "run", "chat", "--split", "smoke"]).code(0);
    assert!(p.events("credentials_check").is_empty());
    // CI other than GitHub Actions is still recorded as CI.
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(results["source"]["trigger"], "ci");
}

#[test]
fn logins_on_a_terminal_are_saved_for_later_commands() {
    let p = Project::new(&base());
    p.write(
        "needs.json",
        r#"{"fixture": ["TOKEN_A"], "runner": ["TOKEN_C"], "judge": ["TOKEN_B"]}"#,
    );
    p.write(".env", "# kept\nTOKEN_B=stale\n");
    // Before setting up, eac offers to log in to everything the run needs, and
    // Enter means yes. A stale TOKEN_A in the environment loses to the one
    // login saves.
    let args = ["offline", "run", "chat", "--split", "smoke"];
    let ran = p.eac_on_terminal(&[("TOKEN_A", "stale")], &args, &["", "", ""]);
    ran.code(0)
        .says("Set up token_a now? [Y/n]")
        .says("✓ token_c")
        .says("saved TOKEN_A, TOKEN_B, TOKEN_C to .eac/credentials/saved.json");
    // Login runs on the terminal, so its output isn't indented like a log.
    assert!(ran.stderr.lines().any(|l| l == "logging in to TOKEN_A"), "{}", ran.stderr);
    let logins = p.events("credentials_login");
    assert_eq!(names(&logins, "name"), ["token_a", "token_c", "token_b"]);
    // They're saved where they can't be committed, and .env is left alone.
    assert_eq!(fs::read_to_string(p.path(".env")).unwrap(), "# kept\nTOKEN_B=stale\n");
    let saved = fs::metadata(p.path(".eac/credentials/saved.json")).unwrap();
    assert_eq!(saved.permissions().mode() & 0o777, 0o600);
    let ignore = fs::read_to_string(p.path(".eac/credentials/.gitignore")).unwrap();
    assert!(ignore.lines().any(|l| l == "*"), "{ignore}");

    // Later commands use them over the stale values in .env and the environment.
    p.eac_with(".", &[("TOKEN_A", "stale")], &["offline", "run", "chat", "--split", "smoke"])
        .code(0)
        .says("✓ token_a")
        .says("✓ token_b");
    assert_eq!(p.events("credentials_login").len(), 3, "no more logins");
}

#[test]
fn a_failed_login_says_why() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"runner": ["TOKEN_REFUSED", "TOKEN_MANUAL"]}"#);
    let args = ["offline", "run", "chat", "--split", "smoke"];
    // Saying no leaves it to be set up by hand.
    p.eac_on_terminal(&[], &args, &["n"]).code(2).says("token_refused: missing or invalid");
    assert!(p.events("credentials_login").is_empty());
    // Off a terminal, eac doesn't ask.
    p.eac(&args).code(2).says("token_refused: missing or invalid");

    p.eac_on_terminal(&[], &args, &["y"])
        .code(2)
        .says("token_refused: RuntimeError: the login was refused")
        .says("token_manual: missing or invalid");
    // A credential that can only be set up by hand isn't logged in to.
    let logins = p.events("credentials_login");
    assert_eq!(names(&logins, "name"), ["token_refused"]);
    assert!(!p.path(".env").exists());
    assert!(!p.path(".eac/credentials/saved.json").exists());
}

#[test]
fn prune_checks_the_fixtures_credentials_before_tearing_down() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"fixture": ["TOKEN_A"]}"#);
    p.write(".env", "TOKEN_A=good\n");
    p.eac(&["offline", "run", "chat", "--split", "smoke"]).code(0);

    p.write(".env", "");
    p.eac(&["offline", "prune", "chat", "--all"]).code(2).says("token_a: missing or invalid");
    assert!(p.events("fixture_teardown").is_empty());

    p.write(".env", "TOKEN_A=good\n");
    p.eac(&["offline", "prune", "chat", "--all"]).code(0).says("tore down 1 cached fixture");
}
