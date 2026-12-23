//! An agent's run as an ATIF v2.0 trajectories document
//! (https://github.com/harbor-framework/atif/blob/main/spec/v2.0/SPEC.md), in
//! the in-memory shape of the spec's Appendix B, which ATIF's SDKs load
//! `.atif.jsonl` files into.
//!
//! ATIF's own JSON Schemas, copied into `atif/`, define every part of it, and
//! eac checks v2.0 documents against them. A later v2 minor version adds to
//! v2.0, as ATIF's readers expect, so eac reads those too, and checks only
//! what it reads. eac saves a document as the JSON it got, and reads only the
//! conversation's ID and the LLM usage its steps record.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::LazyLock;

use anyhow::{anyhow, bail, Result};
use boon::{Compiler, ErrorKind, InstanceToken, SchemaIndex, Schemas, ValidationError};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use serde_json::{json, Value};

use super::types::{Metrics, Object};

/// The ATIF version whose schemas are in `atif/`.
const ATIF_VERSION: &str = "ATIF-v2.0";

/// Where ATIF's schemas say they are, and so where their references to each
/// other point. Nothing is served there, so eac loads its copies under it.
const ATIF_ID: &str = "https://atif.dev/schema/v2.0/";

/// What the document's own schema is called while it's compiled. Nothing is there.
const DOCUMENT_SCHEMA: &str = "https://eac.invalid/atif-trajectories-document.schema.json";

const ATIF_SCHEMAS: [(&str, &str); 3] = [
    ("atif-record.schema.json", include_str!("atif/atif-record.schema.json")),
    ("common-defs.schema.json", include_str!("atif/common-defs.schema.json")),
    ("canonical-actions.schema.json", include_str!("atif/canonical-actions.schema.json")),
];

/// The document's schema: its own few fields, with ATIF's
/// records for everything else. `atif` is where ATIF's schemas are.
fn document_schema(atif: &str) -> Value {
    let record = |def: &str| json!({"$ref": format!("{atif}atif-record.schema.json#/$defs/{def}")});
    json!({
        "description": "An agent's run, as an ATIF v2.0 trajectories document. ATIF's schemas define its parts.",
        "type": "object",
        "required": ["meta", "trajectories"],
        "properties": {
            "meta": record("DocumentMeta"),
            "sessions": {"type": "array", "items": record("SessionRecord")},
            "trajectories": {
                "description": "The agent's own trajectory, and any of its subagents, retries and forks.",
                "type": "array",
                "items": {
                    "description": "A trajectory record, with its steps.",
                    "type": "object",
                    "required": ["trajectory_id", "trajectory", "steps"],
                    "properties": {
                        "type": {"const": "trajectory"},
                        "session_id": {"type": "string", "minLength": 1},
                        "trajectory_id": {"type": "string", "minLength": 1},
                        "trajectory": record("Trajectory"),
                        "steps": {"type": "array", "items": record("Step")},
                    },
                },
            },
            "extensions": {"type": "array", "items": record("ExtensionRecord")},
        },
    })
}

/// The document's schema, compiled with ATIF's.
static SCHEMAS: LazyLock<(Schemas, SchemaIndex)> = LazyLock::new(|| {
    let mut compiler = Compiler::new();
    compiler.enable_format_assertions();
    for (file, text) in ATIF_SCHEMAS {
        let schema = serde_json::from_str(text).expect("ATIF's schemas are JSON");
        compiler.add_resource(&format!("{ATIF_ID}{file}"), schema).expect("ATIF's schemas load");
    }
    compiler
        .add_resource(DOCUMENT_SCHEMA, document_schema(ATIF_ID))
        .expect("the document's schema loads");
    let mut schemas = Schemas::new();
    let document =
        compiler.compile(DOCUMENT_SCHEMA, &mut schemas).expect("the document's schema compiles");
    (schemas, document)
});

/// The parts of the document eac reads. ATIF's schemas check the rest of a
/// v2.0 one.
#[derive(Debug, Deserialize)]
pub struct AtifTrajectoriesDocument {
    #[serde(default)]
    sessions: Vec<SessionRecord>,
    trajectories: Vec<TrajectoryWithSteps>,
}

