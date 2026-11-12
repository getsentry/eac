//! Runs the eac binary against tests/fixtures/project, whose stand-in worker
//! and provider host log every call they get.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/project");

/// The fixture's eac.yml with the given offline and online lines. The chat
/// dataset is in evals/dataset.yml.
fn config(offline: &str, online: &str) -> String {
    let mut yml = String::from("runtimes:\n  python:\n    command: [python3]\n");
    if !offline.is_empty() {
        yml += &format!("offline:{offline}");
    }
    if !online.is_empty() {
        yml += &format!("online:{online}");
    }
    yml
}

fn base() -> String {
    config("", "")
}

/// Every offline provider kind. The first agent trace provider never has a
/// trace.
const OFFLINE_PROVIDERS: &str = r#"
  seed_cache_provider:
    - {path: "providers.cache:Store", runtime: python, config: {label: test}}
  agent_trace_provider:
    - {path: "providers.traces:Empty", runtime: python, config: {none: true}}
    - {path: "providers.traces:Sentry", runtime: python}
  result_upload_provider:
    - {path: "providers.upload:Evals", runtime: python, config: {token: "${EAC_TEST_TOKEN:-t0k}"}}
"#;

const ONLINE_PROVIDERS: &str = r#"
  agent_trace_provider:
    - {path: "providers.traces:Sentry", runtime: python}
"#;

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
        assert_eq!(
            self.code, want,
            "stdout:\n{}\nstderr:\n{}",
            self.stdout, self.stderr
        );
        self
    }

    fn says(&self, text: &str) -> &Ran {
        assert!(
            self.stderr.contains(text),
            "{text:?} not in stderr:\n{}",
            self.stderr
        );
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
        let out = Command::new(env!("CARGO_BIN_EXE_eac"))
            .args(args)
            .current_dir(self.path(dir))
            .env("NO_COLOR", "1")
            // Tests edit Python files between commands, often within a second
            // and keeping their size, which a cached .pyc can't tell apart.
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("EAC_PYTHON")
            .env_remove("EAC_TEST_TOKEN")
            .env_remove("PYTHONPATH")
            .env_remove("GITHUB_ACTIONS")
            .env_remove("CI")
            .env_remove("TOKEN_A")
            .env_remove("TOKEN_B")
            .env_remove("TOKEN_C")
            .env_remove("TOKEN_REFUSED")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        Ran {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn lines(&self, file: &str) -> Vec<Value> {
        let Ok(raw) = fs::read_to_string(self.path(file)) else {
            return vec![];
        };
        raw.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The worker's log entries for event.
    fn events(&self, event: &str) -> Vec<Value> {
        self.lines("worker-log.jsonl")
            .into_iter()
            .filter(|e| e["event"] == event)
            .collect()
    }

    /// The providers' log entries for method.
    fn calls(&self, method: &str) -> Vec<Value> {
        self.lines("plugin-log.jsonl")
            .into_iter()
            .filter(|e| e["method"] == method)
            .collect()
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

fn names<'a>(values: &'a [Value], key: &str) -> Vec<&'a str> {
    values.iter().map(|v| v[key].as_str().unwrap()).collect()
}

fn scenarios(results: &Value) -> Vec<&str> {
    names(results["scenarios"].as_array().unwrap(), "name")
}

#[test]
fn run_writes_results_and_fails_on_a_wrong_case() {
    let p = Project::new(&base());
    p.eac(&["offline", "run"]).code(1).says("1 failed");

    let results = p.json(&p.latest().join("results/chat.json"));
    // Disabled cases stay out of a bare run.
    assert_eq!(scenarios(&results), ["greets", "wrong"]);
    let greets = &results["scenarios"][0];
    assert_eq!(greets["status"], "passed");
    assert_eq!(results["scenarios"][1]["status"], "failed");
    assert_eq!(greets["otel_metrics"]["total_tokens"], 10.0);
    assert_eq!(greets["expected_output"], json!({"reply": "hello"}));
    assert_eq!(
        greets["attributes"],
        json!({"turns": 1, "splits": ["smoke"]})
    );
    assert!(greets["conversation_id"]
        .as_str()
        .unwrap()
        .starts_with("eval-"));
    assert_eq!(
        results["metadata"]["args"],
        json!({"model": "small"}),
        "the SDK's defaults are recorded"
    );
    assert_eq!(results["metadata"]["agent"], "chat_agent");
    assert_eq!(results["source"]["trigger"], "local");
    assert_eq!(results["summary"]["failed"], 1);

    // The worker got the dataset's code references from its dataset.yml,
    // made relative to the project root, where it runs.
    let discovered = &p.events("discover")[0]["dataset"];
    assert_eq!(
        *discovered,
        json!({"name": "chat", "mode": "offline", "runner": "./evals/chat_eval.py:Runner", "cases": "./evals/chat_eval.py:CASES"})
    );
    let judged = p.events("judge");
    assert_eq!(judged[1]["seeds"], json!(["project", "scratch"]));
    // The uncached seed is torn down with the run and the cached one stays.
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["scratch"]);
    let cache = p.json(&p.path(".eac/seed-cache.json"));
    assert!(cache["seeds"]["python:project-1"].is_object());
    assert!(cache["seeds"].get("python:scratch-1").is_none());
}

#[test]
fn phases_run_separately() {
    let p = Project::new(&base());
    let seeded = p.eac(&["offline", "seed", "--case", "wrong"]);
    seeded.code(0);
    let id = seeded.stdout.trim().to_string();
    p.eac(&["offline", "collect", "--run", &id]).code(0);
    p.eac(&["offline", "judge", "--run", &id]).code(1);
    assert!(p.events("seed_teardown").is_empty());
    p.eac(&["offline", "seed", "--teardown", "--run", &id])
        .code(0);
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["scratch"]);
}

