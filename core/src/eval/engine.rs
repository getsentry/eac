use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use super::report::{self, first_line};
use super::results::{case_result, run_result};
use super::{
    aggregate, read_seed_cache, seed_id, status_for, write_seed_cache, Config, Dataset,
    DatasetDefinition, Manifest, Output, Run, RunResult, Scored, SeedEntry, Seeds, Status,
    Summary, TraceFile, Window, CONFIG_FILE,
};
use crate::schema::{
    capability, ArgsValidateParams, ArgsValidateResult, Case, CaseExecuteParams, CaseExecuteResult,
    CaseJudgeParams, CaseJudgeResult, DiscoverParams, DiscoverResult, Handle, Mode, Object,
    OfflineInfo, OnlineFetchParams, OnlineFetchResult, OnlineInfo, OnlineJudgeParams, Record, Seed,
    SeedSetupParams, SeedSetupResult, SeedStoreGetResult, SeedStoreListParams, SeedStoreListResult,
    SeedStoreParams, SeedTeardownParams, TraceFetchParams, TraceFetchResult, UploadParams,
    UploadResult,
};
use crate::worker::{Interrupted, Worker};

/// A dataset file as its worker described it, before any case selection.
#[derive(Clone, Debug)]
pub struct Discovered {
    pub path: String,
    pub runtime: String,
    pub name: String,
    pub agent: Option<String>,
    pub offline: Option<OfflineInfo>,
    pub online: Option<OnlineInfo>,
    /// JSON Schema of each judge's --judge-args, by judge name.
    pub judge_args_schemas: BTreeMap<String, Value>,
}

impl Discovered {
    pub fn to_dataset(&self, cases: Vec<Case>) -> Dataset {
        Dataset {
            path: self.path.clone(),
            runtime: self.runtime.clone(),
            name: self.name.clone(),
            agent: self.agent.clone(),
            args: Object::new(),
            judges: vec![],
            judge_args: Object::new(),
            cases,
        }
    }

    pub fn file_name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

/// Who handles a call: a runtime's SDK worker or a named plugin.
#[derive(Clone, Copy)]
enum Target<'a> {
    Runtime(&'a str),
    Plugin(&'a str),
}

/// Runs the phases. It starts each worker and plugin on first use and reuses
/// it; dropping the engine closes them.
pub struct Engine {
    cancel: &'static AtomicBool,
    cfg: Config,
    workers: HashMap<String, Worker>,
}

impl Engine {
    pub fn new(cfg: Config, cancel: &'static AtomicBool) -> Engine {
        Engine {
            cancel,
            cfg,
            workers: HashMap::new(),
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    fn process(&mut self, target: Target) -> Result<&mut Worker> {
        let key = match target {
            Target::Runtime(runtime) => runtime.to_string(),
            Target::Plugin(name) => format!("plugin:{name}"),
        };
        match self.workers.entry(key) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let (label, cmd) = match target {
                    Target::Runtime(runtime) => (
                        format!("{runtime} worker"),
                        self.cfg.worker_command(runtime)?,
                    ),
                    Target::Plugin(name) => {
                        (format!("{name} plugin"), self.cfg.plugin_command(name)?)
                    }
                };
                detail!("starting {label}");
                let worker =
                    Worker::spawn(&label, cmd, &self.cfg.root, report::worker_log, self.cancel)?;
                Ok(e.insert(worker))
            }
        }
    }

    fn call<T: DeserializeOwned + Default>(
        &mut self,
        target: Target,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        let cancel = self.cancel;
        if let Target::Plugin(name) = target {
            self.require(name, required_capability(method))?;
        }
        self.process(target)?.call(cancel, method, params)
    }

    /// Starts plugin if needed and fails unless it declared capability.
    fn require(&mut self, plugin: &str, capability: &str) -> Result<()> {
        let worker = self.process(Target::Plugin(plugin))?;
        if !worker.capabilities().iter().any(|c| c == capability) {
            let declared = worker.capabilities().join(", ");
            let declared = if declared.is_empty() {
                "nothing".to_string()
            } else {
                declared
            };
            bail!(
                "{} doesn't provide {capability}; it declares {declared}",
                worker.label()
            );
        }
        Ok(())
    }

    /// Fails fast on misconfigured plugins rather than midway through a run.
    pub fn check_plugins(&mut self, uploading: bool) -> Result<()> {
        let cfg = self.cfg.clone();
        if let Some(name) = &cfg.agent_trace_provider {
            self.require(name, capability::TRACES)?;
        }
        if let Some(name) = &cfg.seed_store {
            self.require(name, capability::SEED_STORE)?;
        }
        if uploading {
            for name in &cfg.upload {
                self.require(name, capability::UPLOAD)?;
            }
        }
        Ok(())
    }

    fn check_interrupted(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Interrupted.into());
        }
        Ok(())
    }

