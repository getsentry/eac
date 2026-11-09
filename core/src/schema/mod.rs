//! The worker protocol's types, and the JSON Schema built from them.
//!
//! `npm run generate` writes `document()` to protocol.schema.json, next to
//! this file, and generates the SDKs' protocol types from it, so these Rust
//! types are the one definition of the protocol.

mod protocol;

pub use protocol::*;

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, SchemaGenerator};
use serde_json::{json, Map, Value};

/// The protocol as one JSON Schema document. Every type is under `$defs`,
/// along with `WorkerMethods` and `PluginMethods`, which give each method's
/// params and result.
pub fn document() -> Value {
    let mut s = Generators {
        params: SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator(),
        results: SchemaSettings::draft2020_12()
            .for_deserialize()
            .into_generator(),
    };
    s.params.subschema_for::<Request<Object>>();
    s.results.subschema_for::<Ready>();
    s.results.subschema_for::<Response>();

    let worker = table(
        "The methods an SDK worker answers.",
        [
            (
                "discover",
                s.method::<DiscoverParams, DiscoverResult>(
                    "Imports the dataset file and describes it, with no side effects beyond the import.",
                ),
            ),
            (
                "args.validate",
                s.method::<ArgsValidateParams, ArgsValidateResult>(
                    "Checks --args before anything is set up. Return an error to reject them.",
                ),
            ),
            (
                "seed.setup",
                s.method::<SeedSetupParams, SeedSetupResult>(
                    "Sets up a seed without a plugin. eac sends each seed key once.",
                ),
            ),
            (
                "seed.teardown",
                s.method::<SeedTeardownParams, Value>("Tears down a seed that seed.setup returned."),
            ),
            (
                "case.execute",
                s.method::<CaseExecuteParams, CaseExecuteResult>(
                    "Runs the system under test on a case and returns its raw output, unscored.",
                ),
            ),
            (
                "case.judge",
                s.method::<CaseJudgeParams, CaseJudgeResult>(
                    "Scores a recorded output with the case's judges.",
                ),
            ),
            (
                "online.fetch",
                s.method::<OnlineFetchParams, OnlineFetchResult>(
                    "Returns at most limit production records from the window.",
                ),
            ),
            (
                "online.judge",
                s.method::<OnlineJudgeParams, CaseJudgeResult>(
                    "Scores a production record with the named online judges.",
                ),
            ),
        ],
    );
    let plugin = table(
        "The methods a plugin answers, for the capabilities it declares.",
        [
            (
                "seed.setup",
                s.method::<SeedSetupParams, SeedSetupResult>(
                    "seeds: sets up a seed whose plugin is this one.",
                ),
            ),
            (
                "seed.teardown",
                s.method::<SeedTeardownParams, Value>(
                    "seeds: tears down a seed that seed.setup returned.",
                ),
            ),
            (
                "seed_store.get",
                s.method::<SeedStoreParams, SeedStoreGetResult>(
                    "seed_store: looks up a cached seed's handle, null if there is none.",
                ),
            ),
            (
                "seed_store.put",
                s.method::<SeedStoreParams, Value>("seed_store: saves a cached seed's handle."),
            ),
            (
                "seed_store.delete",
                s.method::<SeedStoreParams, Value>("seed_store: forgets a pruned seed."),
            ),
            (
                "seed_store.list",
                s.method::<SeedStoreListParams, SeedStoreListResult>(
                    "seed_store: lists every saved seed, so eac can prune the ones no case uses.",
                ),
            ),
            (
                "trace.fetch",
                s.method::<TraceFetchParams, TraceFetchResult>(
                    "traces: fetches the agent trace tagged with conversation_id.",
                ),
            ),
            (
                "run.upload",
                s.method::<UploadParams, UploadResult>("upload: sends a judged run somewhere."),
            ),
        ],
    );

    let mut defs = s.definitions();
    defs.insert("WorkerMethods".into(), worker);
    defs.insert("PluginMethods".into(), plugin);
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Worker protocol",
        "description": format!("Protocol v{VERSION}. core/PROTOCOL.md describes each method."),
        "$defs": defs,
    })
}

/// Params are described as eac serializes them and results as it deserializes
/// them, so the schema says exactly what a worker gets and what it may send.
struct Generators {
    params: SchemaGenerator,
    results: SchemaGenerator,
}

impl Generators {
    fn method<P: JsonSchema, R: JsonSchema>(&mut self, description: &str) -> Value {
        json!({
            "description": description,
            "type": "object",
            "properties": {
                "params": self.params.subschema_for::<P>(),
                "result": self.results.subschema_for::<R>(),
            },
            "required": ["params", "result"],
            "additionalProperties": false,
        })
    }

    /// Types in both directions, like Case, keep their result schema: it is
    /// the looser one, allowing the nulls and missing fields eac accepts.
    fn definitions(mut self) -> Map<String, Value> {
        let mut defs = self.params.take_definitions(true);
        defs.extend(self.results.take_definitions(true));
        defs
    }
}

/// An object with a property per method, each holding its params and result.
fn table<const N: usize>(description: &str, methods: [(&str, Value); N]) -> Value {
    let properties: Map<String, Value> = methods
        .into_iter()
        .map(|(name, method)| (name.to_string(), method))
        .collect();
    let required: Vec<&String> = properties.keys().collect();
    json!({
        "description": description,
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}
