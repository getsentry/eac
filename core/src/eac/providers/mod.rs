//! The base handling for providers: starting each one's process on first use,
//! checking it declares its kind, and calling it. Each kind's calls are in
//! its own file; `config::provider` is what eac.yml and dataset.yml say.

mod agent_trace;
mod processes;
mod result_upload;
mod seed_cache;

pub use processes::Providers;
