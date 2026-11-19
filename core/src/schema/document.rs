use schemars::{JsonSchema, SchemaGenerator};
use serde_json::{json, Map, Value};

use super::*;

/// The protocol as one JSON Schema document. Every type is under `$defs`,
/// along with `WorkerMethods`, which gives each method's params and result.
pub fn document() -> Value {
    let mut m = Methods {
        params: schema_settings().for_serialize().into_generator(),
        results: schema_settings().for_deserialize().into_generator(),
        methods: Map::new(),
    };
    m.params.subschema_for::<Request<Object>>();
    m.results.subschema_for::<Ready>();
    m.results.subschema_for::<Response>();

    m.add::<DiscoverParams, DiscoverResult>(
        "discover",
        "Imports the dataset's code and describes it, with no side effects beyond the import.",
    );
    m.add::<ArgsValidateParams, ArgsValidateResult>(
        "args.validate",
        "Returns what the run's runner and judges need, before anything is set up. Return an error to reject the args.",
    );
    m.add::<SeedSetupParams, SeedSetupResult>(
        "seed.setup",
        "Sets up a seed, or loads a cached one from its own cache. eac sends each seed key once.",
    );
    m.add::<SeedTeardownParams, Value>(
        "seed.teardown",
        "Tears down a seed that seed.setup returned.",
    );
    m.add::<CaseRunParams, CaseRunResult>(
        "case.run",
        "Runs the system under test on a case and returns its raw output, unscored.",
    );
    m.add::<CaseJudgeParams, CaseJudgeResult>(
        "case.judge",
        "Scores a recorded output with the case's judges, or with the judges in params if any are named. \
         Without a saved trace, the judges may fetch one.",
    );
    m.add::<OnlineExecuteParams, OnlineExecuteResult>(
        "online.execute",
        "Returns at most limit production runs from the window, as cases with their outputs.",
    );
    m.add::<OnlineJudgeParams, CaseJudgeResult>(
        "online.judge",
        "Scores a collected case with the named online judges.",
    );
    m.add::<CredentialsCheckParams, CredentialsCheckResult>(
        "credentials.check",
        "Checks whether each credential is set up and works.",
    );
    m.add::<CredentialsLoginParams, CredentialsLoginResult>(
        "credentials.login",
        "Logs in to a credential. Sent to a worker started on the terminal, so login can prompt.",
    );

    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Worker protocol",
        "description": format!("The messages between eac and an SDK worker, protocol version {VERSION}. core/PROTOCOL.md describes each method."),
        "$defs": m.definitions(),
    })
}

/// Collects each method's schema. Params are described as eac serializes
/// them and results as it deserializes them, so the schema says exactly what
/// a worker gets and what it may send.
struct Methods {
    params: SchemaGenerator,
    results: SchemaGenerator,
    methods: Map<String, Value>,
}

impl Methods {
    fn add<P: JsonSchema, R: JsonSchema>(&mut self, name: &str, description: &str) {
        let method = json!({
            "description": description,
            "type": "object",
            "properties": {
                "params": self.params.subschema_for::<P>(),
                "result": self.results.subschema_for::<R>(),
            },
            "required": ["params", "result"],
            "additionalProperties": false,
        });
        self.methods.insert(name.to_string(), method);
    }

    /// Every type's schema, plus `WorkerMethods`: an object with a property
    /// per method. Types used in both directions, like Case, keep their result
    /// schema because it's looser and allows the nulls and missing fields eac
    /// accepts.
    fn definitions(mut self) -> Map<String, Value> {
        let required: Vec<&String> = self.methods.keys().collect();
        let worker_methods = json!({
            "description": "The methods an SDK worker answers.",
            "type": "object",
            "properties": self.methods,
            "required": required,
            "additionalProperties": false,
        });
        let mut defs = self.params.take_definitions(true);
        defs.extend(self.results.take_definitions(true));
        defs.insert("WorkerMethods".into(), worker_methods);
        defs
    }
}
