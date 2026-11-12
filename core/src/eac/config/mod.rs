//! Project config: eac.yml at the project root, plus a dataset.yml in each
//! dataset's folder. `Config::load` reads and checks them.

mod dataset_yml;
mod eac_yml;
mod env;
mod loader;
mod paths;
mod project;
mod provider;
mod runtime;

pub use dataset_yml::{Comparison, OfflineDataset, OnlineDataset, Sharding};
pub use env::write_env_file;
pub use project::{Config, CONFIG_FILE, DATASET_FILE, ENV_FILE};
pub use provider::{Provider, ProviderKind};