#[test]
fn cached_seeds_are_reused_until_pruned() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "--split", "smoke"]).code(0);
    p.eac(&["offline", "run", "--split", "smoke"])
        .code(0)
        .says("project (project-) cached");
    assert_eq!(p.events("seed_setup").len(), 1);

    // A case still uses it, so only --all tears it down.
    p.eac(&["offline", "prune"])
        .code(0)
        .says("tore down 0 unused cached seeds");
    assert!(p.events("seed_teardown").is_empty());
    p.eac(&["offline", "prune", "--all"])
        .code(0)
        .says("tore down 1 cached seed");
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["project"]);
    assert_eq!(p.json(&p.path(".eac/seed-cache.json"))["seeds"], json!({}));
}

#[test]
fn prune_tears_down_seeds_no_case_uses_from_the_cache_and_providers() {
    let p = Project::new(&config(OFFLINE_PROVIDERS, ""));
    p.eac(&["offline", "run", "--split", "smoke"]).code(0);
    assert_eq!(p.calls("seed_cache.put").len(), 1);

    // Changing the project seed's key leaves the cached one unused.
    let dataset = p.path("evals/chat_eval.py");
    let source = fs::read_to_string(&dataset).unwrap();
    fs::write(&dataset, source.replace("project-1", "project-2")).unwrap();

    p.eac(&["offline", "prune"])
        .code(0)
        .says("tore down 1 unused cached seed");
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["project"]);
    assert_eq!(p.calls("seed_cache.list").len(), 1);
    let deleted = p.calls("seed_cache.delete");
    assert_eq!(deleted[0]["params"]["dataset"], "chat");
    assert_eq!(deleted[0]["params"]["seed"]["key"], "project-1");
    assert_eq!(p.json(&p.path(".eac/seed-cache.json"))["seeds"], json!({}));
    assert_eq!(p.json(&p.path("store.json")), json!({}));
}