impl JsonSchema for AtifTrajectoriesDocument {
    fn schema_name() -> Cow<'static, str> {
        "AtifTrajectoriesDocument".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        // Next to protocol.schema.json, like ATIF's schemas.
        Schema::try_from(document_schema("atif/")).expect("the document's schema is an object")
    }
}

#[derive(Debug, Deserialize)]
struct SessionRecord {
    session_id: String,
}

#[derive(Debug, Deserialize)]
struct TrajectoryWithSteps {
    session_id: Option<String>,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Set on a step copied from another trajectory.
    original_trajectory_id: Option<String>,
    source: String,
    #[serde(default)]
    content: Vec<ContentPart>,
    #[serde(default)]
    actions: Vec<Action>,
    stop_reason: Option<String>,
    metrics: Option<StepMetrics>,
    #[serde(default)]
    extensions: Object,
}

#[derive(Debug, Deserialize)]
struct ContentPart {
    r#type: String,
}

#[derive(Debug, Deserialize)]
struct Action {
    /// "tool" when unset.
    r#type: Option<String>,
    /// The usage of an LLM call the action made itself.
    metrics: Option<StepMetrics>,
}

/// Token counts are floats because JSON Schema's integers include 1.0.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct StepMetrics {
    input_tokens: Option<f64>,
    output_tokens: Option<f64>,
    cache_read_tokens: Option<f64>,
    cache_write_tokens: Option<f64>,
    reasoning_tokens: Option<f64>,
    cost_usd: Option<f64>,
    duration_ms: Option<f64>,
}

impl AtifTrajectoriesDocument {
    /// Reads a document, saying where it isn't one.
    pub fn parse(atif: &Value) -> Result<AtifTrajectoriesDocument> {
        if atif.is_null() {
            bail!("the runner returned no ATIF document");
        }
        // An ATIF v1 trajectory has its version at the top, and a v2 document
        // in its meta.
        let version = atif.get("schema_version").or_else(|| atif.pointer("/meta/schema_version"));
        let version = version.and_then(Value::as_str);
        let later = version.is_some_and(is_later_v2);
        if let Some(version) = version.filter(|v| *v != ATIF_VERSION && !later) {
            let hint = if version.starts_with("ATIF-v1.") {
                ": upgrade it, e.g. with upgrade_v1() from the atif package"
            } else {
                ""
            };
            bail!("the ATIF document is {version}, but eac reads ATIF v2{hint}");
        }
        let kind = atif.pointer("/meta/document_type").and_then(Value::as_str);
        if let Some(kind) = kind.filter(|k| *k != "trajectories") {
            bail!("the ATIF document is an {kind} document, but eac reads trajectories: consolidate it first, e.g. with consolidate() from the atif package");
        }
        // ATIF's schemas allow no fields or values but their own, so they'd
        // reject what a later minor version adds.
        if !later {
            let (schemas, schema) = &*SCHEMAS;
            if let Err(e) = schemas.validate(atif, *schema) {
                bail!("the ATIF document isn't valid: {}", describe(&e));
            }
        }
        let t = AtifTrajectoriesDocument::deserialize(atif)
            .map_err(|e| anyhow!("the ATIF document isn't valid: {e}"))?;
        t.check_usage().map_err(|e| anyhow!("the ATIF document isn't valid: {e:#}"))?;
        Ok(t)
    }

    /// ATIF counts cached tokens in the input and reasoning tokens in the
    /// output, which its schemas can't check, and the totals eac adds up rely
    /// on it.
    fn check_usage(&self) -> Result<()> {
        for (i, t) in self.trajectories.iter().enumerate() {
            for (j, step) in t.steps.iter().enumerate() {
                let at = format!("trajectories[{i}].steps[{j}]");
                check_usage(&step.metrics, &format!("{at}.metrics"))?;
                for (k, action) in step.actions.iter().enumerate() {
                    check_usage(&action.metrics, &format!("{at}.actions[{k}].metrics"))?;
                }
            }
        }
        Ok(())
    }

    /// The conversation's ID: its first `session_id`.
    pub fn conversation_id(&self) -> Option<&str> {
        let sessions = self.sessions.iter().map(|s| s.session_id.as_str());
        let trajectories = self.trajectories.iter().filter_map(|t| t.session_id.as_deref());
        sessions.chain(trajectories).next()
    }

