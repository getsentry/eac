//! manifest.json: what a run discovered and selected, and where it came from.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::eac::Source;
use crate::schema::{nullable, Case, DatasetRef, Mode, Object, Window};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Manifest {
    #[serde(default)]
    pub id: String,
    pub created_at: DateTime<Utc>,
    /// Judges collected production runs instead of running cases.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<ArmRef>,
    /// From --meta, passed through to results.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
    #[serde(default)]
    pub source: Source,
    pub dataset: Dataset,
}

impl Manifest {
    /// A new run of dataset. `create_run` fills in its id, time and source.
    pub fn new(dataset: Dataset, metadata: BTreeMap<String, String>) -> Manifest {
        Manifest {
            id: String::new(),
            created_at: DateTime::default(),
            online: false,
            window: None,
            comparison: None,
            metadata,
            source: Source::default(),
            dataset,
        }
    }

    pub fn mode(&self) -> Mode {
        if self.online {
            Mode::Online
        } else {
            Mode::Offline
        }
    }
}

/// Which comparison arm a run is.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ArmRef {
    pub comparison: String,
    pub arm: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Dataset {
    /// Where the dataset's code is, so later phases import the same code.
    pub code: DatasetRef,
    pub runtime: String,
    pub name: String,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Object::is_empty")]
    pub metadata: Object,
    /// --args, as given.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Object::is_empty")]
    pub args: Object,
    /// The online judges this run picked, or a comparison's judges, which
    /// replace each offline case's own. Kept so a re-judge uses the same ones.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<String>,
    /// --judge-args by judge name, kept so a re-judge uses the same ones.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Object::is_empty")]
    pub judge_args: Object,
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
}

impl Dataset {
    /// The judges the run scores with: its own, which replace each case's, or
    /// else every case's.
    pub fn used_judges(&self) -> Vec<&String> {
        if self.judges.is_empty() {
            self.cases.iter().flat_map(|c| &c.judges).collect()
        } else {
            self.judges.iter().collect()
        }
    }
}