#[test]
fn selection_checks_names_and_shards_round_robin() {
    let p = Project::new(&base());
    let listed = p.eac(&["list", "--split", "smoke"]);
    listed
        .code(0)
        .says("chat/greets  [smoke]")
        .says("chat/slow  [smoke]  (disabled)");
    assert!(!listed.stderr.contains("chat/wrong"));

    p.eac(&["offline", "run", "--case", "smoke"])
        .code(2)
        .says("unknown case smoke; available: greets, slow, wrong");
    p.eac(&["offline", "run", "--dataset", "nope"])
        .code(2)
        .says("unknown offline dataset \"nope\"; try one of: chat");

    // Two enabled cases at one per shard.
    assert_eq!(p.eac(&["offline", "shards"]).stdout.trim(), "2");
    p.eac(&["offline", "run", "--shard-index", "1"]).code(1);
    assert_eq!(
        scenarios(&p.json(&p.latest().join("results/chat.json"))),
        ["wrong"]
    );
    p.eac(&["offline", "run", "--shard-index", "2"])
        .code(2)
        .says("out of range");
}

#[test]
fn concurrency_runs_cases_at_once_on_workers_of_their_own() {
    let p = Project::new(&base());
    p.edit(
        "evals/dataset.yml",
        "  shard_config:",
        "  concurrency: 4\n  shard_config:",
    );
    p.write("rendezvous", "2");
    let ran = p.eac(&["offline", "run"]);
    ran.code(1).says("starting python worker 2");
    assert!(
        !ran.stderr.contains("python worker 3"),
        "no more workers than cases"
    );
    // Both cases ran at once, then were judged at once, each on its own worker.
    for event in ["execute", "judge"] {
        let calls = p.events(event);
        assert_eq!(calls.len(), 2, "{event}");
        assert!(calls.iter().all(|c| c["together"] == true), "{event}: {calls:?}");
        assert_ne!(calls[0]["pid"], calls[1]["pid"], "{event}");
    }
    // Results keep the cases' order.
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(scenarios(&results), ["greets", "wrong"]);
    assert_eq!(results["summary"]["failed"], 1);

    // --concurrency overrides dataset.yml.
    fs::remove_file(p.path("rendezvous")).unwrap();
    fs::remove_file(p.path("worker-log.jsonl")).unwrap();
    p.eac(&["offline", "run", "--concurrency", "1"]).code(1);
    let discovered = &p.events("discover")[0];
    for call in p.events("execute").iter().chain(&p.events("judge")) {
        assert_eq!(call["pid"], discovered["pid"], "one worker for everything");
    }
    p.eac(&["offline", "run", "--concurrency", "0"])
        .code(2)
        .says("at least 1");
}

#[test]
fn online_records_are_judged_at_once_with_concurrency() {
    let p = Project::new(&base());
    p.write("rendezvous", "2");
    let args = [
        "online",
        "run",
        "--judge",
        "nonempty",
        "--concurrency",
        "2",
        "--no-upload",
    ];
    p.eac(&args).code(0);
    let calls = p.events("online_judge");
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c["together"] == true), "{calls:?}");
    assert_ne!(calls[0]["pid"], calls[1]["pid"]);
    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(scenarios(&results), ["trace_0", "trace_1"]);
}