    /// The LLM usage its steps and their actions record, across its
    /// trajectories. A step copied from another trajectory was counted there,
    /// and totals like `final_metrics` aren't counted again.
    pub fn metrics(&self) -> Metrics {
        let mut m = Metrics::default();
        let steps = self.trajectories.iter().flat_map(|t| &t.steps);
        for step in steps.filter(|s| s.original_trajectory_id.is_none()) {
            m.llm_calls = m.llm_calls.saturating_add(step.llm_calls());
            add_usage(&mut m, &step.metrics);
            for action in &step.actions {
                if action.r#type.as_deref().is_none_or(|t| t == "tool") {
                    m.tool_calls += 1;
                }
                if action.metrics.is_some() {
                    m.llm_calls += 1;
                    add_usage(&mut m, &action.metrics);
                }
            }
        }
        m.total_tokens = m.input_tokens + m.output_tokens;
        m
    }
}

impl Step {
    /// The LLM calls it made, as ATIF counts them for `total_llm_calls`: one
    /// for a step with metrics or an agent step that said something or
    /// stopped, unless it came from ATIF v1 with a count of its own.
    fn llm_calls(&self) -> u64 {
        let v1 = self.extensions.get("com.harborframework.v1");
        if let Some(n) = v1.and_then(|v1| v1.get("llm_call_count")).and_then(Value::as_u64) {
            return n;
        }
        let said = self.content.iter().any(|p| p.r#type != "action");
        let replied = self.source == "agent" && (said || self.stop_reason.is_some());
        u64::from(self.metrics.is_some() || replied)
    }
}

/// Whether a version is a v2 minor version after the one eac has the schemas
/// of, like `ATIF-v2.1`.
fn is_later_v2(version: &str) -> bool {
    let minor = version.strip_prefix("ATIF-v2.").unwrap_or_default();
    !minor.is_empty() && !minor.starts_with('0') && minor.bytes().all(|b| b.is_ascii_digit())
}

fn check_usage(usage: &Option<StepMetrics>, at: &str) -> Result<()> {
    let Some(u) = usage else { return Ok(()) };
    let (input, output) = (u.input_tokens.unwrap_or(0.0), u.output_tokens.unwrap_or(0.0));
    let cached = u.cache_read_tokens.unwrap_or(0.0) + u.cache_write_tokens.unwrap_or(0.0);
    if input < cached {
        bail!("{at}: input_tokens ({input}) must include cache_read_tokens and cache_write_tokens ({cached})");
    }
    let reasoning = u.reasoning_tokens.unwrap_or(0.0);
    if output < reasoning {
        bail!("{at}: output_tokens ({output}) must include reasoning_tokens ({reasoning})");
    }
    Ok(())
}

fn add_usage(m: &mut Metrics, usage: &Option<StepMetrics>) {
    let Some(u) = usage else { return };
    m.input_tokens += u.input_tokens.unwrap_or(0.0);
    m.output_tokens += u.output_tokens.unwrap_or(0.0);
    m.cache_read_tokens += u.cache_read_tokens.unwrap_or(0.0);
    m.cache_write_tokens += u.cache_write_tokens.unwrap_or(0.0);
    m.reasoning_tokens += u.reasoning_tokens.unwrap_or(0.0);
    m.cost_usd += u.cost_usd.unwrap_or(0.0);
    m.llm_duration_seconds += u.duration_ms.unwrap_or(0.0) / 1000.0;
}

/// Where a schema error is, like `trajectories[0].steps[1].source`, and what's
/// wrong there. An error holds the errors that caused it, and this follows the
/// one that comes down to the fewest, which under a `oneOf` is the subschema
/// that came closest. A long string it quotes is cut.
fn describe(e: &ValidationError) -> String {
    let mut e = e;
    while let Some(cause) = e.causes.iter().min_by_key(|c| errors(c)) {
        e = cause;
    }
    let mut at = String::new();
    for token in &e.instance_location.tokens {
        match token {
            InstanceToken::Prop(name) if at.is_empty() => at.push_str(name),
            InstanceToken::Prop(name) => write!(at, ".{name}").unwrap(),
            InstanceToken::Item(i) => write!(at, "[{i}]").unwrap(),
        }
    }
    let quote = |s: &str| match s.char_indices().nth(80) {
        Some((cut, _)) => format!("'{}…'", &s[..cut]),
        None => format!("'{s}'"),
    };
    let message = match &e.kind {
        ErrorKind::Format { got, want, err } if got.is_string() => {
            format!("{} is not valid {want}: {err}", quote(got.as_str().unwrap_or_default()))
        }
        ErrorKind::Pattern { got, want } => {
            format!("{} does not match pattern '{want}'", quote(got))
        }
        kind => kind.to_string(),
    };
    if at.is_empty() {
        message
    } else {
        format!("{at}: {message}")
    }
}

/// How many errors an error comes down to.
fn errors(e: &ValidationError) -> usize {
    e.causes.iter().map(errors).sum::<usize>().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(trajectories: Value) -> Value {
        json!({
            "meta": {"schema_version": "ATIF-v2.0", "document_type": "trajectories"},
            "trajectories": trajectories,
        })
    }

    fn with_steps(steps: Value) -> Value {
        document(
            json!([{"trajectory_id": "t", "trajectory": {"agent": {"name": "a"}}, "steps": steps}]),
        )
    }

    #[test]
    fn metrics_add_up_steps_and_actions_across_trajectories() {
        let mut document = document(json!([
            {
                "session_id": "conv-1",
                "trajectory_id": "root",
                // Totals of its steps, which aren't counted again.
                "trajectory": {"agent": {"name": "triage"}, "final_metrics": {"total_input_tokens": 1000}},
                "steps": [
                    {"step_id": 1, "source": "user", "content": [{"type": "text", "text": "What broke?"}]},
                    {
                        "step_id": 2,
                        "source": "agent",
                        "content": [
                            {"type": "text", "text": "Let me look."},
                            {"type": "action", "action_id": "c1"},
                            {"type": "action", "action_id": "c2"},
                        ],
                        "actions": [
                            {"action_id": "c1", "name": "search", "errored": true, "error": {"message": "timed out"}},
                            // A tool that called a model itself.
                            {
                                "action_id": "c2",
                                "type": "tool",
                                "name": "summarize",
                                "metrics": {"input_tokens": 5, "output_tokens": 2, "cost_usd": 0.01},
                            },
                            // What the harness did itself, which isn't a tool call.
                            {"action_id": "h1", "type": "internal", "name": "observation"},
                        ],
                        "stop_reason": "tools",
                        "metrics": {
                            "input_tokens": 100,
                            "output_tokens": 20,
                            "cache_read_tokens": 60,
                            "cache_write_tokens": 30,
                            "reasoning_tokens": 8,
                            "cost_usd": 0.1,
                            "duration_ms": 1500,
                        },
                    },
                    // A reply without metrics is still a call.
                    {"step_id": 3, "source": "agent", "content": [{"type": "text", "text": "Checkout raises a KeyError."}]},
                ],
            },
            {
                "trajectory_id": "searcher",
                "trajectory": {"parent_trajectory_id": "root", "parent_reason": "subagent", "agent": {"name": "searcher"}},
                "steps": [{"step_id": 1, "source": "agent", "metrics": {"input_tokens": 50, "output_tokens": 5}}],
            },
            {
                "trajectory_id": "fork",
                "trajectory": {"parent_trajectory_id": "root", "parent_reason": "fork", "agent": {"name": "triage"}},
                // Copied from the root, which counted it.
                "steps": [{"step_id": 1, "original_trajectory_id": "root", "source": "agent", "metrics": {"input_tokens": 999}}],
            },
        ]));
        // The document's own fields aren't ATIF's, so others are kept.
        document["custom"] = json!("kept");

        let t = AtifTrajectoriesDocument::parse(&document).unwrap();
        assert_eq!(t.conversation_id(), Some("conv-1"));
        let m = t.metrics();
        assert_eq!((m.input_tokens, m.output_tokens, m.total_tokens), (155.0, 27.0, 182.0));
        assert_eq!(
            (m.cache_read_tokens, m.cache_write_tokens, m.reasoning_tokens),
            (60.0, 30.0, 8.0)
        );
        assert!((m.cost_usd - 0.11).abs() < 1e-9);
        assert_eq!(m.llm_duration_seconds, 1.5);
        // Steps 2 and 3, summarize's call and the subagent's step.
        assert_eq!((m.llm_calls, m.tool_calls), (4, 2));
    }

    #[test]
    fn llm_calls_are_counted_as_atif_counts_them() {
        let calls = |step: Value| {
            AtifTrajectoriesDocument::parse(&with_steps(json!([step]))).unwrap().metrics()
        };
        // An agent step that only called tools, like a harness's dispatch.
        let dispatch = json!({"step_id": 1, "source": "agent", "content": [{"type": "action", "action_id": "c1"}], "actions": [{"action_id": "c1", "name": "f"}]});
        assert_eq!(calls(dispatch).llm_calls, 0);
        // A system step whose summary a model wrote.
        let compacted = json!({"step_id": 1, "source": "system", "compaction": {"summary": "..."}, "metrics": {"input_tokens": 9}});
        assert_eq!(calls(compacted).llm_calls, 1);
        let stopped = json!({"step_id": 1, "source": "agent", "stop_reason": "max_tokens"});
        assert_eq!(calls(stopped).llm_calls, 1);
        // An ATIF v1 step's own count.
        let upgraded = json!({"step_id": 1, "source": "agent", "extensions": {"com.harborframework.v1": {"llm_call_count": 2}}});
        assert_eq!(calls(upgraded).llm_calls, 2);
    }

    #[test]
    fn the_specs_example_adds_up_to_its_session_totals() {
        // spec/v2.0/examples/session.atif.jsonl, as the atif package loads it:
        // a run with a cancelled retry.
        let document = serde_json::from_str(include_str!("../../tests/fixtures/atif-session.json"));
        let t = AtifTrajectoriesDocument::parse(&document.unwrap()).unwrap();
        assert_eq!(t.conversation_id(), Some("sess-1"));
        // The session's final_metrics count the retry too.
        let m = t.metrics();
        assert_eq!((m.input_tokens, m.output_tokens, m.cache_read_tokens), (3800.0, 75.0, 3400.0));
        assert_eq!((m.llm_calls, m.tool_calls), (3, 1));
        assert!((m.cost_usd - 0.0023).abs() < 1e-9);
    }

    #[test]
    fn a_document_that_isnt_valid_says_where() {
        let error =
            |document: Value| AtifTrajectoriesDocument::parse(&document).unwrap_err().to_string();
        for (step, says) in [
            (
                json!({"step_id": 1, "source": "agent", "start_time": "yesterday"}),
                "trajectories[0].steps[0].start_time: 'yesterday' is not valid date-time: less than 20 characters long",
            ),
            (
                json!({"step_id": 1, "source": "bot"}),
                "trajectories[0].steps[0].source: value must be one of 'system', 'user', 'agent'",
            ),
            (
                json!({"step_id": 1, "source": "user", "content": [{"text": "hi"}]}),
                "trajectories[0].steps[0].content[0]: missing properties 'type'",
            ),
            // A part is one of several kinds, by its type, and needs what its kind has.
            (
                json!({"step_id": 1, "source": "user", "content": [{"type": "text"}]}),
                "trajectories[0].steps[0].content[0]: missing properties 'text'",
            ),
            (
                json!({"step_id": 1, "source": "user", "content": [{"type": "image"}]}),
                "trajectories[0].steps[0].content[0]: missing properties 'source'",
            ),
            (
                json!({"step_id": 1, "source": "agent", "actions": [{"action_id": "c1", "name": "f", "arguments": "{}"}]}),
                "trajectories[0].steps[0].actions[0].arguments: want object, but got string",
            ),
            // Data of a document's own goes in extensions.
            (
                json!({"step_id": 1, "source": "agent", "custom": 1}),
                "trajectories[0].steps[0]: additionalProperties 'custom' not allowed",
            ),
            (
                json!({"step_id": 1, "source": "agent", "metrics": {"input_tokens": 50, "cache_read_tokens": 1000}}),
                "trajectories[0].steps[0].metrics: input_tokens (50) must include cache_read_tokens and cache_write_tokens (1000)",
            ),
            (
                json!({"step_id": 1, "source": "agent", "actions": [{"action_id": "c1", "name": "f", "metrics": {"output_tokens": 5, "reasoning_tokens": 8}}]}),
                "trajectories[0].steps[0].actions[0].metrics: output_tokens (5) must include reasoning_tokens (8)",
            ),
        ] {
            let e = error(with_steps(json!([step])));
            assert_eq!(e, format!("the ATIF document isn't valid: {says}"));
        }

        let e = error(document(json!([{"trajectory_id": "t", "trajectory": {}, "steps": []}])));
        assert!(e.ends_with("trajectories[0].trajectory: missing properties 'agent'"), "{e}");
        let e = error(
            json!({"meta": {"schema_version": "ATIF-v2.0", "document_type": "trajectories"}}),
        );
        assert_eq!(e, "the ATIF document isn't valid: missing properties 'trajectories'");
        // A long value is cut.
        let long = json!({"step_id": 1, "source": "user", "start_time": "x".repeat(500)});
        let e = error(with_steps(json!([long])));
        assert!(e.contains("xxx…' is not valid date-time") && e.len() < 300, "{e}");

        let mut events = document(json!([]));
        events["meta"]["document_type"] = json!("events");
        assert!(error(events).contains(
            "the ATIF document is an events document, but eac reads trajectories: consolidate it first"
        ));
        let mut v3 = document(json!([]));
        v3["meta"]["schema_version"] = json!("ATIF-v3.0");
        assert_eq!(error(v3), "the ATIF document is ATIF-v3.0, but eac reads ATIF v2");
        let v1 = json!({"schema_version": "ATIF-v1.8", "agent": {"name": "a", "version": "1"}, "steps": []});
        assert!(error(v1)
            .starts_with("the ATIF document is ATIF-v1.8, but eac reads ATIF v2: upgrade it"));
        assert_eq!(error(Value::Null), "the runner returned no ATIF document");
    }

    #[test]
    fn a_later_v2_minor_version_is_read_with_what_it_adds() {
        let step = json!({
            "step_id": 1,
            "source": "agent",
            "content": [{"type": "text", "text": "hi"}, {"type": "hologram", "id": "h1"}],
            "metrics": {"input_tokens": 10, "output_tokens": 2, "carbon_grams": 0.1},
            "mood": "curious",
        });
        let mut later = with_steps(json!([step]));
        later["meta"]["schema_version"] = json!("ATIF-v2.12");
        let m = AtifTrajectoriesDocument::parse(&later).unwrap().metrics();
        assert_eq!((m.input_tokens, m.llm_calls), (10.0, 1));
        // What eac reads is still checked.
        later["trajectories"][0]["steps"][0]["metrics"]["cache_read_tokens"] = json!(50);
        let e = AtifTrajectoriesDocument::parse(&later).unwrap_err().to_string();
        assert!(
            e.ends_with(
                "input_tokens (10) must include cache_read_tokens and cache_write_tokens (50)"
            ),
            "{e}"
        );
        later["trajectories"][0]["steps"][0]["metrics"]["cache_read_tokens"] = json!(0);
        let mut error = |version: &str| {
            later["meta"]["schema_version"] = json!(version);
            AtifTrajectoriesDocument::parse(&later).unwrap_err().to_string()
        };
        // ATIF v2.0's schemas still check a v2.0 document.
        assert!(error("ATIF-v2.0").contains("not allowed"));
        for version in ["ATIF-v2.01", "ATIF-v2.", "ATIF-v2.x", "ATIF-v3.0"] {
            assert!(error(version).ends_with("but eac reads ATIF v2"), "{version}");
        }
    }

    #[test]
    fn the_protocols_schema_refers_to_atifs() {
        let schema =
            AtifTrajectoriesDocument::json_schema(&mut SchemaGenerator::default()).to_value();
        let step = &schema["properties"]["trajectories"]["items"]["properties"]["steps"]["items"];
        assert_eq!(step["$ref"], "atif/atif-record.schema.json#/$defs/Step");
    }
}
