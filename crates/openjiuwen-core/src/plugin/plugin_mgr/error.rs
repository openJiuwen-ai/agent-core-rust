use std::path::PathBuf;

use super::super::plugin_sdk::PluginKind;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("failed to read plugin config {path:?}: {source}")]
    ReadConfig {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse plugin config: {0}")]
    ParseConfig(#[from] serde_json::Error),
    #[error("slot `{slot}` references unknown category")]
    UnknownCategory { slot: String },
    #[error("slot `{slot}` references unknown plugin `{name}`")]
    UnknownInstall { slot: String, name: String },
    #[error("plugin {name:?} reports kind {actual:?}, slot expects {expected:?}")]
    WrongType {
        slot: String,
        name: String,
        expected: PluginKind,
        actual: PluginKind,
    },
    #[error("failed to load shared library {path:?}: {source}")]
    LoadLibrary {
        path: PathBuf,
        #[source]
        source: libloading::Error,
    },
    #[error("plugin {name:?} missing `plugin_entry`: {source}")]
    MissingEntry {
        name: String,
        #[source]
        source: libloading::Error,
    },
    #[error("plugin {name:?} returned null handle")]
    NullHandle { name: String },
    #[error("plugin {name:?} ABI {got}, host expects {expected}")]
    AbiMismatch {
        name: String,
        got: u32,
        expected: u32,
    },
    #[error("plugin {name:?} reports unknown kind {kind}")]
    UnknownKind { name: String, kind: u32 },
    #[error("plugin {name:?} call `{op}` failed with status {status}")]
    PluginCall {
        name: String,
        op: &'static str,
        status: i32,
    },
    #[error("plugin {name:?} returned null output from `{op}`")]
    NullOutput { name: String, op: &'static str },
    #[error("plugin {name:?} returned non-UTF-8 output from `{op}`")]
    NonUtf8 { name: String, op: &'static str },
    #[error("input contains interior NUL byte")]
    InputHasNul(#[from] std::ffi::NulError),
    #[error("slot `{slot}` is not activated")]
    SlotNotActive { slot: String },
    #[error("slot `{slot}` is builtin; use create_builtin_instance")]
    BuiltinSlot { slot: String },
    #[error("slot `{slot}` is external; use create_plugin_instance")]
    ExternalSlot { slot: String },
    #[error("builtin plugin `{name}` is not registered")]
    UnregisteredBuiltin { name: String },
    #[error("internal error: {0}")]
    Internal(String),
}