    /// Imports each dataset file. It is the only call that reads the
    /// datasets' code; the rest work from the manifest.
    pub fn discover(&mut self, datasets: &[DatasetDefinition]) -> Result<Vec<Discovered>> {
        let mut found: Vec<Discovered> = Vec::new();
        for d in datasets {
            let path = &d.path;
            let runtime = d.runtime.as_str();
            let res: DiscoverResult = self
                .call(
                    Target::Runtime(runtime),
                    "discover",
                    DiscoverParams { path },
                )
                .with_context(|| format!("discovering {path}"))?;
            if res.name != d.name {
                bail!(
                    "{path} defines a dataset named {:?}, but {CONFIG_FILE} names it {:?}",
                    res.name,
                    d.name
                );
            }
            found.push(Discovered {
                path: path.clone(),
                runtime: runtime.to_string(),
                name: res.name,
                agent: res.agent,
                offline: res.offline,
                online: res.online,
                judge_args_schemas: res.judge_args_schemas,
            });
        }
        Ok(found)
    }

    /// Has the dataset's SDK check args and judge args before any work
    /// starts, and stores the args with the runner's defaults filled in.
    pub fn validate_args(&mut self, d: &mut Dataset, mode: Mode, args: &Object) -> Result<()> {
        let params = ArgsValidateParams {
            dataset: &d.path,
            mode,
            args,
            judges: &d.judges,
            judge_args: &d.judge_args,
        };
        let res: ArgsValidateResult = self
            .call(Target::Runtime(&d.runtime), "args.validate", params)
            .with_context(|| format!("invalid --args or --judge-args for {}", d.name))?;
        d.args = res.args.unwrap_or_else(|| args.clone());
        Ok(())
    }

