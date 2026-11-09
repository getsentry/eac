//! Runs the eac binary against tests/fixtures/project, whose stand-in worker
//! and plugin log every call they get, and checks what eac sent and wrote.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/project");

const BASE: &str = r#"
datasets:
  - {name: chat, runtime: python, path: evals/chat_eval.py}
runtimes:
  python:
    command: [python3]
"#;

const PLUGINS: &str = r#"
plugins:
  recorder:
    command: [python3, plugins/recorder.py]
    config: {label: test}
upload: recorder
traces: recorder
seed_store: recorder
"#;

/// A second dataset that behaves like chat under another name.
const MORE: &str = r#"
import importlib.util, pathlib
_spec = importlib.util.spec_from_file_location("chat_base", pathlib.Path(__file__).parent.parent / "evals" / "chat_eval.py")
_base = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_base)
DATASET = {**_base.DATASET, "name": "more"}

def __getattr__(name):
    return getattr(_base, name)
"#;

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

    fn eac(&self, args: &[&str]) -> Ran {
        self.eac_in(".", args)
    }

    fn eac_in(&self, dir: &str, args: &[&str]) -> Ran {
        let out = Command::new(env!("CARGO_BIN_EXE_eac"))
            .args(args)
            .current_dir(self.path(dir))
            .env("NO_COLOR", "1")
            .env_remove("EAC_PYTHON")
            .env_remove("PYTHONPATH")
            .env_remove("GITHUB_ACTIONS")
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

    /// The plugin's log entries for method.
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
fn execute_writes_results_and_fails_on_a_wrong_case() {
    let p = Project::new(BASE);
    p.eac(&["offline", "execute"]).code(1).says("1 failed");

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

    // Judges see the case's seeds.
    let judged = p.events("judge");
    assert_eq!(judged[1]["seeds"], json!(["project", "scratch"]));
    // The uncached seed went with the run; the cached one stays for the next.
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["scratch"]);
    let cache = p.json(&p.path(".eac/seed-cache.json"));
    assert!(cache["seeds"]["python:project-1"].is_object());
    assert!(cache["seeds"].get("python:scratch-1").is_none());
}

#[test]
fn phases_run_separately() {
    let p = Project::new(BASE);
    let seeded = p.eac(&["offline", "seed", "--case", "wrong"]);
    seeded.code(0);
    let id = seeded.stdout.trim().to_string();
    p.eac(&["offline", "run", "--run", &id]).code(0);
    p.eac(&["offline", "judge", "--run", &id]).code(1);
    assert!(p.events("seed_teardown").is_empty());
    p.eac(&["offline", "seed", "--teardown", "--run", &id])
        .code(0);
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["scratch"]);
}

