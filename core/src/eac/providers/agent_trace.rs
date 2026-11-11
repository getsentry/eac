//! Agent trace providers, which fetch the trace of a case's agent run for its
//! judges.

use anyhow::Result;

use super::processes::{on, Providers};
use crate::eac::{Dataset, Output, ProviderKind, Run, TraceFile};
use crate::schema::{AgentTraceFetchParams, AgentTraceFetchResult, Mode};
use crate::worker::Interrupted;

impl Providers {
    /// The case's agent trace, from the run's files or the first agent trace
    /// provider that has one. None without a provider, a conversation id or
    /// an output; a failed fetch is a warning, since judges can still run
    /// without it.
    pub fn trace(
        &mut self,
        run: &Run,
        mode: Mode,
        d: &Dataset,
        case: &str,
        out: &Output,
    ) -> Result<Option<TraceFile>> {
        let providers = on(self.cfg.providers(ProviderKind::AgentTrace, mode, &d.name));
        if providers.is_empty() {
            return Ok(None);
        }
        let Some(conversation_id) = &out.conversation_id else {
            return Ok(None);
        };
        if out.output.is_none() {
            return Ok(None);
        }
        if let Some(trace) = run.read_trace(&d.name, case) {
            return Ok(Some(trace));
        }
        for p in &providers {
            let params = AgentTraceFetchParams {
                conversation_id,
                dataset: &d.name,
                agent: d.agent.as_deref(),
                case,
                started_at: out.started_at,
                ended_at: out.ended_at,
            };
            match self.call::<AgentTraceFetchResult>(p, "agent_trace.fetch", params) {
                Ok(res) if res.trace.is_null() => {}
                Ok(res) => {
                    let trace = TraceFile {
                        conversation_id: conversation_id.clone(),
                        trace: res.trace,
                        metrics: res.metrics,
                    };
                    run.write_trace(&d.name, case, &trace)?;
                    return Ok(Some(trace));
                }
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => warning!(
                    "fetching the trace for {}/{case} from {}: {e:#}",
                    d.name,
                    p.label()
                ),
            }
        }
        detail!("no trace for {}/{case}", d.name);
        Ok(None)
    }
}