#[test]
fn invalid_args_fail_before_anything_is_set_up() {
    let p = Project::new(&base());
    p.eac(&["offline", "run", "--args", r#"{"temperature": 1}"#])
        .code(2)
        .says("invalid --args or --judge-args for chat: ValueError: unknown args: temperature");
    assert!(p.runs().is_empty());
    assert!(p.events("seed_setup").is_empty());
}

#[test]
fn args_variant_and_metadata_reach_the_runner_and_results() {
    let p = Project::new(&base());
    let args = [
        "--args",
        r#"{"model": "big"}"#,
        "--variant",
        "v2",
        "--meta",
        "team=evals",
    ];
    p.eac(&[&["offline", "run", "--split", "smoke"][..], &args].concat())
        .code(0);

    assert!(p
        .events("execute")
        .iter()
        .all(|e| e["args"] == json!({"model": "big"})));
    let meta = &p.json(&p.latest().join("results/chat.json"))["metadata"];
    assert_eq!(meta["variant"], "v2");
    assert_eq!(meta["team"], "evals");
    assert_eq!(meta["args"]["model"], "big");
}

#[test]
fn providers_cache_seeds_fetch_traces_and_upload() {
    let p = Project::new(&config(OFFLINE_PROVIDERS, ""));
    p.eac(&["offline", "run", "--split", "smoke"])
        .code(0)
        .says("providers.upload:Evals: https://evals.example/runs/");

    // The new seed went into the seed cache provider, which got its config.
    assert_eq!(p.calls("seed_cache.get").len(), 1);
    let put = p.calls("seed_cache.put");
    assert_eq!(put.len(), 1);
    assert_eq!(put[0]["params"]["dataset"], "chat");
    assert_eq!(put[0]["config"], json!({"label": "test"}));
    assert_eq!(put[0]["path"], "providers.cache:Store");

    // The first trace provider has nothing, so the second one's trace reaches
    // the judge and its metrics reach the results.
    let fetched = p.calls("agent_trace.fetch");
    assert_eq!(
        names(&fetched, "path"),
        ["providers.traces:Empty", "providers.traces:Sentry", "providers.traces:Empty", "providers.traces:Sentry"]
    );
    assert_eq!(fetched[1]["params"]["agent"], "chat_agent");
    assert_eq!(p.events("judge")[0]["conversation"]["from"], "providers.traces:Sentry");
    let run = p.latest();
    let results = p.json(&run.join("results/chat.json"));
    assert_eq!(
        results["scenarios"][0]["otel_metrics"]["total_tokens"],
        99.0
    );
    assert_eq!(results["scenarios"][0]["cost_usd"], 0.5);

    // The upload carried the run, and a ${VAR} default filled its config.
    let id = run.file_name().unwrap().to_str().unwrap();
    let uploaded = &p.calls("result_upload.upload")[0]["params"];
    assert_eq!(uploaded["results"][0]["dataset_name"], "chat");
    assert_eq!(uploaded["summary"]["passed"], 2);
    assert_eq!(uploaded["manifest"]["id"], id);
    assert_eq!(
        uploaded["manifest"]["datasets"][0]["code"]["cases"],
        "./evals/chat_eval.py:CASES"
    );
    assert_eq!(p.calls("result_upload.upload")[0]["config"], json!({"token": "t0k"}));

    // A re-judge reads the saved trace instead of fetching it again.
    p.eac(&["offline", "judge", "--no-upload"]).code(0);
    assert_eq!(p.calls("agent_trace.fetch").len(), 4);
    assert_eq!(p.calls("result_upload.upload").len(), 1);

    // With no local cache, the seed comes from the provider.
    fs::remove_file(p.path(".eac/seed-cache.json")).unwrap();
    p.eac(&["offline", "run", "--split", "smoke", "--no-upload"])
        .code(0)
        .says("from seed_cache_provider providers.cache:Store");
    assert_eq!(p.events("seed_setup").len(), 1);

    p.eac(&["upload"]).code(0);
    assert_eq!(p.calls("result_upload.upload").len(), 2);
}

#[test]
fn providers_are_off_until_their_variables_are_set() {
    let upload = r#"
  result_upload_provider:
    - {path: "providers.upload:Evals", runtime: python, config: {token: "${EAC_TEST_TOKEN}"}}
"#;
    let p = Project::new(&config(upload, ""));
    p.eac(&["offline", "run", "--split", "smoke"])
        .code(0)
        .says("result_upload_provider providers.upload:Evals is off: EAC_TEST_TOKEN isn't set");
    assert!(p.calls("result_upload.upload").is_empty());
    p.eac(&["upload"])
        .code(2)
        .says("add a result_upload_provider under offline in eac.yml");

    // A .env next to eac.yml sets it for providers and the processes eac starts.
    fs::write(p.path(".env"), "EAC_TEST_TOKEN=from-env-file\n").unwrap();
    p.eac(&["upload"]).code(0);
    assert_eq!(
        p.calls("result_upload.upload")[0]["config"],
        json!({"token": "from-env-file"})
    );
}

#[test]
fn a_dataset_can_send_its_results_to_its_own_upload_provider() {
    let p = Project::new(&config(OFFLINE_PROVIDERS, ""));
    p.write("more/more_eval.py", MORE);
    p.write(
        "more/dataset.yml",
        &format!("{MORE_DATASET}  result_upload_provider:\n    - path: \"providers.upload:Team\"\n"),
    );
    p.eac(&["offline", "run", "--split", "smoke"])
        .code(0)
        .says("providers.upload:Evals: https://evals.example/runs/")
        .says("providers.upload:Team: https://evals.example/runs/");

    // Each upload provider gets only its own datasets and their totals, both
    // after judging and from `eac upload`'s saved run.
    p.eac(&["upload"]).code(0);
    let uploads = p.calls("result_upload.upload");
    assert_eq!(
        names(&uploads, "path"),
        ["providers.upload:Evals", "providers.upload:Team", "providers.upload:Evals", "providers.upload:Team"]
    );
    for (upload, dataset) in uploads.iter().zip(["chat", "more", "chat", "more"]) {
        let params = &upload["params"];
        assert_eq!(names(params["results"].as_array().unwrap(), "dataset_name"), [dataset]);
        assert_eq!(names(params["manifest"]["datasets"].as_array().unwrap(), "name"), [dataset]);
        assert_eq!(params["summary"]["total"], 2);
        assert_eq!(params["summary"]["passed"], 2);
    }
}

#[test]
fn a_dataset_can_turn_off_a_shared_provider() {
    let p = Project::new(&config(OFFLINE_PROVIDERS, ""));
    p.edit("evals/dataset.yml", "  shard_config:", "  seed_cache_provider: []\n  shard_config:");
    p.eac(&["offline", "run", "--split", "smoke", "--no-upload"])
        .code(0);
    // chat's seeds stay in the local seed cache only.
    assert!(p.calls("seed_cache.get").is_empty());
    assert!(p.calls("seed_cache.put").is_empty());
    assert_eq!(p.events("seed_setup").len(), 1);
}

#[test]
fn a_provider_must_declare_its_kind() {
    let traces = r#"
  agent_trace_provider:
    - {path: "providers.traces:Sentry", runtime: python, config: {declare: [seed_cache]}}
"#;
    let p = Project::new(&config(traces, ""));
    p.eac(&["offline", "run", "--split", "smoke"])
        .code(2)
        .says("agent_trace_provider providers.traces:Sentry doesn't provide agent_trace; it declares seed_cache");
    assert!(p.events("execute").is_empty());
}

#[test]
fn a_dataset_can_use_its_own_agent_trace_provider() {
    let p = Project::new(&config(OFFLINE_PROVIDERS, ""));
    p.edit(
        "evals/dataset.yml",
        "  shard_config:",
        "  agent_trace_provider:\n    - path: \"providers.traces:Own\"\n  shard_config:",
    );
    p.eac(&["offline", "run", "--split", "smoke", "--no-upload"])
        .code(0);
    // One fetch per case, all from the dataset's provider.
    let fetched = p.calls("agent_trace.fetch");
    assert_eq!(names(&fetched, "path"), ["providers.traces:Own", "providers.traces:Own"]);
}

#[test]
fn compare_runs_each_arm_with_its_args() {
    let p = Project::new(&base());
    p.eac(&["offline", "compare", "models", "--split", "smoke"])
        .code(0)
        .says("COMPARE CHAT.MODELS");

    let runs = p.runs();
    assert_eq!(runs.len(), 2);
    let manifests: Vec<Value> = runs
        .iter()
        .map(|r| p.json(&r.join("manifest.json")))
        .collect();
    assert_eq!(names(&manifests, "variant"), ["small", "big"]);
    assert_eq!(
        manifests[1]["comparison"],
        json!({"comparison": "models", "arm": "big"})
    );
    assert_eq!(manifests[1]["datasets"][0]["args"], json!({"model": "big"}));
    // The cached seed was set up once and shared by both arms.
    assert_eq!(p.events("seed_setup").len(), 1);
    // The comparison names no judges, so each case keeps its own.
    assert!(p.events("judge").iter().all(|e| e["judges"] == json!([])));

    p.eac(&["offline", "compare", "nope"])
        .code(2)
        .says("available: chat.models, chat.strict");
}

#[test]
fn a_comparisons_judges_score_every_case() {
    let p = Project::new(&base());
    p.eac(&["offline", "compare", "strict", "--split", "smoke"])
        .code(0);
    assert!(p.events("judge").iter().all(|e| e["judges"] == json!(["matches"])));
    assert!(p
        .events("validate")
        .iter()
        .all(|e| e["judges"] == json!(["matches"])));
    let manifest = p.json(&p.latest().join("manifest.json"));
    assert_eq!(manifest["datasets"][0]["judges"], json!(["matches"]));

    let p = Project::new(&base());
    p.edit("evals/dataset.yml", "judges: [matches]", "judges: [exact]");
    p.eac(&["offline", "compare", "strict"])
        .code(2)
        .says("chat.strict judges with exact, which no case it compares uses; their judges: matches");
}

#[test]
fn judge_args_must_name_a_judge_in_the_run() {
    let p = Project::new(&base());
    let args = [
        "online",
        "run",
        "--judge",
        "polite",
        "--judge-args",
        r#"{"politeness": {"strict": true}}"#,
        "--no-upload",
    ];
    p.eac(&args)
        .code(2)
        .says("--judge-args names politeness")
        .says("its judges: polite");
}

#[test]
fn online_run_fetches_the_window_with_judge_args() {
    let p = Project::new(&config("", ONLINE_PROVIDERS));
    let args = [
        "online",
        "run",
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
        "--no-upload",
    ];
    p.eac(&args).code(0).says("polite").says("0.5");

    // The online section's code, with its judges by their dataset.yml names.
    let discovered = &p.events("discover")[0]["dataset"];
    assert_eq!(discovered["mode"], "online");
    assert_eq!(discovered["runner"], "./evals/chat_eval.py:Prod");
    assert_eq!(names(discovered["judges"].as_array().unwrap(), "name"), ["nonempty", "polite"]);
    let fetched = &p.events("fetch")[0];
    assert_eq!(fetched["since"], "2026-10-31T10:00:00Z");
    assert_eq!(fetched["until"], "2026-10-31T12:00:00Z");
    assert_eq!(fetched["limit"], 5);
    assert_eq!(fetched["args"], json!({"region": "us"}));
    assert!(p
        .events("online_judge")
        .iter()
        .all(|e| e["judge_args"] == json!({"polite": {"strict": true}})));

    let results = p.json(&p.latest().join("results/chat.json"));
    assert_eq!(scenarios(&results), ["trace_0", "trace_1"]);
    assert_eq!(results["metadata"]["online"], true);
    // Only conv-0 has a trace in the provider.
    assert_eq!(
        results["scenarios"][0]["otel_metrics"]["total_tokens"],
        99.0
    );
    assert_eq!(results["scenarios"][1]["otel_metrics"]["total_tokens"], 0.0);
    assert!(p.calls("result_upload.upload").is_empty());

    p.eac(&["online", "run", "--judge", "rude"])
        .code(2)
        .says("has no online judge rude");
}

#[test]
fn online_runs_can_collect_then_judge() {
    let p = Project::new(&base());
    let collected = p.eac(&["online", "collect", "--limit", "5"]);
    collected.code(0);
    let id = collected.stdout.trim().to_string();
    assert_eq!(p.events("fetch").len(), 1);
    assert!(p.events("online_judge").is_empty());

    p.eac(&["online", "judge", "--run", &id])
        .code(2)
        .says("--judge is required, since run");
    p.eac(&["online", "judge", "--run", &id, "--judge", "nonempty"])
        .code(0)
        .says("nonempty");
    let manifest = p.json(&p.path(&format!(".eac/runs/{id}/manifest.json")));
    assert_eq!(manifest["datasets"][0]["judges"], json!(["nonempty"]));

    // A re-judge uses the run's last judges, without fetching again.
    p.eac(&["online", "judge", "--run", &id]).code(0);
    let calls = p.events("online_judge");
    assert_eq!(calls.len(), 4);
    assert!(calls.iter().all(|c| c["judges"] == json!(["nonempty"])));
    assert_eq!(p.events("fetch").len(), 1);

    // Each mode's commands only work on its runs.
    p.eac(&["offline", "judge", "--run", &id])
        .code(2)
        .says("is an online run, and 'eac offline judge' only works on offline runs");
    p.eac(&["offline", "collect", "--run", &id])
        .code(2)
        .says("'eac offline collect' only works on offline runs");
}

#[test]
fn datasets_are_picked_by_name_or_the_directory_eac_runs_in() {
    let p = Project::new(&base());
    p.write("more/more_eval.py", MORE);
    p.write("more/dataset.yml", MORE_DATASET);

    p.eac(&["list"])
        .code(0)
        .says("chat/greets")
        .says("more/greets")
        .says("evals/dataset.yml");
    let scoped = p.eac_in("more", &["list"]);
    scoped.code(0).says("more/greets");
    assert!(!scoped.stderr.contains("chat/"));
    let named = p.eac(&["list", "--dataset", "more"]);
    named.code(0).says("more/greets");
    assert!(!named.stderr.contains("chat/"));
    p.eac(&["list", "--dataset", "nope"])
        .code(2)
        .says("unknown dataset \"nope\"; try one of: chat, more");

    let ran = p.eac(&["catalog"]);
    ran.code(0);
    let catalog: Value = serde_json::from_str(&ran.stdout).unwrap();
    let entries = catalog.as_array().unwrap();
    assert_eq!(names(entries, "name"), ["chat", "more"]);
    assert_eq!(names(entries, "file"), ["evals/dataset.yml", "more/dataset.yml"]);
    let chat = &entries[0];
    assert_eq!(chat["offline"]["splits"], json!(["hard", "smoke"]));
    assert_eq!(chat["offline"]["comparisons"][1]["judges"], json!(["matches"]));
    assert_eq!(chat["offline"]["shard_count"], 2);
    assert_eq!(chat["offline"]["agent"], "chat_agent");
    assert_eq!(chat["online"]["judges"], json!(["nonempty", "polite"]));
    assert!(entries[1]["online"].is_null());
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
    p.write("needs.json", r#"{"seed": ["TOKEN_A"], "runner": ["TOKEN_B"]}"#);
    p.eac(&["offline", "run"])
        .code(2)
        .says("✗ token_a")
        .says("token_a: missing or invalid\n    Set TOKEN_A.");
    assert!(p.runs().is_empty(), "nothing is set up");
    // Both seeds need TOKEN_A, which is checked once.
    let checks = p.events("credentials_check");
    assert_eq!(checks[0]["names"], json!(["token_a", "token_b"]));

    // Seeding needs only the seeds' credentials, and collecting the runner's.
    p.write(".env", "TOKEN_A=good\n");
    let seeded = p.eac(&["offline", "seed", "--split", "smoke"]);
    seeded.code(0).says("✓ token_a");
    let id = seeded.stdout.trim().to_string();
    p.eac(&["offline", "collect", "--run", &id])
        .code(2)
        .says("token_b: missing or invalid");
    assert!(p.events("execute").is_empty());
    p.write(".env", "TOKEN_A=good\nTOKEN_B=good\n");
    p.eac(&["offline", "collect", "--run", &id]).code(0);
}

#[test]
fn credentials_arent_checked_in_ci() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"seed": ["TOKEN_A"]}"#);
    p.eac_with(".", &[("CI", "true")], &["offline", "run", "--split", "smoke"])
        .code(0);
    assert!(p.events("credentials_check").is_empty());
}

#[test]
fn auth_saves_logins_for_later_commands() {
    let p = Project::new(&config(
        r#"
  seed_cache_provider:
    - {path: "providers.cache:Store", runtime: python, config: {needs: [TOKEN_C]}}
"#,
        "",
    ));
    p.write("needs.json", r#"{"seed": ["TOKEN_A"], "judge": ["TOKEN_B"]}"#);
    p.write(".env", "# kept\nTOKEN_B=stale\n");
    // A stale TOKEN_A in the environment loses to the one login saves.
    let ran = p.eac_with(".", &[("TOKEN_A", "stale")], &["auth"]);
    ran.code(0)
        .says("✓ token_c")
        .says("saved TOKEN_A, TOKEN_B, TOKEN_C to .eac/credentials/saved.json");
    // Login runs on the terminal, so its output isn't indented like a log.
    assert!(
        ran.stderr.lines().any(|l| l == "logging in to TOKEN_A"),
        "{}",
        ran.stderr
    );
    let logins = p.events("credentials_login");
    assert_eq!(names(&logins, "name"), ["token_a", "token_b", "token_c"]);
    // They're saved where they can't be committed, and .env is left alone.
    assert_eq!(
        fs::read_to_string(p.path(".env")).unwrap(),
        "# kept\nTOKEN_B=stale\n"
    );
    let saved = fs::metadata(p.path(".eac/credentials/saved.json")).unwrap();
    assert_eq!(saved.permissions().mode() & 0o777, 0o600);
    let ignore = fs::read_to_string(p.path(".eac/credentials/.gitignore")).unwrap();
    assert!(ignore.lines().any(|l| l == "*"), "{ignore}");

    // Later commands use them over the stale values in .env and the environment.
    p.eac_with(".", &[("TOKEN_A", "stale")], &["offline", "run", "--split", "smoke"])
        .code(0)
        .says("✓ token_a")
        .says("✓ token_b");
    assert_eq!(p.events("credentials_login").len(), 3, "no more logins");
}

#[test]
fn a_failed_login_says_how_to_set_up_by_hand() {
    let p = Project::new(&base());
    p.write("needs.json", r#"{"runner": ["TOKEN_REFUSED", "TOKEN_MANUAL"]}"#);
    p.eac(&["auth"])
        .code(2)
        .says("token_refused: RuntimeError: the login was refused\n    Set TOKEN_REFUSED.")
        .says("token_manual: missing or invalid\n    Set TOKEN_MANUAL.");
    // A credential that can only be set up by hand isn't logged in to.
    let logins = p.events("credentials_login");
    assert_eq!(names(&logins, "name"), ["token_refused"]);
    assert!(!p.path(".env").exists());
    assert!(!p.path(".eac/credentials/saved.json").exists());
}

#[test]
fn prune_checks_the_seed_cache_providers_before_listing_them() {
    let p = Project::new(&config(
        r#"
  seed_cache_provider:
    - {path: "providers.cache:Store", runtime: python, config: {needs: [TOKEN_C]}}
"#,
        "",
    ));
    p.write("needs.json", r#"{"seed": ["TOKEN_A"]}"#);
    p.write(".env", "TOKEN_A=good\nTOKEN_C=good\n");
    p.eac(&["offline", "run", "--split", "smoke"]).code(0);

    // The provider and the cached seed are checked together, before prune
    // lists or tears down anything.
    p.write(".env", "");
    p.eac(&["offline", "prune", "--all"])
        .code(2)
        .says("token_c: missing or invalid")
        .says("token_a: missing or invalid");
    let checks = p.events("credentials_check");
    assert_eq!(checks.last().unwrap()["names"], json!(["token_c", "token_a"]));
    assert!(p.calls("seed_cache.list").is_empty());
    assert!(p.events("seed_teardown").is_empty());

    p.write(".env", "TOKEN_A=good\nTOKEN_C=good\n");
    p.eac(&["offline", "prune", "--all"])
        .code(0)
        .says("tore down 1 cached seed");
    assert_eq!(p.calls("seed_cache.list").len(), 1);
}
