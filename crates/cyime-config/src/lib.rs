//! Configuration store, migrations, patch engine and searchable settings catalog.

pub mod catalog;
pub mod migrate;
pub mod patch;
pub mod store;

pub use catalog::{metadata, metadata_for, SearchHit, SettingMeta, SettingsCatalog};
pub use cyime_protocol::paths::XdgPaths;
pub use cyime_protocol::Config;
pub use patch::apply_patch;
pub use store::{load_from_path, to_toml, ConfigStore};

use serde_json::Value;
use std::collections::BTreeMap;

pub type ConfigPatchMap = BTreeMap<String, Value>;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error: {0}")]
    Parse(String),
    #[error("TOML serialize error: {0}")]
    Serialize(String),
    #[error("invalid configuration: {0}")]
    Validation(String),
    #[error("invalid patch: {0}")]
    Patch(String),
}