    /// Sets up each distinct fixture once. Cached seeds come from the seed
    /// cache, then the seed store, before being set up afresh.
    pub fn seed(&mut self, m: &Manifest) -> Result<Seeds> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_seed_cache(&artifacts)?;
        let mut out = Seeds::default();
        for d in &m.datasets {
            for seed in d.cases.iter().flat_map(|c| &c.seeds) {
                let id = seed_id(&d.runtime, seed);
                if out.seeds.contains_key(&id) {
                    continue;
                }
                let short: String = seed.key.chars().take(8).collect();
                if seed.cache {
                    if let Some(entry) = cache.seeds.get(&id) {
                        info!("{} ({short}) cached", seed.name);
                        out.seeds.insert(id, entry.clone());
                        continue;
                    }
                    if let Some(handle) = self.store_get(&d.name, seed)? {
                        info!("{} ({short}) from the seed store", seed.name);
                        let entry = new_entry(d, seed, handle);
                        cache.seeds.insert(id.clone(), entry.clone());
                        write_seed_cache(&artifacts, &cache)?;
                        out.seeds.insert(id, entry);
                        continue;
                    }
                }

                info!(
                    "{} ({short}){}",
                    seed.name,
                    if seed.cache { "" } else { " uncached" }
                );
                let params = SeedSetupParams {
                    dataset: &d.path,
                    seed,
                };
                let res = self.call::<SeedSetupResult>(
                    seed_target(&d.runtime, seed),
                    "seed.setup",
                    params,
                );
                let res = match res {
                    Ok(res) => res,
                    Err(e) => {
                        // Don't leak what this run already set up.
                        let fresh: Vec<SeedEntry> =
                            out.seeds.values().filter(|e| !e.cached).cloned().collect();
                        let _ = self.teardown(&fresh);
                        return Err(e.context(format!("seeding {}", seed.name)));
                    }
                };
                let entry = new_entry(d, seed, res.handle);
                if seed.cache {
                    // Saved straight away, so a later failure can't lose track of it.
                    cache.seeds.insert(id.clone(), entry.clone());
                    write_seed_cache(&artifacts, &cache)?;
                    self.store_put(&entry);
                }
                out.seeds.insert(id, entry);
            }
        }
        if out.seeds.is_empty() {
            detail!("no seeds");
        }
        Ok(out)
    }

    fn store_get(&mut self, dataset: &str, seed: &Seed) -> Result<Option<Handle>> {
        let Some(store) = self.cfg.seed_store.clone() else {
            return Ok(None);
        };
        let params = SeedStoreParams {
            dataset,
            seed,
            handle: None,
        };
        match self.call::<SeedStoreGetResult>(Target::Plugin(&store), "seed_store.get", params) {
            Ok(res) => Ok(res.handle),
            Err(e) if e.is::<Interrupted>() => Err(e),
            Err(e) => {
                warning!("reading {} from the seed store: {e:#}", seed.name);
                Ok(None)
            }
        }
    }

    fn store_put(&mut self, entry: &SeedEntry) {
        let Some(store) = self.cfg.seed_store.clone() else {
            return;
        };
        let params = SeedStoreParams {
            dataset: &entry.dataset,
            seed: &entry.seed,
            handle: Some(&entry.handle),
        };
        if let Err(e) = self.call::<Value>(Target::Plugin(&store), "seed_store.put", params) {
            warning!("saving {} to the seed store: {e:#}", entry.seed.name);
        }
    }

    /// The seed store's seeds, as entries the CLI can tear down. Seeds of a
    /// dataset eac.yml no longer defines are left alone.
    fn store_list(&mut self) -> Result<Vec<SeedEntry>> {
        let Some(store) = self.cfg.seed_store.clone() else {
            return Ok(vec![]);
        };
        let res: SeedStoreListResult = self
            .call(
                Target::Plugin(&store),
                "seed_store.list",
                SeedStoreListParams {},
            )
            .context("listing the seed store")?;
        let mut entries = Vec::new();
        for stored in res.seeds {
            let Some(d) = self.cfg.datasets.iter().find(|d| d.name == stored.dataset) else {
                warning!(
                    "the seed store has {} for dataset {:?}, which {CONFIG_FILE} doesn't define; leaving it",
                    stored.seed.name,
                    stored.dataset
                );
                continue;
            };
            entries.push(SeedEntry {
                runtime: d.runtime.clone(),
                dataset_path: d.path.clone(),
                dataset: stored.dataset,
                seed: stored.seed,
                handle: stored.handle,
                cached: true,
            });
        }
        Ok(entries)
    }

    /// Best effort: one failure does not stop the rest.
    pub fn teardown<'a>(&mut self, entries: impl IntoIterator<Item = &'a SeedEntry>) -> Result<()> {
        let mut first_err = None;
        for entry in entries {
            match self.teardown_one(entry) {
                Ok(()) => detail!("tore down {}", entry.seed.name),
                Err(e) => {
                    warning!("tearing down {}: {e:#}", entry.seed.name);
                    first_err.get_or_insert(e);
                }
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    fn teardown_one(&mut self, entry: &SeedEntry) -> Result<()> {
        let params = SeedTeardownParams {
            dataset: &entry.dataset_path,
            seed: &entry.seed,
            handle: &entry.handle,
        };
        self.call::<Value>(
            seed_target(&entry.runtime, &entry.seed),
            "seed.teardown",
            params,
        )?;
        Ok(())
    }

    /// Tears down the cached seeds, from the seed cache and the seed store,
    /// whose ids aren't in `used`; every one if `used` is None. Seeds that
    /// fail to tear down stay cached. Returns how many went.
    pub fn prune(&mut self, used: Option<&HashSet<String>>) -> Result<usize> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_seed_cache(&artifacts)?;
        // The store also has seeds other machines set up.
        let mut candidates = cache.seeds.clone();
        for entry in self.store_list()? {
            candidates
                .entry(seed_id(&entry.runtime, &entry.seed))
                .or_insert(entry);
        }
        let mut first_err = None;
        let mut removed = 0;
        for (id, entry) in candidates {
            if used.is_some_and(|used| used.contains(&id)) {
                continue;
            }
            if let Err(e) = self.teardown_one(&entry) {
                warning!("tearing down {}: {e:#}", entry.seed.name);
                first_err.get_or_insert(e);
                continue;
            }
            detail!("tore down {} ({})", entry.seed.name, entry.dataset);
            cache.seeds.remove(&id);
            removed += 1;
            if let Some(store) = self.cfg.seed_store.clone() {
                let params = SeedStoreParams {
                    dataset: &entry.dataset,
                    seed: &entry.seed,
                    handle: None,
                };
                if let Err(e) =
                    self.call::<Value>(Target::Plugin(&store), "seed_store.delete", params)
                {
                    warning!("removing {} from the seed store: {e:#}", entry.seed.name);
                }
            }
        }
        write_seed_cache(&artifacts, &cache)?;
        first_err.map_or(Ok(removed), Err)
    }

    /// Runs the system under test on each case and records its raw output.
    pub fn execute(&mut self, run: &Run, m: &Manifest, seeds: &Seeds) -> Result<()> {
        for d in &m.datasets {
            for c in &d.cases {
                self.check_interrupted()?;
                let handles = handles_for(seeds, d, c, true)?;
                let conversation_id = new_conversation_id();

                let started_at = Utc::now();
                let start = Instant::now();
                let params = CaseExecuteParams {
                    dataset: &d.path,
                    case: c,
                    seeds: handles,
                    args: &d.args,
                    conversation_id: &conversation_id,
                };
                let res = self.call::<CaseExecuteResult>(
                    Target::Runtime(&d.runtime),
                    "case.execute",
                    params,
                );
                let mut out = Output {
                    dataset: d.name.clone(),
                    case: c.name.clone(),
                    input: c.input.clone(),
                    conversation_id: Some(conversation_id),
                    started_at: Some(started_at),
                    ended_at: Some(Utc::now()),
                    duration_seconds: start.elapsed().as_secs_f64(),
                    ..Default::default()
                };
                match res {
                    Ok(res) => {
                        out.output = res.output;
                        out.metrics = res.metrics;
                        if res.conversation_id.is_some() {
                            out.conversation_id = res.conversation_id;
                        }
                        detail!("{}/{} ran in {:.2}s", d.name, c.name, out.duration_seconds);
                    }
                    Err(e) if e.is::<Interrupted>() => return Err(e),
                    Err(e) => {
                        // Recorded as an error output so one bad case doesn't
                        // stop the run.
                        out.error = format!("{e:#}");
                        warning!("{}/{} errored: {}", d.name, c.name, first_line(&out.error));
                    }
                }
                run.write_output(&out)?;
            }
        }
        Ok(())
    }

    /// Pulls each dataset's production records in window and returns them as
    /// outputs, so an online run is judged like any other.
    pub fn fetch(&mut self, datasets: &mut [Dataset], window: &Window) -> Result<Vec<Output>> {
        let mut outputs = Vec::new();
        for d in datasets.iter_mut() {
            let params = OnlineFetchParams {
                dataset: &d.path,
                since: &window.since,
                until: &window.until,
                limit: window.limit,
                args: &d.args,
            };
            let res: OnlineFetchResult = self
                .call(Target::Runtime(&d.runtime), "online.fetch", params)
                .with_context(|| format!("fetching {}", d.name))?;
            info!("{:<24} {} records", d.name, res.records.len());

            d.cases = res
                .records
                .iter()
                .map(|r| Case::named(r.id.clone(), r.input.clone()))
                .collect();
            outputs.extend(res.records.into_iter().map(|r| Output {
                dataset: d.name.clone(),
                case: r.id,
                input: r.input,
                output: r.output,
                conversation_id: r.conversation_id,
                ..Default::default()
            }));
        }
        Ok(outputs)
    }

    /// Scores every recorded output in the run, handing judges the case's
    /// seeds and agent trace.
    pub fn judge(&mut self, run: &Run, m: &Manifest) -> Result<(Summary, Vec<RunResult>)> {
        let seeds = if m.online {
            Seeds::default()
        } else {
            run.read_seeds()?
        };
        let mut summary = Summary {
            run_id: run.id.clone(),
            created_at: m.created_at,
            online: m.online,
            ..Default::default()
        };
        let mut results = Vec::new();
        let start = Instant::now();

        for d in &m.datasets {
            let dataset_start = Instant::now();
            let mut rows = Vec::new();
            for c in &d.cases {
                self.check_interrupted()?;
                let out = run.read_output(&d.name, &c.name).map_err(|_| {
                    anyhow!(
                        "no recorded output for {}/{}: run 'eac offline run' first",
                        d.name,
                        c.name
                    )
                })?;
                let trace = self.trace(run, d, &c.name, &out)?;
                let conversation = trace.as_ref().map(|t| &t.trace);

                let res: Result<CaseJudgeResult> = if m.online {
                    let record = Record {
                        id: c.name.clone(),
                        conversation_id: out.conversation_id.clone(),
                        input: out.input.clone(),
                        output: out.output.clone(),
                    };
                    let params = OnlineJudgeParams {
                        dataset: &d.path,
                        record,
                        judges: &d.judges,
                        judge_args: &d.judge_args,
                        conversation,
                    };
                    self.call(Target::Runtime(&d.runtime), "online.judge", params)
                } else {
                    let params = CaseJudgeParams {
                        dataset: &d.path,
                        case: c,
                        output: &out.output,
                        error: Some(out.error.as_str()).filter(|e| !e.is_empty()),
                        seeds: handles_for(&seeds, d, c, false)?,
                        conversation,
                        judge_args: &d.judge_args,
                    };
                    self.call(Target::Runtime(&d.runtime), "case.judge", params)
                };

                let mut scored = Scored {
                    dataset: d.name.clone(),
                    case: c.name.clone(),
                    status: Status::Error,
                    scores: vec![],
                    error: out.error.clone(),
                    duration_seconds: out.duration_seconds,
                };
                match res {
                    Ok(res) => {
                        scored.status = status_for(&res.scores, &out.error);
                        scored.scores = res.scores;
                    }
                    Err(e) if e.is::<Interrupted>() => return Err(e),
                    Err(e) => {
                        if scored.error.is_empty() {
                            scored.error = format!("judge failed: {e:#}");
                        }
                    }
                }
                run.write_scored(&scored)?;
                if !m.online {
                    detail!("{}/{} judged", d.name, c.name);
                }

                summary.total += 1;
                match scored.status {
                    Status::Passed => summary.passed += 1,
                    Status::Error => summary.errors += 1,
                    Status::Failed => summary.failed += 1,
                }
                rows.push(case_result(c, &out, &scored, trace.and_then(|t| t.metrics)));
                summary.results.push(scored);
            }
            results.push(run_result(
                m,
                d,
                rows,
                dataset_start.elapsed().as_secs_f64(),
            ));
        }

        summary.duration_seconds = start.elapsed().as_secs_f64();
        if summary.online {
            summary.judges = aggregate(&run.read_scores()?);
        }
        Ok((summary, results))
    }

    /// The case's agent trace, from the run's files or the traces plugin.
    /// None without a plugin, a conversation id or an output; a failed fetch
    /// is a warning, since judges can still run without it.
    fn trace(
        &mut self,
        run: &Run,
        d: &Dataset,
        case: &str,
        out: &Output,
    ) -> Result<Option<TraceFile>> {
        let Some(plugin) = self.cfg.agent_trace_provider.clone() else {
            return Ok(None);
        };
        let Some(conversation_id) = &out.conversation_id else {
            return Ok(None);
        };
        if out.output.is_none() {
            return Ok(None);
        }
        if let Some(trace) = run.read_trace(&d.name, case) {
            return Ok(Some(trace));
        }
        let params = TraceFetchParams {
            conversation_id,
            dataset: &d.name,
            agent: d.agent.as_deref(),
            case,
            started_at: out.started_at,
            ended_at: out.ended_at,
        };
        match self.call::<TraceFetchResult>(Target::Plugin(&plugin), "trace.fetch", params) {
            Ok(res) if res.trace.is_null() => {
                detail!("no trace for {}/{case}", d.name);
                Ok(None)
            }
            Ok(res) => {
                let trace = TraceFile {
                    conversation_id: conversation_id.clone(),
                    trace: res.trace,
                    metrics: res.metrics,
                };
                run.write_trace(&d.name, case, &trace)?;
                Ok(Some(trace))
            }
            Err(e) if e.is::<Interrupted>() => Err(e),
            Err(e) => {
                warning!("fetching the trace for {}/{case}: {e:#}", d.name);
                Ok(None)
            }
        }
    }

    /// Sends the judged run to every plugin under `upload`.
    pub fn upload(
        &mut self,
        run: &Run,
        m: &Manifest,
        summary: &Summary,
        results: &[RunResult],
    ) -> Result<()> {
        for name in self.cfg.upload.clone() {
            let params = UploadParams {
                run_id: &run.id,
                run_dir: &run.dir,
                manifest: m,
                summary,
                results,
            };
            let res: UploadResult = self
                .call(Target::Plugin(&name), "run.upload", params)
                .with_context(|| format!("uploading to {name}"))?;
            match res.url {
                Some(url) => info!("{name}: {url}"),
                None => info!("uploaded to {name}"),
            }
        }
        Ok(())
    }
}

fn new_entry(d: &Dataset, seed: &Seed, handle: Handle) -> SeedEntry {
    SeedEntry {
        seed: seed.clone(),
        runtime: d.runtime.clone(),
        dataset: d.name.clone(),
        dataset_path: d.path.clone(),
        handle,
        cached: seed.cache,
    }
}

fn seed_target<'a>(runtime: &'a str, seed: &'a Seed) -> Target<'a> {
    match &seed.plugin {
        Some(plugin) => Target::Plugin(plugin),
        None => Target::Runtime(runtime),
    }
}

fn required_capability(method: &str) -> &'static str {
    match method.split('.').next() {
        Some("seed") => capability::SEEDS,
        Some("seed_store") => capability::SEED_STORE,
        Some("trace") => capability::TRACES,
        _ => capability::UPLOAD,
    }
}

/// The case's seed handles by seed name. Executing needs every one; judging
/// makes do with what the run has.
fn handles_for<'a>(
    seeds: &'a Seeds,
    d: &Dataset,
    c: &'a Case,
    required: bool,
) -> Result<BTreeMap<&'a str, &'a Handle>> {
    let mut handles = BTreeMap::new();
    for seed in &c.seeds {
        match seeds.seeds.get(&seed_id(&d.runtime, seed)) {
            Some(entry) => {
                handles.insert(seed.name.as_str(), &entry.handle);
            }
            None if required => bail!(
                "case {}/{} needs seed {:?} but it is missing from seeds.json: run 'eac offline seed' first",
                d.name,
                c.name,
                seed.name
            ),
            None => {}
        }
    }
    Ok(handles)
}

/// What the agent run should be tagged with, so its trace can be found.
fn new_conversation_id() -> String {
    format!("eval-{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}
