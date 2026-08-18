use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::PluginError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginConfig {
    pub plugins: PluginsSection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginsSection {
    #[serde(default)]
    pub installs: HashMap<String, HashMap<String, PluginInstall>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginInstall {
    #[serde(rename = "installPath", default)]
    pub install_path: Option<PathBuf>,
    pub version: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl PluginConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, PluginError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| PluginError::ReadConfig {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

/// Host runtime config: flat `plugins.<slot> = alias` map (openjiuwen style).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenJiuwenConfig {
    #[serde(default)]
    pub plugins: HashMap<String, String>,
}

impl OpenJiuwenConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, PluginError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| PluginError::ReadConfig {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

/// Host capabilities injected into trusted builtin plugins.
#[derive(Debug, Clone, Default)]
pub struct PluginHostServices {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextResult {
    pub stable_prefix: String,
    pub mutable_part: String,
    pub stable_hash: Option<String>,
}

impl ContextResult {
    pub fn full(&self) -> String {
        format!("{}{}", self.stable_prefix, self.mutable_part)
    }
}