#[test]
fn cached_seeds_are_reused_until_pruned() {
    let p = Project::new(BASE);
    p.eac(&["offline", "execute", "--split", "smoke"]).code(0);
    p.eac(&["offline", "execute", "--split", "smoke"])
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
fn prune_tears_down_seeds_no_case_uses_from_the_cache_and_store() {
    let p = Project::new(&format!("{BASE}{PLUGINS}"));
    p.eac(&["offline", "execute", "--split", "smoke"]).code(0);
    assert_eq!(p.calls("seed_store.put").len(), 1);

    // The project seed's key changes, so the cached one is no longer used.
    let dataset = p.path("evals/chat_eval.py");
    let source = fs::read_to_string(&dataset).unwrap();
    fs::write(&dataset, source.replace("project-1", "project-2")).unwrap();

    p.eac(&["offline", "prune"])
        .code(0)
        .says("tore down 1 unused cached seed");
    assert_eq!(names(&p.events("seed_teardown"), "name"), ["project"]);
    assert_eq!(p.calls("seed_store.list").len(), 1);
    let deleted = p.calls("seed_store.delete");
    assert_eq!(deleted[0]["params"]["dataset"], "chat");
    assert_eq!(deleted[0]["params"]["seed"]["key"], "project-1");
    assert_eq!(p.json(&p.path(".eac/seed-cache.json"))["seeds"], json!({}));
    assert_eq!(p.json(&p.path("store.json")), json!({}));
}

#[test]
fn selection_checks_names_and_shards_round_robin() {
    let p = Project::new(BASE);
    let listed = p.eac(&["list", "--split", "smoke"]);
    listed
        .code(0)
        .says("chat/greets  [smoke]")
        .says("chat/slow  [smoke]  (disabled)");
    assert!(!listed.stderr.contains("chat/wrong"));

    p.eac(&["offline", "execute", "--case", "smoke"])
        .code(2)
        .says("unknown case smoke; available: greets, remote, slow, wrong");

    // Two enabled cases at one per shard.
    assert_eq!(p.eac(&["offline", "shards"]).stdout.trim(), "2");
    p.eac(&["offline", "execute", "--shard-index", "1"]).code(1);
    assert_eq!(
        scenarios(&p.json(&p.latest().join("results/chat.json"))),
        ["wrong"]
    );
    p.eac(&["offline", "execute", "--shard-index", "2"])
        .code(2)
        .says("out of range");
}

#[test]
fn invalid_args_fail_before_anything_is_set_up() {
    let p = Project::new(BASE);
    p.eac(&["offline", "execute", "--args", r#"{"temperature": 1}"#])
        .code(2)
        .says("invalid --args or --judge-args for chat: ValueError: unknown args: temperature");
    assert!(p.runs().is_empty());
    assert!(p.events("seed_setup").is_empty());
}

#[test]
fn args_variant_and_metadata_reach_the_runner_and_results() {
    let p = Project::new(BASE);
    let args = [
        "--args",
        r#"{"model": "big"}"#,
        "--variant",
        "v2",
        "--meta",
        "team=evals",
    ];
    p.eac(&[&["offline", "execute", "--split", "smoke"][..], &args].concat())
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
fn plugins_set_up_seeds_fetch_traces_and_upload() {
    let p = Project::new(&format!("{BASE}{PLUGINS}"));
    p.eac(&["offline", "execute", "--split", "plugin"])
        .code(0)
        .says("recorder: https://evals.example/runs/");

    // The plugin seed went to the plugin, with its params, and into the store.
    let setup = p.calls("seed.setup");
    assert_eq!(setup.len(), 1);
    assert_eq!(
        setup[0]["params"]["seed"]["params"],
        json!({"slug": "demo"})
    );
    assert_eq!(p.calls("seed_store.get").len(), 1);
    assert_eq!(p.calls("seed_store.put").len(), 1);
    assert!(p.events("seed_setup").is_empty());

    // The trace reached the judge, and its metrics the results.
    let fetched = p.calls("trace.fetch");
    assert_eq!(fetched[0]["params"]["agent"], "chat_agent");
    assert_eq!(p.events("judge")[0]["conversation"]["spans"], 3);
    let run = p.latest();
    let results = p.json(&run.join("results/chat.json"));
    assert_eq!(
        results["scenarios"][0]["otel_metrics"]["total_tokens"],
        99.0
    );
    assert_eq!(results["scenarios"][0]["cost_usd"], 0.5);
    assert_eq!(
        results["scenarios"][0]["scores"][0]["metadata"]["saw_trace"],
        true
    );

    // The upload carried the run, and the plugin got its config.
    let id = run.file_name().unwrap().to_str().unwrap();
    let uploaded = p.json(&p.path(&format!("uploads/{id}.json")));
    assert_eq!(uploaded["results"][0]["dataset_name"], "chat");
    assert_eq!(uploaded["summary"]["passed"], 1);
    assert_eq!(uploaded["manifest"]["id"], id);
    assert_eq!(p.calls("run.upload")[0]["config"], json!({"label": "test"}));

    // A re-judge reads the saved trace rather than fetching it again.
    p.eac(&["offline", "judge", "--no-upload"]).code(0);
    assert_eq!(p.calls("trace.fetch").len(), 1);
    assert_eq!(p.calls("run.upload").len(), 1);

    // With no local cache, the seed comes from the store.
    fs::remove_file(p.path(".eac/seed-cache.json")).unwrap();
    p.eac(&["offline", "execute", "--split", "plugin", "--no-upload"])
        .code(0)
        .says("from the seed store");
    assert_eq!(p.calls("seed.setup").len(), 1);

    p.eac(&["upload"]).code(0);
    assert_eq!(p.calls("run.upload").len(), 2);
}

#[test]
fn a_plugin_missing_a_capability_fails_before_running() {
    let yml = format!(
        "{BASE}plugins:\n  recorder:\n    command: [python3, plugins/recorder.py]\n    config: {{capabilities: [seeds]}}\ntraces: recorder\n"
    );
    let p = Project::new(&yml);
    p.eac(&["offline", "execute", "--split", "smoke"])
        .code(2)
        .says("recorder plugin doesn't provide traces; it declares seeds");
    assert!(p.events("execute").is_empty());
}

#[test]
fn compare_runs_each_arm_with_its_args() {
    let p = Project::new(BASE);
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

    p.eac(&["offline", "compare", "nope"])
        .code(2)
        .says("available: chat.models");
}

#[test]
fn judge_args_must_name_a_judge_in_the_run() {
    let p = Project::new(BASE);
    let args = [
        "online",
        "judge",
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
fn online_judge_fetches_the_window_with_judge_args() {
    let p = Project::new(&format!("{BASE}{PLUGINS}"));
    let args = [
        "online",
        "judge",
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
    // Only conv-0 has a trace in the plugin.
    assert_eq!(
        results["scenarios"][0]["otel_metrics"]["total_tokens"],
        99.0
    );
    assert_eq!(results["scenarios"][1]["otel_metrics"]["total_tokens"], 0.0);
    assert!(p.calls("run.upload").is_empty());

    p.eac(&["online", "judge", "--judge", "rude"])
        .code(2)
        .says("has no online judge rude");
}

#[test]
fn datasets_are_picked_by_name_or_the_directory_eac_runs_in() {
    let p = Project::new(
        "datasets:\n  - {name: chat, runtime: python, path: evals/chat_eval.py}\n  - {name: more, runtime: python, path: more/more_eval.py}\nruntimes:\n  python:\n    command: [python3]\n",
    );
    fs::create_dir_all(p.path("more")).unwrap();
    fs::write(p.path("more/more_eval.py"), MORE).unwrap();

    p.eac(&["list"])
        .code(0)
        .says("chat/greets")
        .says("more/greets");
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
    let chat = &entries[0];
    assert_eq!(
        chat["offline"]["splits"],
        json!(["hard", "plugin", "smoke"])
    );
    assert_eq!(chat["offline"]["comparisons"][0]["name"], "models");
    assert_eq!(chat["offline"]["shard_count"], 2);
    assert_eq!(chat["online"]["judges"], json!(["nonempty", "polite"]));
}

#[test]
fn a_dataset_file_must_define_the_name_eac_yml_gives_it() {
    let p = Project::new(&BASE.replace("name: chat", "name: talk"));
    p.eac(&["list"]).code(2).says(
        "evals/chat_eval.py defines a dataset named \"chat\", but eac.yml names it \"talk\"",
    );
}
