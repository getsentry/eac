//! The project's config: eac.yml, which marks the project root and holds what
//! every dataset shares, and the dataset.yml in each dataset's folder.
//! `Config::load` reads and checks them all.

mod dataset_yml;
mod eac_yml;
mod env;
mod loader;
mod paths;
mod project;
mod provider;
mod runtime;

pub use dataset_yml::{Comparison, OfflineDataset, OnlineDataset, Sharding};
pub use project::{Config, CONFIG_FILE, DATASET_FILE};
pub use provider::{Provider, ProviderKind};
