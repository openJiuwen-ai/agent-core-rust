//! `WriteMode` / `WriteResult` — the port of
//! `openjiuwen/core/memory/lite/conflict_types.py`.
//!
//! The coding-memory write path's return value: what a `memory_write` tool call
//! did, whether a duplicate/conflict was noticed, and the note or error to show
//! the model. [`WriteResult::to_dict`] is the tool-response shape — its **key
//! order and omission rules are part of the contract** the model sees, so the
//! method is hand-written rather than derived.
//!
//! # Divergences (documented)
//!
//! 1. **`WriteMode` is a plain enum**, with [`WriteMode::as_str`] carrying the
//!    wire spelling (`"create"` / `"append"` / `"skip"`). Upstream's `Enum`
//!    with string values has no serde analogue that keeps `.value` a method.
//! 2. **The `type` field is `type_`.** `type` is a Rust keyword; the JSON key
//!    stays `"type"` because [`WriteResult::to_dict`] writes it by hand.
//! 3. **`to_dict` mirrors Python truthiness, not `Option` presence.** Upstream
//!    guards each optional key with `if self.type:` — an empty string is
//!    falsy and therefore omitted — so the port filters on `!is_empty()` too.
//!    A derived `Serialize` would emit nulls instead; hence hand-written.
//! 4. **The key order is preserved.** Upstream builds the dict in source order
//!    (`success`, `path`, `mode`, `type`, `conflict_detected`,
//!    `conflicting_files`, `note`, `error`); `serde_json` is built with
//!    `preserve_order`, so the hand-written method reproduces it.
//! 5. **[`WriteResult::new`] + `Default` replace the positional dataclass
//!    constructor.** Upstream's required `(success, path, mode)` are the
//!    constructor's arguments; `Default` fills the optional tail. `Default`'s
//!    `mode` is [`WriteMode::Create`], the first variant.

use serde_json::{Map, Value};

/// Python `WriteMode` (`conflict_types.py:11`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WriteMode {
    /// `CREATE = "create"` — a new file was written.
    #[default]
    Create,
    /// `APPEND = "append"` — the content was appended to an existing file.
    Append,
    /// `SKIP = "skip"` — the write was redundant and was skipped.
    Skip,
}

impl WriteMode {
    /// The enum's `value` (`conflict_types.py:14-16`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Append => "append",
            Self::Skip => "skip",
        }
    }
}

/// Python `WriteResult` (`conflict_types.py:20`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteResult {
    /// `success`.
    pub success: bool,
    /// `path` — the file the operation touched.
    pub path: String,
    /// `mode`.
    pub mode: WriteMode,
    /// `conflict_detected`, default `False`.
    pub conflict_detected: bool,
    /// `conflicting_files`, default `[]`.
    pub conflicting_files: Vec<String>,
    /// `note`, default `None`.
    pub note: Option<String>,
    /// `error`, default `None`.
    pub error: Option<String>,
    /// `type`, default `None` (divergence 2).
    pub type_: Option<String>,
}

impl WriteResult {
    /// The positional half of upstream's constructor; the rest is
    /// [`Default`] (divergence 5).
    pub fn new(success: bool, path: impl Into<String>, mode: WriteMode) -> Self {
        Self {
            success,
            path: path.into(),
            mode,
            ..Default::default()
        }
    }

    /// `to_dict` (`conflict_types.py:39`) — the tool-response payload
    /// (divergences 3, 4).
    pub fn to_dict(&self) -> Value {
        let mut result = Map::new();
        result.insert("success".to_string(), Value::Bool(self.success));
        result.insert("path".to_string(), Value::from(self.path.clone()));
        result.insert("mode".to_string(), Value::from(self.mode.as_str()));
        if let Some(kind) = non_empty(self.type_.as_deref()) {
            result.insert("type".to_string(), Value::from(kind));
        }
        if self.conflict_detected {
            result.insert("conflict_detected".to_string(), Value::Bool(true));
            result.insert(
                "conflicting_files".to_string(),
                Value::from(self.conflicting_files.clone()),
            );
        }
        if let Some(note) = non_empty(self.note.as_deref()) {
            result.insert("note".to_string(), Value::from(note));
        }
        if let Some(error) = non_empty(self.error.as_deref()) {
            result.insert("error".to_string(), Value::from(error));
        }
        Value::Object(result)
    }
}

/// Python's `if x:` on a `str | None` (divergence 3).
fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(value: &Value) -> Vec<String> {
        value.as_object().expect("object").keys().cloned().collect()
    }

    #[test]
    fn the_minimal_result_has_only_the_three_required_keys() {
        // conflict_types.py:40-44 — success/path/mode are unconditional.
        let result = WriteResult::new(true, "memory/a.md", WriteMode::Create);
        assert_eq!(
            result.to_dict(),
            json!({"success": true, "path": "memory/a.md", "mode": "create"})
        );
    }

    #[test]
    fn the_key_order_is_upstreams() {
        // conflict_types.py:45-54 — type, then the conflict pair, then
        // note, then error.
        let mut result = WriteResult::new(false, "memory/a.md", WriteMode::Skip);
        result.type_ = Some("feedback".to_string());
        result.conflict_detected = true;
        result.conflicting_files = vec!["memory/b.md".to_string()];
        result.note = Some("kept the existing file".to_string());
        result.error = Some("boom".to_string());

        assert_eq!(
            keys(&result.to_dict()),
            vec![
                "success",
                "path",
                "mode",
                "type",
                "conflict_detected",
                "conflicting_files",
                "note",
                "error",
            ]
        );
        assert_eq!(result.to_dict()["type"], json!("feedback"));
        assert_eq!(
            result.to_dict()["conflicting_files"],
            json!(["memory/b.md"])
        );
    }

    #[test]
    fn conflicts_are_only_reported_when_detected() {
        // conflict_types.py:47 — `if self.conflict_detected:` gates both keys,
        // so a file list without the flag is dropped.
        let mut result = WriteResult::new(false, "memory/a.md", WriteMode::Skip);
        result.conflicting_files = vec!["memory/b.md".to_string()];
        let dict = result.to_dict();
        assert!(dict.get("conflict_detected").is_none());
        assert!(dict.get("conflicting_files").is_none());
    }

    #[test]
    fn empty_optionals_are_omitted_not_nulled() {
        // conflict_types.py:45,49,51 — `if self.type:` / `if self.note:` /
        // `if self.error:` treat "" as falsy (divergence 3).
        let mut result = WriteResult::new(true, "memory/a.md", WriteMode::Append);
        result.type_ = Some(String::new());
        result.note = Some(String::new());
        result.error = Some(String::new());
        assert_eq!(
            result.to_dict(),
            json!({"success": true, "path": "memory/a.md", "mode": "append"})
        );
    }

    #[test]
    fn the_mode_wire_spellings_match_the_enum_values() {
        // conflict_types.py:14-16.
        assert_eq!(WriteMode::Create.as_str(), "create");
        assert_eq!(WriteMode::Append.as_str(), "append");
        assert_eq!(WriteMode::Skip.as_str(), "skip");
        assert_eq!(WriteMode::default(), WriteMode::Create);
    }
}
