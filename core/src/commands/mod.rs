//! What each command does. `cli` parses the command line and calls these.

mod catalog;
mod compare;
mod list;
mod offline;
mod online;
mod runs;
mod schema;
mod upload;

pub use self::catalog::catalog;
pub use self::compare::compare;
pub use self::list::list;
pub use self::offline::{execute, judge, prune, run, seed, shards, teardown};
pub use self::online::{online_judge, OnlineWindow};
pub use self::runs::FailedRun;
pub use self::schema::schema;
pub use self::upload::upload;
