mod json_tests;
mod toml_tests;

use serde::{Deserialize, Serialize};

use crate::config::CURRENT_SCHEMA_VERSION;

fn default_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SampleConfig {
    #[serde(default = "default_version")]
    schema_version: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    items: Vec<SampleItem>,
}

impl Default for SampleConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            name: String::new(),
            items: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SampleItem {
    id: String,
}
