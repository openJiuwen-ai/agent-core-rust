//! End component — Rust port of
//! `openjiuwen/core/workflow/components/flow/end_comp.py`
//! (v0.1.19, 486 lines).
//!
//! [`End`] is the workflow's terminal node. Its batch ability (`invoke`)
//! either renders the configured `responseTemplate` into `{"response": ...}`
//! or wraps the resolved inputs as `{"output": ...}`; its three streaming
//! abilities (`stream` / `transform` / `collect`) do the same frame by frame.
//! The template path is a small concurrent state machine — [`TemplateProcessor`]
//! walks the template's segments (literals + `{{name}}` placeholders) *shared
//! by every render call*, and [`TemplateBatchProcessor`] is the batch-mode
//! rendezvous that lets the batch ability and the stream abilities ("mix"
//! mode) converge on one response.
//!
//! # Mapping
//!
//! | Python (`end_comp.py`) | Rust |
//! | --- | --- |
//! | `EndConfig` (26-35) | [`EndConfig`] |
//! | `End` (38-245) | [`End`] (+ the probe overrides at [`ComponentExecutable`]) |
//! | `End.invoke` (59-89) | [`ComponentExecutable::invoke`] |
//! | `End.stream` (91-142) | [`ComponentExecutable::stream`] |
//! | `End.transform` (144-179) | [`ComponentExecutable::transform`] |
//! | `End.collect` (181-212) | [`ComponentExecutable::collect`] |
//! | `End._render` (214-245) | `End::render` + `End::mix_render` |
//! | `TemplateProcessor` (250-444) | [`TemplateProcessor`] + [`RenderInputs`] |
//! | `TemplateBatchProcessor` (447-467) | [`TemplateBatchProcessor`] |
//! | `TemplateUtils` (470-486) | [`render_template`] / [`render_template_to_list`] |
//! | `extract_leaf_nodes` / `format_path` (dict_utils.py:45-109) | `leaf_nodes` / `format_path` |
//!
//! # Divergences from Python
//!
//! - **Concurrency primitives.** Python guards the render state with
//!   `asyncio.Lock` and hands out `asyncio.Condition` notifications, waits with
//!   `anyio.fail_after`; Rust uses a `std::sync::Mutex` over the state plus
//!   `tokio::sync::Notify` + `tokio::time::timeout`. Two consequences, both
//!   deliberate: (a) the state guard is a *std* mutex, so it can never be held
//!   across an `await` — Python's `async with self._lock` spans the `yield`s —
//!   which means two concurrent [`TemplateProcessor::render_stream`] calls may
//!   interleave *inside* a generator leaf's drain (Python cannot). The shared
//!   position still advances exactly once per segment and the frame index stays
//!   monotonic, so the emitted sequence is identical for every shape the crate
//!   exercises; the state lock being short is also what lets the sync
//!   [`ComponentExecutable::set_mix`] probe write the data-source count.
//!   (b) `Condition.notify_all` → `Notify::notify_waiters`, paired with the
//!   waiter's `Notified::enable()` (registered before the flag re-check), which
//!   closes the lost-wakeup window that bare `notify_waiters` would open.
//! - **Streaming inputs are split, not looked up in place.** Python's
//!   `get_value_by_nested_path(segment, inputs)` reaches *into* a dict whose
//!   leaves may be live `AsyncGenerator`s. Rust's [`InputValue`] cannot be
//!   walked for an owned stream, so `End::transform`/`collect` convert it once
//!   into [`RenderInputs::Stream`]: the *skeleton* (every generator leaf
//!   replaced by `null`) plus the generators keyed by their `format_path`.
//!   Lookups are then a key match or a `get_value_by_nested_path` over the
//!   skeleton. Divergence: a template variable naming an *interior* node that
//!   contains a generator resolves to the skeleton's `null`-padded container,
//!   where Python would resolve to the container holding the live generators
//!   (an already ill-defined frame); and a `[-1]`-style negative index names a
//!   stream path that the walk never produces.
//! - **`self._inputs | inputs`** (`TemplateBatchProcessor.render`, 459-462) is
//!   a Python dict union. Rust's [`RenderInputs::merge`] reproduces it for the
//!   two batch sides (object union, the passed side winning) and approximates
//!   it across shapes with a top-level overlay; a generator-vs-value collision
//!   on the same path keeps the passed side outright.
//! - **`_consume_all_iterators` runs on completion only** (362). Python's
//!   async-generator `finally` also fires on `aclose`; a dropped Rust stream
//!   skips the tail — the crate's consumers (the graph vertex, the batch
//!   renderer) always drain to the end.
//! - **`extract_leaf_nodes` is re-expressed over [`InputValue`]**
//!   (`leaf_nodes`): falsy leaves are dropped at *every* depth (Python's
//!   `if not data`, dict_utils.py:64), and the walk order is the schema's
//!   **declaration order** — [`InputValue::Map`] is insertion-ordered to
//!   match Python's dict (see [`crate::graph::executable`]).
//! - **`string.Template.safe_substitute`** (472-482) is re-implemented as a
//!   hand scanner ([`safe_substitute`]) rather than through `regex`: same
//!   `$name` / `${name}` / `$$` grammar with ASCII identifiers. Substituted
//!   values go through [`python_str`] — Python's `str()`; containers render as
//!   JSON rather than Python's single-quoted `repr`.
//! - **`render_template`'s `TypeError` guards** (475-478) are type-excluded:
//!   the Rust signature only admits a `&str` template and an object input.
//! - **`EndConfig` validation** keeps the three field-level guards
//!   (object / string / `min_length=1`) and the `responseTemplate` +
//!   `populate_by_name` spellings, but not pydantic's rendered message text;
//!   the error keeps the upstream code and the `reason` shape.
//! - **A missing render-position timeout is "no timeout".** Python passes the
//!   raw env value into `timeout if timeout > 0` (373), so an unset env is a
//!   `TypeError`; Rust reads `None` as "wait indefinitely" (the builtin config
//!   always sets 5).
//! - **`OutputSchema` frames are yielded as their wire shape** (113-114,
//!   160-161): `{"type": "end node stream", "index": i, "payload": ...}`, which
//!   the vertex's `is_output_schema_shape` passes through untouched.
//! - **`EndConfig`'s `cause`** (46) has no Rust counterpart, so the invalid-conf
//!   error carries the reason only.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_stream::stream;
use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{json, Map, Value};

use crate::common::constants::END_NODE_STREAM;
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::session::constants::{
    END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY, END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY,
};
use crate::session::node_session_api::NodeSessionApi;
use crate::session::utils::get_value_by_nested_path;
use crate::workflow::components::component::{
    ComponentComposable, ComponentExecutable, WorkflowComponent,
};

// ============================== EndConfig ==============================

/// Python `EndConfig` (end_comp.py:26-35) — the one-field pydantic model:
/// `response_template` (alias `responseTemplate`, `populate_by_name=True`)
/// with pydantic's `min_length=1` guard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndConfig {
    /// `response_template` — the `{{name}}` template every response renders.
    pub response_template: String,
}

impl EndConfig {
    /// `EndConfig.model_validate(conf)` (end_comp.py:43). `Err` carries the
    /// field-level detail the caller folds into the
    /// `COMPONENT_END_PARAM_INVALID` reason.
    pub fn from_value(conf: &Value) -> Result<Self, String> {
        let Some(object) = conf.as_object() else {
            return Err("Input should be a valid dictionary".to_string());
        };
        // pydantic: the alias wins, `populate_by_name=True` also accepts the
        // field name.
        let raw = object
            .get("responseTemplate")
            .or_else(|| object.get("response_template"));
        let Some(raw) = raw else {
            return Err("Field required: responseTemplate".to_string());
        };
        let Some(template) = raw.as_str() else {
            return Err("Input should be a valid string: responseTemplate".to_string());
        };
        if template.is_empty() {
            return Err("String should have at least 1 character: responseTemplate".to_string());
        }
        Ok(Self {
            response_template: template.to_string(),
        })
    }
}

// ============================= TemplateUtils =============================

/// Python `TemplateUtils.render_template` (end_comp.py:472-482):
/// `{{name}}` → `$name` → `string.Template.safe_substitute(**inputs)`.
///
/// Python's two `TypeError` guards are type-excluded (see the module docs).
pub fn render_template(template: &str, inputs: &Map<String, Value>) -> String {
    let lowered = template.replace("{{", "$").replace("}}", "");
    safe_substitute(&lowered, inputs)
}

/// Python `TemplateUtils.render_template_to_list` (end_comp.py:484-486):
/// `list(filter(None, re.split(r'(\{\{[^{}]+\}\})', template)))` — the literal
/// runs and the `{{name}}` placeholders, empty pieces dropped.
///
/// Hand-rolled equivalent of the split (the module docs note the missing
/// `regex`): the plain `re.split` semantics are "leftmost non-overlapping
/// match of `\{\{[^{}]+\}\}` wins", which the scan below reproduces — `{{}}`
/// (no inner character) and `{{{a}}}` (a brace inside) do not match at the
/// position tried.
pub fn render_template_to_list(template: &str) -> Vec<String> {
    let chars: Vec<char> = template.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut literal_start = 0usize;
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] == '{' && index + 1 < chars.len() && chars[index + 1] == '{' {
            // `[^{}]+`: at least one non-brace character, then `}}`.
            let mut end = index + 2;
            while end < chars.len() && chars[end] != '}' && chars[end] != '{' {
                end += 1;
            }
            let matched = end > index + 2
                && end + 1 < chars.len()
                && chars[end] == '}'
                && chars[end + 1] == '}';
            if matched {
                let literal: String = chars[literal_start..index].iter().collect();
                if !literal.is_empty() {
                    out.push(literal);
                }
                out.push(chars[index..end + 2].iter().collect());
                index = end + 2;
                literal_start = index;
                continue;
            }
        }
        index += 1;
    }
    let tail: String = chars[literal_start..].iter().collect();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// Python `str(value)` for the substituted value (`safe_substitute`'s
/// `str(mapping[named])`, string.Template:111).
///
/// `String`/numbers/bools/`None` match Python exactly (`1` → `"1"`, `true` →
/// `"True"`); a container renders as JSON, not Python's single-quoted `repr`
/// (module docs).
fn python_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::String(text) => text.clone(),
        Value::Number(_) => value.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

/// Python `string.Template.safe_substitute` (Lib/string.py:110-131) over a
/// JSON object: `$$` → `$`, `$name` / `${name}` → `str(inputs[name])` when the
/// name is present, and an unknown or ill-formed placeholder left verbatim.
///
/// Identifier grammar: `(?a:[_a-z][_a-z0-9]*)` under `re.IGNORECASE` — ASCII
/// letters, digits and `_`, not starting with a digit.
fn safe_substitute(template: &str, inputs: &Map<String, Value>) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] != '$' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        // `$$` is the escape sequence.
        if chars.get(index + 1) == Some(&'$') {
            out.push('$');
            index += 2;
            continue;
        }
        // `$name`.
        if chars.get(index + 1).is_some_and(|c| is_identifier_start(*c)) {
            let mut end = index + 1;
            while chars.get(end).is_some_and(|c| is_identifier_char(*c)) {
                end += 1;
            }
            let name: String = chars[index + 1..end].iter().collect();
            match inputs.get(&name) {
                Some(value) => out.push_str(&python_str(value)),
                // `KeyError` -> `mo.group()`: the placeholder verbatim.
                None => out.push_str(&chars[index..end].iter().collect::<String>()),
            }
            index = end;
            continue;
        }
        // `${name}`.
        if chars.get(index + 1) == Some(&'{') {
            let mut end = index + 2;
            if chars.get(end).is_some_and(|c| is_identifier_start(*c)) {
                while chars.get(end).is_some_and(|c| is_identifier_char(*c)) {
                    end += 1;
                }
                if chars.get(end) == Some(&'}') {
                    let name: String = chars[index + 2..end].iter().collect();
                    match inputs.get(&name) {
                        Some(value) => out.push_str(&python_str(value)),
                        None => out.push_str(&chars[index..end + 1].iter().collect::<String>()),
                    }
                    index = end + 1;
                    continue;
                }
            }
        }
        // The `invalid` group matches the bare `$` — kept as-is.
        out.push('$');
        index += 1;
    }
    out
}

fn is_identifier_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Python truthiness (`if conf:`, `if not data:`) for a JSON value.
fn py_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

/// Python `dict_utils.format_path` (dict_utils.py:90-109): dict keys joined by
/// `.`, list indices (`[i]`) appended with no separator.
fn format_path(path: &[String]) -> String {
    let mut out = String::new();
    for key in path {
        if out.is_empty() || key.starts_with('[') {
            out.push_str(key);
        } else {
            out.push('.');
            out.push_str(key);
        }
    }
    out
}

/// `timeout if timeout and timeout > 0 else None` (end_comp.py:215, 373),
/// mapped to a [`Duration`]. `anyio.fail_after(None)` waits forever, which is
/// the `None` arm here; a non-finite or overflowing value also degrades to "no
/// timeout" rather than panicking.
fn render_timeout(timeout: Option<f64>) -> Option<Duration> {
    timeout
        .filter(|seconds| *seconds > 0.0)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
}

/// `TemplateProcessor.render_stream`'s `timeout: float = 0.2`
/// (end_comp.py:368) — the position wait the *batch* renderer runs with. The
/// three streaming abilities always pass their own value instead (the
/// `END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY` env), and `[`End::render`]`'s
/// mix wait takes `_render`'s `timeout: float = 0.2` (end_comp.py:214), which
/// callers source from the batch-reader env.
const DEFAULT_RENDER_TIMEOUT_SECONDS: f64 = 0.2;

// =========================== render inputs ===========================

/// One resolvable leaf of the render inputs.
enum RenderLeaf {
    /// A concrete value (`get_value_by_nested_path(...) is not None`).
    Value(Value),
    /// A live generator (Python's `AsyncGenerator` leaf).
    Stream(GraphStream<Value>),
    /// A generator this render already drained — Python re-finds the exhausted
    /// generator object, drains nothing, and moves the position on.
    Drained,
}

/// The input side of [`TemplateProcessor::render_stream`] — Python's `inputs`
/// dict, whose leaves may be generators.
///
/// Batch inputs (Python: a plain dict/`Value`) pass through as-is; streaming
/// inputs ([`InputValue`]) are split into the generator-free *skeleton* plus
/// the generators keyed by their `format_path` (module docs).
///
/// `pub(crate)` rather than `pub`: the three entry points that take it
/// ([`TemplateProcessor::render_stream`], [`TemplateBatchProcessor::new`] and
/// [`TemplateBatchProcessor::render`]) are crate-internal seams — every
/// constructor here is private, so a public signature would expose a type
/// callers could not build.
pub(crate) enum RenderInputs {
    /// `End.invoke` / `End.stream` / `End.collect`'s batch shape.
    Batch(Value),
    /// `End.transform` / `End.collect`'s `InputValue` shape.
    Stream {
        skeleton: Value,
        streams: Vec<(String, GraphStream<Value>)>,
        drained: HashSet<String>,
    },
}

impl RenderInputs {
    /// A batch `Value` — never carries generators.
    fn batch(value: Value) -> Self {
        Self::Batch(value)
    }

    /// Python's `inputs` for the streaming abilities: the `InputValue` tree with
    /// every `Stream` hoisted out (it becomes `null` in the skeleton).
    fn from_input_value(input: InputValue) -> Self {
        let mut streams = Vec::new();
        let skeleton = split_skeleton(input, String::new(), &mut streams);
        Self::Stream {
            skeleton,
            streams,
            drained: HashSet::new(),
        }
    }

    /// Python `get_value_by_nested_path(path, inputs) is not None` — the
    /// `_need_render` probe (end_comp.py:285), evaluated before any leaf is
    /// taken.
    fn has(&self, path: &str) -> bool {
        match self {
            Self::Batch(value) => present(path, value),
            Self::Stream { skeleton, streams, .. } => {
                streams.iter().any(|(stream_path, _)| stream_path == path)
                    || present(path, skeleton)
            }
        }
    }

    /// Python `get_value_by_nested_path(segment, inputs)` + the generator
    /// branch (end_comp.py:412-438): the leaf at `path`, with a generator
    /// *moved out* so it can be drained exactly once.
    fn take(&mut self, path: &str) -> Option<RenderLeaf> {
        match self {
            Self::Batch(value) => get_value_by_nested_path(path, value)
                .filter(|leaf| !leaf.is_null())
                .map(RenderLeaf::Value),
            Self::Stream {
                skeleton,
                streams,
                drained,
            } => {
                if drained.contains(path) {
                    return Some(RenderLeaf::Drained);
                }
                if let Some(index) = streams.iter().position(|(stream_path, _)| stream_path == path)
                {
                    let (_, stream) = streams.remove(index);
                    drained.insert(path.to_string());
                    return Some(RenderLeaf::Stream(stream));
                }
                get_value_by_nested_path(path, skeleton)
                    .filter(|leaf| !leaf.is_null())
                    .map(RenderLeaf::Value)
            }
        }
    }

    /// Python `self._inputs | inputs` (end_comp.py:462) — see the module docs
    /// for the approximation across shapes.
    fn merge(self, passed: Self) -> Self {
        match (self, passed) {
            (Self::Batch(stored), Self::Batch(passed)) => Self::Batch(overlay(stored, passed)),
            (Self::Batch(stored), Self::Stream { skeleton, streams, drained }) => Self::Stream {
                skeleton: overlay(skeleton, stored),
                streams,
                drained,
            },
            (Self::Stream { skeleton, streams, drained }, Self::Batch(passed)) => Self::Stream {
                skeleton: overlay(skeleton, passed),
                streams,
                drained,
            },
            (
                Self::Stream {
                    skeleton: stored,
                    streams: mut stored_streams,
                    drained,
                },
                Self::Stream {
                    skeleton: passed,
                    streams: passed_streams,
                    ..
                },
            ) => {
                for (path, stream) in passed_streams {
                    stored_streams.retain(|(existing, _)| existing != &path);
                    stored_streams.push((path, stream));
                }
                Self::Stream {
                    skeleton: overlay(stored, passed),
                    streams: stored_streams,
                    drained,
                }
            }
        }
    }

    /// Python `TemplateProcessor._consume_all_iterators` (end_comp.py:311-354):
    /// drain whatever generators this render never took. Failures are logged
    /// and the next generator still runs.
    async fn consume_all(&mut self, ctx: &RenderContext) {
        let Self::Stream { streams, .. } = self else {
            return;
        };
        for (path, mut frames) in std::mem::take(streams) {
            while let Some(item) = frames.next().await {
                if let Err(err) = item {
                    log::debug!(
                        target: "openjiuwen::workflow",
                        "End component: error consuming iterator at {}: {} (component_id={})",
                        path,
                        err,
                        ctx.component_id
                    );
                }
            }
        }
    }
}

/// `get_value_by_nested_path(path, source) is not None` (a JSON `null` reads as
/// Python's `None`, end_comp.py:412-413).
fn present(path: &str, source: &Value) -> bool {
    get_value_by_nested_path(path, source)
        .map(|leaf| !leaf.is_null())
        .unwrap_or(false)
}

/// `base | over` for two JSON values: every top-level key of `over` replaces
/// the one in `base` (Python's right-hand-wins dict union).
fn overlay(base: Value, over: Value) -> Value {
    match (base, over) {
        (Value::Object(mut base), Value::Object(over)) => {
            for (key, value) in over {
                base.insert(key, value);
            }
            Value::Object(base)
        }
        (_, over) => over,
    }
}

/// The skeleton walk behind [`RenderInputs::from_input_value`]: recurse the
/// `InputValue` tree, hoisting each `Stream` into `streams` (keyed by the
/// `format_path` of its position) and leaving `null` behind.
fn split_skeleton(
    input: InputValue,
    path: String,
    streams: &mut Vec<(String, GraphStream<Value>)>,
) -> Value {
    match input {
        InputValue::Value(value) => value,
        InputValue::Stream(frames) => {
            streams.push((path, frames));
            Value::Null
        }
        InputValue::Map(map) => {
            let mut out = Map::new();
            for (key, value) in map {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                out.insert(key, split_skeleton(value, child, streams));
            }
            Value::Object(out)
        }
        InputValue::Array(items) => Value::Array(
            items
                .into_iter()
                .enumerate()
                .map(|(index, item)| split_skeleton(item, format!("{path}[{index}]"), streams))
                .collect(),
        ),
    }
}

// ========================== TemplateProcessor ==========================

/// Python `TemplateProcessor.__init__`'s mutable half (end_comp.py:255-267).
#[derive(Debug, Default)]
struct TemplateState {
    current_position: usize,
    chunk_index: u64,
    data_source_count: usize,
    count: usize,
}

/// Python `TemplateProcessor` (end_comp.py:250-444) — the template's segments
/// and the shared cursor every render call walks.
///
/// The cursor lives behind a `std::sync::Mutex` (never held across an `await`;
/// see the module docs), the notify handle is the port of the class's
/// `asyncio.Condition`.
pub struct TemplateProcessor {
    template: String,
    segments: Vec<String>,
    variable_positions: HashSet<usize>,
    state: Mutex<TemplateState>,
    notify: tokio::sync::Notify,
}

impl TemplateProcessor {
    /// Python `TemplateProcessor(template)` (end_comp.py:251-267): split the
    /// template into segments, remember which positions are `{{name}}`
    /// placeholders (and store those positions as the bare name).
    pub fn new(template: &str) -> Self {
        let mut segments = render_template_to_list(template);
        let mut variable_positions = HashSet::new();
        for (position, segment) in segments.iter_mut().enumerate() {
            if segment.starts_with("{{") && segment.ends_with("}}") {
                variable_positions.insert(position);
                *segment = segment[2..segment.len() - 2].to_string();
            }
        }
        Self {
            template: template.to_string(),
            segments,
            variable_positions,
            state: Mutex::new(TemplateState {
                current_position: 0,
                chunk_index: 0,
                // `_data_source_count = 1` (end_comp.py:266).
                data_source_count: 1,
                count: 0,
            }),
            notify: tokio::sync::Notify::new(),
        }
    }

    /// The raw template this processor was built from.
    pub fn template(&self) -> &str {
        &self.template
    }

    /// The parsed segments (placeholders de-braced) — the port of `_segments`.
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TemplateState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Python `set_data_source_count` (end_comp.py:269-271) — also resets the
    /// completion counter.
    pub fn set_data_source_count(&self, data_source_count: usize) {
        let mut state = self.lock();
        state.data_source_count = data_source_count;
        state.count = 0;
    }

    /// The current `_data_source_count` (the `template_data_source_count`
    /// probe's value).
    pub fn data_source_count(&self) -> usize {
        self.lock().data_source_count
    }

    /// Python `current_position` (end_comp.py:273-274).
    pub fn current_position(&self) -> usize {
        self.lock().current_position
    }

    /// Python `get_current_segment` (end_comp.py:276-277) + `_get_segment`.
    pub fn current_segment(&self) -> String {
        let position = self.current_position();
        self.segments.get(position).cloned().unwrap_or_default()
    }

    /// Python `should_render` (end_comp.py:294-295) — the position is a
    /// `{{name}}` placeholder.
    pub fn should_render(&self) -> bool {
        self.variable_positions.contains(&self.current_position())
    }

    /// Python `advance_position` (end_comp.py:297-299).
    pub fn advance_position(&self) -> usize {
        let mut state = self.lock();
        state.current_position += 1;
        state.current_position
    }

    /// Python `is_finished` (end_comp.py:443-444).
    pub fn is_finished(&self) -> bool {
        self.current_position() >= self.segments.len()
    }

    /// The `_count < _data_source_count` mixed-mode gate (end_comp.py:415).
    fn below_data_source_count(&self) -> bool {
        let state = self.lock();
        state.count < state.data_source_count
    }

    /// Reserve the next frame index (`_chunk_index += 1`).
    fn next_chunk_index(&self) -> u64 {
        let mut state = self.lock();
        let index = state.chunk_index;
        state.chunk_index += 1;
        index
    }

    /// Python `reset` (end_comp.py:304-308).
    pub fn reset(&self) {
        let mut state = self.lock();
        state.current_position = 0;
        state.chunk_index = 0;
        state.count = 0;
    }

    /// Python `render` (end_comp.py:301-302) — the whole template substituted
    /// in one go (the batch string form).
    pub fn render(&self, inputs: &Map<String, Value>) -> String {
        render_template(&self.template, inputs)
    }

    /// `render_stream`'s `finally` (end_comp.py:364-366): one data source is
    /// done; the last one resets the cursor.
    fn finish_data_source(&self) {
        let mut state = self.lock();
        state.count += 1;
        if state.count == state.data_source_count {
            state.current_position = 0;
            state.chunk_index = 0;
            state.count = 0;
        }
    }

    /// Python `_need_render` (end_comp.py:279-287) — a non-object input never
    /// needs rendering; otherwise any placeholder whose path resolves does.
    fn need_render(&self, inputs: &RenderInputs) -> bool {
        if matches!(inputs, RenderInputs::Batch(value) if !value.is_object()) {
            return false;
        }
        for position in &self.variable_positions {
            let Some(segment) = self.segments.get(*position) else {
                continue;
            };
            if inputs.has(segment) {
                return true;
            }
        }
        false
    }

    /// Python `render_stream` (end_comp.py:356-362) wrapping `_render_stream`
    /// (368-441): yield one `{"data", "index"}` frame per segment, waiting at a
    /// placeholder whose value has not arrived, then run the `finally` tail.
    ///
    /// `timeout` is Python's positional `timeout=0.2` — the batch renderer
    /// takes the default, the streaming abilities pass the
    /// `END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY` env.
    pub(crate) fn render_stream(
        self: &Arc<Self>,
        mut inputs: RenderInputs,
        ctx: RenderContext,
        timeout: Option<f64>,
    ) -> GraphStream<Value> {
        let template = Arc::clone(self);
        Box::pin(stream! {
            let wait_timeout = render_timeout(timeout);
            // `has_any_value = self._need_render(inputs)` — computed once, on
            // the pristine tree (before any generator leaf is drained).
            let has_any_value = template.need_render(&inputs);
            let mut should_wait = false;
            let mut failure: Option<BaseError> = None;
            'render: loop {
                if should_wait {
                    should_wait = false;
                    // `async with self._condition: await condition.wait()`
                    // behind `anyio.fail_after(wait_timeout)` (end_comp.py:375-397).
                    let notified = template.notify.notified();
                    match wait_timeout {
                        Some(delay) => {
                            if tokio::time::timeout(delay, notified).await.is_err() {
                                log::warn!(
                                    target: "openjiuwen::workflow",
                                    "Template render stream timeout {:?} (component_id={})",
                                    delay,
                                    ctx.component_id
                                );
                                template.advance_position();
                            }
                        }
                        None => notified.await,
                    }
                }
                if template.is_finished() {
                    break;
                }
                let segment = template.current_segment();
                if !template.should_render() {
                    // Static text segment: emit it as-is (end_comp.py:404-409).
                    let index = template.next_chunk_index();
                    yield Ok(json!({"data": segment, "index": index}));
                    template.advance_position();
                    continue;
                }
                match inputs.take(&segment) {
                    None => {
                        // `value is None` (end_comp.py:413-430).
                        if template.below_data_source_count() {
                            should_wait = true;
                            continue;
                        }
                        if !has_any_value {
                            log::debug!(
                                target: "openjiuwen::workflow",
                                "Template segment skip none value position (component_id={})",
                                ctx.component_id
                            );
                            template.advance_position();
                            continue;
                        }
                        should_wait = true;
                        continue;
                    }
                    Some(RenderLeaf::Drained) => {
                        // The generator was already drained here: nothing to
                        // emit, the position still moves on.
                    }
                    Some(RenderLeaf::Stream(mut frames)) => {
                        while let Some(item) = frames.next().await {
                            match item {
                                Ok(frame) => {
                                    let index = template.next_chunk_index();
                                    yield Ok(json!({"data": frame, "index": index}));
                                }
                                Err(err) => {
                                    failure = Some(err);
                                    break 'render;
                                }
                            }
                        }
                    }
                    Some(RenderLeaf::Value(value)) => {
                        let index = template.next_chunk_index();
                        yield Ok(json!({"data": value, "index": index}));
                    }
                }
                template.advance_position();
                // `notify_all` — wakes a wait parked at this position.
                template.notify.notify_waiters();
            }
            // `finally:` (end_comp.py:360-366). A stream dropped before its end
            // skips this tail (module docs).
            inputs.consume_all(&ctx).await;
            template.finish_data_source();
            if let Some(err) = failure {
                yield Err(err);
            }
        })
    }
}

// ======================== TemplateBatchProcessor ========================

/// Python `TemplateBatchProcessor` (end_comp.py:447-467): the batch-mode
/// rendezvous — the first batch caller parks one of these and (in mix mode)
/// waits on it, the concurrent caller renders through it and notifies.
pub struct TemplateBatchProcessor {
    template: Arc<TemplateProcessor>,
    /// Python `self._inputs` — `None` once this processor has rendered.
    inputs: Mutex<Option<RenderInputs>>,
    /// Python `self.condition`.
    notify: tokio::sync::Notify,
    is_rendered: AtomicBool,
}

impl TemplateBatchProcessor {
    /// Python `__init__` (end_comp.py:448-452) — `inputs if inputs is not None
    /// else {}`.
    pub(crate) fn new(template: Arc<TemplateProcessor>, inputs: RenderInputs) -> Self {
        Self {
            template,
            inputs: Mutex::new(Some(inputs)),
            notify: tokio::sync::Notify::new(),
            is_rendered: AtomicBool::new(false),
        }
    }

    /// Python `is_rendered` (end_comp.py:454-455) — set as soon as a renderer
    /// *starts*.
    pub fn is_rendered(&self) -> bool {
        self.is_rendered.load(Ordering::SeqCst)
    }

    /// Python `render` (end_comp.py:457-467): mark started, merge the stored
    /// inputs with the caller's, then drain
    /// [`TemplateProcessor::render_stream`] and join the stringified frames.
    ///
    /// The batch call takes `render_stream`'s default position timeout (0.2s,
    /// [`DEFAULT_RENDER_TIMEOUT_SECONDS`]) — `render_stream(inputs, session)` at
    /// end_comp.py:463 passes none.
    pub(crate) async fn render(
        &self,
        inputs: Option<RenderInputs>,
        ctx: &RenderContext,
    ) -> Result<String, BaseError> {
        self.is_rendered.store(true, Ordering::SeqCst);
        let stored = self
            .inputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let merged = match (stored, inputs) {
            (Some(stored), Some(passed)) => stored.merge(passed),
            (Some(stored), None) => stored,
            (None, Some(passed)) => passed,
            // Unreachable from this crate's callers (`_render` always passes
            // the inputs it built the processor with).
            (None, None) => RenderInputs::batch(json!({})),
        };
        let mut frames =
            self.template
                .render_stream(merged, ctx.clone(), Some(DEFAULT_RENDER_TIMEOUT_SECONDS));
        let mut answer = String::new();
        while let Some(item) = frames.next().await {
            let frame = item?;
            // `answer.append(str(frame.get("data")))` (end_comp.py:466).
            answer.push_str(&python_str(frame.get("data").unwrap_or(&Value::Null)));
        }
        Ok(answer)
    }

    /// Python's `async with condition: await condition.wait()` under
    /// `anyio.fail_after` (`_render`, end_comp.py:220-223): `true` when the
    /// concurrent renderer notified, `false` on timeout. `None` waits forever.
    ///
    /// `Notified::enable()` registers interest *before* the flag re-check, so a
    /// `notify_waiters` racing this call is never lost.
    pub async fn wait_rendered(&self, timeout: Option<Duration>) -> bool {
        let wait = async {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_rendered() {
                return;
            }
            notified.await;
        };
        match timeout {
            Some(delay) => tokio::time::timeout(delay, wait).await.is_ok(),
            None => {
                wait.await;
                true
            }
        }
    }

    /// Python `condition.notify_all()` after a render (end_comp.py:241).
    pub fn notify_rendered(&self) {
        self.notify.notify_waiters();
    }
}

// ======================== logging context ========================

/// The bits of the node session the render path reads: `end_comp.py` uses
/// `session.get_component_id()` in its log lines and nothing else on this path.
#[derive(Clone)]
pub struct RenderContext {
    component_id: String,
    session_id: String,
}

impl RenderContext {
    /// Read the two ids off the node session.
    pub fn of(session: &NodeSessionApi) -> Self {
        Self {
            component_id: session.component_id().unwrap_or("").to_string(),
            session_id: session.session_id().to_string(),
        }
    }
}

/// `{format_path(path): value}` *without* the `output` wrapper — the element
/// `End.collect` appends to its chunk list (end_comp.py:198, 200). Distinct
/// from [`output_frame`], which is what `transform` yields.
fn chunk_frame(path: &str, value: Value) -> Value {
    let mut out = Map::new();
    out.insert(path.to_string(), value);
    Value::Object(out)
}

/// `{format_path(path): value}` — the per-leaf output envelope
/// (end_comp.py:167, 170; `transform`'s frame).
fn output_frame(path: &str, value: Value) -> Value {
    let mut inner = Map::new();
    inner.insert(path.to_string(), value);
    let mut out = Map::new();
    out.insert("output".to_string(), Value::Object(inner));
    Value::Object(out)
}

/// `{"output": value}` — `End.stream`'s non-dict frame (end_comp.py:121).
fn output_wrapper(value: Value) -> Value {
    let mut out = Map::new();
    out.insert("output".to_string(), value);
    Value::Object(out)
}

/// One leaf of `extract_leaf_nodes` (dict_utils.py:45-87) over
/// [`InputValue`]: a concrete value or a generator to drain.
enum InputLeaf {
    Value(Value),
    Stream(GraphStream<Value>),
}

/// Python `dict_utils.extract_leaf_nodes` over the streaming input tree:
/// recurse maps/arrays, drop every falsy leaf (`if not data`, dict_utils.py:64
/// — including `0`, `""`, `false`, `{}`, `[]`), and key the result by
/// [`format_path`]. Order is the schema's declaration order (module docs).
fn leaf_nodes(input: InputValue, path: &mut Vec<String>, out: &mut Vec<(String, InputLeaf)>) {
    match input {
        InputValue::Value(value) => {
            if py_truthy(&value) {
                out.push((format_path(path), InputLeaf::Value(value)));
            }
        }
        // A live generator is truthy.
        InputValue::Stream(stream) => out.push((format_path(path), InputLeaf::Stream(stream))),
        InputValue::Map(map) => {
            for (key, value) in map {
                path.push(key);
                leaf_nodes(value, path, out);
                path.pop();
            }
        }
        InputValue::Array(items) => {
            for (index, item) in items.into_iter().enumerate() {
                path.push(format!("[{index}]"));
                leaf_nodes(item, path, out);
                path.pop();
            }
        }
    }
}

/// The END_NODE_STREAM frame Python builds around a rendered frame
/// (end_comp.py:113-114, 160-161).
fn end_node_frame(index: Value, data: Value) -> Value {
    json!({
        "type": END_NODE_STREAM,
        "index": index,
        "payload": {"response": data},
    })
}

/// Map the render frames (`{"data", "index"}`) onto the END_NODE_STREAM wire
/// shape the vertex passes through untouched.
fn to_end_node_frames(frames: GraphStream<Value>) -> GraphStream<Value> {
    Box::pin(frames.map(|item| {
        item.map(|frame| {
            end_node_frame(
                frame.get("index").cloned().unwrap_or(json!(0)),
                frame.get("data").cloned().unwrap_or(Value::Null),
            )
        })
    }))
}

// ================================= End =================================

/// Python `End` (end_comp.py:38) — the workflow's terminal component.
///
/// `Clone` shares the template processor, the batch rendezvous slot and the mix
/// flag: `to_executable` hands the graph a clone, and the probe the vertex
/// calls on that clone (`set_mix` / `set_data_source_count`) lands on the state
/// the builder-side component renders with — Python gets this by handing out
/// `self`.
#[derive(Clone)]
pub struct End {
    conf: Option<EndConfig>,
    template: Option<Arc<TemplateProcessor>>,
    batch_template: Arc<Mutex<Option<Arc<TemplateBatchProcessor>>>>,
    mix: Arc<AtomicBool>,
}

impl Default for End {
    fn default() -> Self {
        Self::empty()
    }
}

impl End {
    /// Python `End(conf=None)` (end_comp.py:39-51): a falsy `conf` means "no
    /// template at all" (`End({})`/`End()`), a truthy one is validated as
    /// [`EndConfig`].
    pub fn new(conf: Option<Value>) -> Result<Self, BaseError> {
        let Some(conf) = conf.filter(py_truthy) else {
            return Ok(Self::empty());
        };
        let config = EndConfig::from_value(&conf).map_err(|detail| {
            // `build_error(COMPONENT_END_PARAM_INVALID, reason=f"conf is
            // invalid, {e}", cause=e)` (end_comp.py:46).
            build_error_with_kv(
                StatusCode::ComponentEndParamInvalid,
                "",
                &[("reason", json!(format!("conf is invalid, {detail}")))],
            )
        })?;
        let template = Arc::new(TemplateProcessor::new(&config.response_template));
        Ok(Self {
            conf: Some(config),
            template: Some(template),
            batch_template: Arc::new(Mutex::new(None)),
            mix: Arc::new(AtomicBool::new(false)),
        })
    }

    /// The template-less shape (`End()`).
    fn empty() -> Self {
        Self {
            conf: None,
            template: None,
            batch_template: Arc::new(Mutex::new(None)),
            mix: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The validated config, when one was given.
    pub fn conf(&self) -> Option<&EndConfig> {
        self.conf.as_ref()
    }

    /// The template processor, when one was built.
    pub fn template(&self) -> Option<&Arc<TemplateProcessor>> {
        self.template.as_ref()
    }

    /// Whether `set_mix` has been called (Python `_mix`).
    pub fn mix(&self) -> bool {
        self.mix.load(Ordering::SeqCst)
    }

    fn take_batch_template(&self) -> Option<Arc<TemplateBatchProcessor>> {
        self.batch_template
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn store_batch_template(&self, processor: Arc<TemplateBatchProcessor>) {
        if let Ok(mut slot) = self.batch_template.lock() {
            *slot = Some(processor);
        }
    }

    fn clear_batch_template(&self) {
        if let Ok(mut slot) = self.batch_template.lock() {
            *slot = None;
        }
    }

    /// Python `_render` (end_comp.py:214-245) — the batch render, with the
    /// mix-mode wait folded in.
    ///
    /// Only the *cold* caller (the one that parks the rendezvous) hands its
    /// inputs to [`TemplateBatchProcessor::new`]; the caller that finds a parked
    /// processor passes its own inputs to `render`, which merges them
    /// right-hand-wins (`self._inputs | inputs`, end_comp.py:462). Python hands
    /// the same dict to both sides on the cold path — `stored | stored` is
    /// `stored` — so that side here passes `None`. [`RenderInputs`] holds a
    /// generator and is therefore not `Clone`.
    async fn render(
        &self,
        template: Arc<TemplateProcessor>,
        inputs: RenderInputs,
        timeout: Option<f64>,
        ctx: &RenderContext,
    ) -> Result<Value, BaseError> {
        let render_timeout = render_timeout(timeout);
        if let Some(processor) = self.take_batch_template() {
            // Warm: another caller already parked a rendezvous holding one side.
            let answer = processor.render(Some(inputs), ctx).await?;
            processor.notify_rendered();
            self.clear_batch_template();
            return Ok(json!({"response": answer}));
        }
        // Cold: park the rendezvous carrying this caller's inputs.
        let processor = Arc::new(TemplateBatchProcessor::new(template, inputs));
        self.store_batch_template(Arc::clone(&processor));
        if self.mix() {
            return Ok(self.mix_render(processor, &render_timeout, ctx).await);
        }
        let answer = processor.render(None, ctx).await?;
        processor.notify_rendered();
        self.clear_batch_template();
        Ok(json!({"response": answer}))
    }

    /// The `self._mix` half of Python `_render` (end_comp.py:219-238): wait for
    /// the concurrent caller to render, and only render ourselves if the wait
    /// timed out *before* anyone started.
    async fn mix_render(
        &self,
        processor: Arc<TemplateBatchProcessor>,
        render_timeout: &Option<Duration>,
        ctx: &RenderContext,
    ) -> Value {
        if processor.wait_rendered(*render_timeout).await {
            // Notified: the other caller produced the response.
            self.clear_batch_template();
            return Value::Null;
        }
        log::error!(
            target: "openjiuwen::workflow",
            "End component render timeout {:?} (component_id={})",
            render_timeout,
            ctx.component_id
        );
        if !processor.is_rendered() {
            let answer = processor.render(None, ctx).await;
            self.clear_batch_template();
            return match answer {
                Ok(answer) => json!({"response": answer}),
                // Python would let the renderer's exception escape `_render`.
                Err(err) => json!({"error": err.message()}),
            };
        }
        Value::Null
    }
}

#[async_trait]
impl ComponentExecutable for End {
    /// Python `invoke` (end_comp.py:59-89): render the template, or hand the
    /// null-stripped inputs back as `{"output": ...}`.
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let ctx = RenderContext::of(&session);
        match self.template.clone() {
            Some(template) => {
                // `if inputs is None: inputs = {}` (end_comp.py:71-72).
                let inputs = if inputs.is_null() { json!({}) } else { inputs };
                let timeout = session
                    .env(END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY)
                    .and_then(|value| value.as_f64());
                self.render(template, RenderInputs::batch(inputs), timeout, &ctx)
                    .await
            }
            None => {
                // `{k: v for k, v in inputs.items() if v is not None}` for a
                // dict, the value itself otherwise (end_comp.py:75-79).
                let output = match inputs {
                    Value::Object(object) => Value::Object(
                        object
                            .into_iter()
                            .filter(|(_, value)| !value.is_null())
                            .collect(),
                    ),
                    other => other,
                };
                Ok(if output.is_null() {
                    Value::Null
                } else {
                    output_wrapper(output)
                })
            }
        }
    }

    /// Python `stream` (end_comp.py:91-142) — batch in, frames out.
    async fn stream(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let ctx = RenderContext::of(&session);
        let inputs = if inputs.is_null() { json!({}) } else { inputs };
        match self.template.clone() {
            Some(template) => {
                let timeout = session
                    .env(END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY)
                    .and_then(|value| value.as_f64());
                Ok(to_end_node_frames(template.render_stream(
                    RenderInputs::batch(inputs),
                    ctx,
                    timeout,
                )))
            }
            None => {
                // One frame per key for a dict, a single wrapped frame otherwise
                // (end_comp.py:115-122).
                let frames: Vec<Result<Value, BaseError>> = match inputs {
                    Value::Object(object) => object
                        .into_iter()
                        .map(|(key, value)| Ok(output_frame(&key, value)))
                        .collect(),
                    other => vec![Ok(output_wrapper(other))],
                };
                Ok(Box::pin(futures::stream::iter(frames)))
            }
        }
    }

    /// Python `transform` (end_comp.py:144-179) — stream in, frames out.
    async fn transform(
        &self,
        inputs: InputValue,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let ctx = RenderContext::of(&session);
        match self.template.clone() {
            Some(template) => {
                let timeout = session
                    .env(END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY)
                    .and_then(|value| value.as_f64());
                Ok(to_end_node_frames(template.render_stream(
                    RenderInputs::from_input_value(inputs),
                    ctx,
                    timeout,
                )))
            }
            None => {
                let mut leaves = Vec::new();
                leaf_nodes(inputs, &mut Vec::new(), &mut leaves);
                Ok(Box::pin(stream! {
                    for (path, leaf) in leaves {
                        match leaf {
                            InputLeaf::Value(value) => yield Ok(output_frame(&path, value)),
                            InputLeaf::Stream(mut frames) => {
                                while let Some(item) = frames.next().await {
                                    yield item.map(|frame| output_frame(&path, frame));
                                }
                            }
                        }
                    }
                }))
            }
        }
    }

    /// Python `collect` (end_comp.py:181-212) — stream in, one batch out.
    async fn collect(
        &self,
        inputs: InputValue,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let ctx = RenderContext::of(&session);
        match self.template.clone() {
            Some(template) => {
                let timeout = session
                    .env(END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY)
                    .and_then(|value| value.as_f64());
                self.render(template, RenderInputs::from_input_value(inputs), timeout, &ctx)
                    .await
            }
            None => {
                let mut leaves = Vec::new();
                leaf_nodes(inputs, &mut Vec::new(), &mut leaves);
                let mut chunks = Vec::new();
                for (path, leaf) in leaves {
                    match leaf {
                        InputLeaf::Value(value) => chunks.push(chunk_frame(&path, value)),
                        InputLeaf::Stream(mut frames) => {
                            while let Some(item) = frames.next().await {
                                chunks.push(chunk_frame(&path, item?));
                            }
                        }
                    }
                }
                Ok(output_wrapper(Value::Array(chunks)))
            }
        }
    }

    /// Python `set_mix` (end_comp.py:53-57): mix mode means two data sources
    /// (the batch ability and the streaming one) feed the same template.
    fn set_mix(&self) {
        self.mix.store(true, Ordering::SeqCst);
        if let Some(template) = &self.template {
            template.set_data_source_count(2);
            template.reset();
        }
    }

    /// Python `getattr(executable, '_template', None)` probe (vertex.py:447) —
    /// `None` when there is no template at all.
    fn template_data_source_count(&self) -> Option<usize> {
        self.template
            .as_ref()
            .map(|template| template.data_source_count())
    }

    /// The vertex's `template.set_data_source_count(0)` (vertex.py:464).
    fn set_data_source_count(&self, count: usize) {
        if let Some(template) = &self.template {
            template.set_data_source_count(count);
        }
    }
}

impl ComponentComposable for End {
    /// `to_executable` — a clone sharing the template processor and the batch
    /// rendezvous slot (see the struct docs).
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

impl WorkflowComponent for End {}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    use crate::session::internal::NodeSession;
    use crate::workflow::components::condition::testing::mock_session;

    /// A node session over the shared test double, with optional env overrides
    /// (the render timeouts default to 5s from the builtin config).
    fn node_api(envs: &[(&str, Value)]) -> NodeSessionApi {
        let (session, _state) = mock_session();
        for (key, value) in envs {
            session.config().set_env(key, value.clone());
        }
        NodeSessionApi::new(NodeSession::new(session, "end", Some("End"), false), false)
    }

    fn end_with_template(template: &str) -> End {
        End::new(Some(json!({"responseTemplate": template}))).expect("valid conf")
    }

    fn json_object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(object) => object,
            other => panic!("expected an object, got {other}"),
        }
    }

    /// The `EndConfig` validation failure for a conf value — `End` has no
    /// `Debug`, so `expect_err` is out.
    fn conf_error(conf: Value) -> BaseError {
        match End::new(Some(conf)) {
            Ok(_) => panic!("expected the conf to be rejected"),
            Err(err) => err,
        }
    }

    /// The three probes live on [`ComponentExecutable`] *and* on the blanket
    /// [`Executable`](crate::graph::executable::Executable) impl, so tests
    /// name the trait explicitly.
    fn set_mix(end: &End) {
        ComponentExecutable::set_mix(end);
    }

    fn source_count(end: &End) -> Option<usize> {
        ComponentExecutable::template_data_source_count(end)
    }

    fn set_source_count(end: &End, count: usize) {
        ComponentExecutable::set_data_source_count(end, count);
    }

    // ---- EndConfig (end_comp.py:26-51) ----

    #[test]
    fn conf_is_parsed_like_the_pydantic_model() {
        // `End(conf=None)` / `End({})` -> no template at all.
        assert!(End::new(None).expect("no conf").template().is_none());
        assert!(End::new(Some(json!({}))).expect("falsy conf").template().is_none());
        assert!(End::default().conf().is_none());

        // `End({"responseTemplate": ...})`.
        let end = end_with_template("hello:{{name}}");
        assert_eq!(
            end.conf().map(|conf| conf.response_template.as_str()),
            Some("hello:{{name}}")
        );
        assert!(end.template().is_some());

        // `populate_by_name=True` also accepts the field name.
        let end = End::new(Some(json!({"response_template": "x"}))).expect("field name");
        assert_eq!(
            end.conf().map(|conf| conf.response_template.as_str()),
            Some("x")
        );

        // `min_length=1`.
        let err = conf_error(json!({"responseTemplate": ""}));
        assert_eq!(err.code(), StatusCode::ComponentEndParamInvalid.code());
        assert!(err.message().contains("conf is invalid"), "{err}");

        // `str` type guard.
        let err = conf_error(json!({"responseTemplate": 7}));
        assert_eq!(err.code(), StatusCode::ComponentEndParamInvalid.code());

        // Missing field.
        let err = conf_error(json!({"other": "x"}));
        assert_eq!(err.code(), StatusCode::ComponentEndParamInvalid.code());

        // Not a dict at all.
        let err = conf_error(json!("x"));
        assert_eq!(err.code(), StatusCode::ComponentEndParamInvalid.code());
    }

    // ---- TemplateUtils (end_comp.py:470-486) ----

    #[test]
    fn render_template_substitutes_and_keeps_unknown_placeholders() {
        let inputs = json_object(json!({
            "end_input": "haha",
            "count": 2,
            "flag": true,
            "ratio": 1.5,
            "nested": {"a": 1},
        }));

        // `"hello:{{end_input}}"` -> `"hello:$end_input"` -> substituted.
        assert_eq!(
            render_template("hello:{{end_input}}", &inputs),
            "hello:haha"
        );
        // A literal `$name` is a `string.Template` placeholder too.
        assert_eq!(render_template("hi $end_input", &inputs), "hi haha");
        // `safe_substitute` leaves an unknown name verbatim.
        assert_eq!(render_template("hi ${missing}!", &inputs), "hi ${missing}!");
        assert_eq!(render_template("hi $missing!", &inputs), "hi $missing!");
        // `$$` escapes one dollar.
        assert_eq!(render_template("100$$", &inputs), "100$");
        // A bare `$` (the `invalid` group) stays put.
        assert_eq!(render_template("cost: $ 5", &inputs), "cost: $ 5");
        assert_eq!(render_template("$1x", &inputs), "$1x");
        // `str(value)`: ints/bools match Python, containers render as JSON.
        assert_eq!(render_template("{{count}}", &inputs), "2");
        assert_eq!(render_template("{{flag}}", &inputs), "True");
        assert_eq!(render_template("{{ratio}}", &inputs), "1.5");
        assert_eq!(render_template("{{nested}}", &inputs), "{\"a\":1}");
        // `}}` alone is stripped before substitution (end_comp.py:480).
        assert_eq!(render_template("a}}b", &inputs), "ab");
    }

    #[test]
    fn render_template_to_list_splits_like_the_regex() {
        // `re.split(r'(\{\{[^{}]+\}\})', ...)` + `filter(None, ...)`.
        assert_eq!(
            render_template_to_list("渲染结果:{{param1}},{{param2}}"),
            vec!["渲染结果:", "{{param1}}", ",", "{{param2}}"]
        );
        assert_eq!(
            render_template_to_list("hello:{{end_input}}"),
            vec!["hello:", "{{end_input}}"]
        );
        // An empty template has no pieces at all.
        assert!(render_template_to_list("").is_empty());
        // A template that is one placeholder.
        assert_eq!(render_template_to_list("{{a}}"), vec!["{{a}}"]);
        // `{{}}` has no inner character, `{{{a}}}` a brace inside: neither
        // matches at the position tried.
        assert_eq!(render_template_to_list("{{}}"), vec!["{{}}"]);
        assert_eq!(
            render_template_to_list("{{{a}}}"),
            vec!["{", "{{a}}", "}"]
        );
        // Two placeholders back to back.
        assert_eq!(
            render_template_to_list("{{a}}{{b}}"),
            vec!["{{a}}", "{{b}}"]
        );
    }

    #[test]
    fn template_processor_walks_its_segments() {
        // end_comp.py:251-267 — placeholders are stored de-braced and their
        // positions remembered.
        let processor = TemplateProcessor::new("渲染结果:{{param1}},{{param2}}");
        assert_eq!(
            processor.segments(),
            &[
                "渲染结果:".to_string(),
                "param1".to_string(),
                ",".to_string(),
                "param2".to_string()
            ]
        );
        assert_eq!(processor.data_source_count(), 1);
        assert_eq!(processor.current_position(), 0);
        assert!(!processor.should_render(), "a literal is not rendered");
        assert_eq!(processor.current_segment(), "渲染结果:");
        assert!(!processor.is_finished());

        // Walk to the end.
        assert_eq!(processor.advance_position(), 1);
        assert!(processor.should_render());
        assert_eq!(processor.current_segment(), "param1");
        assert_eq!(processor.advance_position(), 2);
        assert!(!processor.should_render());
        assert_eq!(processor.advance_position(), 3);
        assert_eq!(processor.advance_position(), 4);
        assert!(processor.is_finished());
        // `_get_segment` beyond the end is the empty string.
        assert_eq!(processor.current_segment(), "");

        // `set_data_source_count` (269-271) resets the completion counter.
        processor.set_data_source_count(2);
        assert_eq!(processor.data_source_count(), 2);

        // `reset` (304-308).
        processor.reset();
        assert_eq!(processor.current_position(), 0);
        assert!(!processor.is_finished());

        // The batch string render (301-302).
        let inputs = json_object(json!({"param1": "你好", "param2": "杭州"}));
        assert_eq!(processor.render(&inputs), "渲染结果:你好,杭州");
    }

    #[test]
    fn set_mix_flips_the_flag_and_raises_the_source_count() {
        // end_comp.py:53-57.
        let end = end_with_template("hello:{{name}}");
        assert!(!end.mix());
        assert_eq!(source_count(&end), Some(1));
        set_mix(&end);
        assert!(end.mix());
        assert_eq!(source_count(&end), Some(2));

        // The template-less component has nothing to raise, and the probe
        // reports "no template" (vertex.py:447).
        let bare = End::default();
        set_mix(&bare);
        assert!(bare.mix());
        assert_eq!(source_count(&bare), None);
        // `set_data_source_count` on a template-less End is inert.
        set_source_count(&bare, 0);

        // The vertex's `template.set_data_source_count(0)`.
        let end = end_with_template("x:{{a}}");
        set_source_count(&end, 0);
        assert_eq!(source_count(&end), Some(0));
    }

    // ---- End.invoke (end_comp.py:59-89) ----

    #[tokio::test]
    async fn invoke_without_template_drops_null_values() {
        // end_comp.py:75-79, `test_end.py:62` (invoke/no-template).
        let end = End::default();
        let out = end
            .invoke(
                json!({"param1": "你好", "param2": "杭州"}),
                node_api(&[]),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(out, json!({"output": {"param1": "你好", "param2": "杭州"}}));

        // A `None` value is dropped from the dict...
        let out = end
            .invoke(json!({"a": 1, "b": null}), node_api(&[]), None)
            .await
            .expect("invoke");
        assert_eq!(out, json!({"output": {"a": 1}}));

        // ...an all-null dict still wraps (the dict itself is not None).
        let out = end
            .invoke(json!({"a": null}), node_api(&[]), None)
            .await
            .expect("invoke");
        assert_eq!(out, json!({"output": {}}));

        // A `None` input is None out.
        let out = end.invoke(Value::Null, node_api(&[]), None).await.expect("invoke");
        assert_eq!(out, Value::Null);

        // A non-dict input wraps as-is.
        let out = end.invoke(json!("raw"), node_api(&[]), None).await.expect("invoke");
        assert_eq!(out, json!({"output": "raw"}));
    }

    #[tokio::test]
    async fn invoke_with_template_renders_the_response() {
        // end_comp.py:70-73, `test_end.py:50` (invoke/template).
        let end = end_with_template("渲染结果:{{param1}},{{param2}}");
        let out = end
            .invoke(
                json!({"param1": "你好", "param2": "杭州"}),
                node_api(&[]),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(out, json!({"response": "渲染结果:你好,杭州"}));

        // A `None` input is normalised to `{}` before rendering.
        let end = end_with_template("x:{{a}}");
        let out = end.invoke(Value::Null, node_api(&[]), None).await.expect("invoke");
        assert_eq!(out, json!({"response": "x:"}));
    }

    #[tokio::test]
    async fn invoke_with_template_skips_a_variable_that_never_arrives() {
        // `test_end.py:229` (`test_end_template_013`): the template names a
        // variable the batch inputs do not carry. The data-source count is
        // still 1 (no `set_mix`, no vertex `set_data_source_count(0)`), so the
        // segment waits out `render_stream`'s 0.2s default position timeout
        // and is then skipped by `advance_position()` — only the literal is
        // left. The batch-reader env only gates the mix rendezvous, and is set
        // short here to keep any such wait brief.
        let end = end_with_template("输出:{{custom.result}}");
        let out = end
            .invoke(
                json!({"a": 1}),
                node_api(&[(
                    END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY,
                    json!(0.01),
                )]),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(out, json!({"response": "输出:"}));
    }

    // ---- End.stream (end_comp.py:91-142) ----

    #[tokio::test]
    async fn stream_without_template_emits_one_frame_per_key() {
        // end_comp.py:115-122, `test_end.py:97` (stream/no-template).
        let end = End::default();
        let mut frames = end
            .stream(
                json!({"param1": "你好", "param2": "杭州"}),
                node_api(&[]),
                None,
            )
            .await
            .expect("stream");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(
            collected,
            vec![
                json!({"output": {"param1": "你好"}}),
                json!({"output": {"param2": "杭州"}}),
            ]
        );

        // A non-dict input is one wrapped frame.
        let mut frames = end
            .stream(json!("raw"), node_api(&[]), None)
            .await
            .expect("stream");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(collected, vec![json!({"output": "raw"})]);
    }

    #[tokio::test]
    async fn stream_with_template_emits_end_node_stream_frames() {
        // end_comp.py:106-114, `test_end.py:73` (stream/template): the literal
        // and the two variables become END_NODE_STREAM frames with running
        // indices.
        let end = end_with_template("渲染结果:{{param1}},{{param2}}");
        let mut frames = end
            .stream(
                json!({"param1": "你好", "param2": "杭州"}),
                node_api(&[]),
                None,
            )
            .await
            .expect("stream");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(
            collected,
            vec![
                json!({"type": END_NODE_STREAM, "index": 0, "payload": {"response": "渲染结果:"}}),
                json!({"type": END_NODE_STREAM, "index": 1, "payload": {"response": "你好"}}),
                json!({"type": END_NODE_STREAM, "index": 2, "payload": {"response": ","}}),
                json!({"type": END_NODE_STREAM, "index": 3, "payload": {"response": "杭州"}}),
            ]
        );

        // The wire shape the vertex passes through untouched.
        assert!(collected.iter().all(|frame| {
            frame.get("type").map(|t| t.is_string()).unwrap_or(false)
                && frame.get("index").map(|i| i.is_u64()).unwrap_or(false)
                && frame.get("payload").is_some()
        }));
    }

    // ---- End.transform (end_comp.py:144-179) ----

    #[tokio::test]
    async fn transform_without_template_walks_leaf_nodes() {
        // end_comp.py:163-171, `test_end.py:~250` (no streaming/no template):
        // the leaves of the streaming input become `{path: value}` frames.
        let end = End::default();
        let inputs = InputValue::Map(IndexMap::from([
            ("a".to_string(), InputValue::Value(json!(1))),
            ("b".to_string(), InputValue::Value(json!(2))),
        ]));
        let mut frames = end
            .transform(inputs, node_api(&[]), None)
            .await
            .expect("transform");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(
            collected,
            vec![json!({"output": {"a": 1}}), json!({"output": {"b": 2}})]
        );
    }

    #[tokio::test]
    async fn transform_drops_falsy_leaves_and_drains_generator_leaves() {
        // `extract_leaf_nodes`'s `if not data` drops `0`/`""`/`{}` (dict_utils
        // .py:64), and a generator leaf yields one frame per chunk.
        let end = End::default();
        let stream_input: GraphStream<Value> =
            Box::pin(futures::stream::iter(vec![Ok(json!(1)), Ok(json!(2))]));
        let inputs = InputValue::Map(IndexMap::from([
            ("zero".to_string(), InputValue::Value(json!(0))),
            ("blank".to_string(), InputValue::Value(json!(""))),
            ("empty".to_string(), InputValue::Value(json!({}))),
            (
                "nested".to_string(),
                InputValue::Map(IndexMap::from([(
                    "inner".to_string(),
                    InputValue::Value(json!("kept")),
                )])),
            ),
            ("value".to_string(), InputValue::Stream(stream_input)),
        ]));
        let mut frames = end
            .transform(inputs, node_api(&[]), None)
            .await
            .expect("transform");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(
            collected,
            vec![
                json!({"output": {"nested.inner": "kept"}}),
                json!({"output": {"value": 1}}),
                json!({"output": {"value": 2}}),
            ]
        );
    }

    #[tokio::test]
    async fn transform_with_template_renders_generator_leaves() {
        // end_comp.py:154-162 with a generator value: the frames of the leaf
        // ride the rendered segment (`test_end.py:121` test_end_transform).
        let end = end_with_template("渲染结果:{{param1}},{{param2}}");
        let param1: GraphStream<Value> =
            Box::pin(futures::stream::iter(vec![Ok(json!("你好"))]));
        let inputs = InputValue::Map(IndexMap::from([
            ("param1".to_string(), InputValue::Stream(param1)),
            ("param2".to_string(), InputValue::Value(json!("杭州"))),
        ]));
        let mut frames = end
            .transform(inputs, node_api(&[]), None)
            .await
            .expect("transform");
        let mut collected = Vec::new();
        while let Some(item) = frames.next().await {
            collected.push(item.expect("frame"));
        }
        assert_eq!(
            collected,
            vec![
                json!({"type": END_NODE_STREAM, "index": 0, "payload": {"response": "渲染结果:"}}),
                json!({"type": END_NODE_STREAM, "index": 1, "payload": {"response": "你好"}}),
                json!({"type": END_NODE_STREAM, "index": 2, "payload": {"response": ","}}),
                json!({"type": END_NODE_STREAM, "index": 3, "payload": {"response": "杭州"}}),
            ]
        );
    }

    // ---- End.collect (end_comp.py:181-212) ----

    #[tokio::test]
    async fn collect_without_template_gathers_the_chunks() {
        // end_comp.py:193-202, `test_end.py:245` (no streaming/no template).
        let end = End::default();
        let inputs = InputValue::Map(IndexMap::from([
            ("a".to_string(), InputValue::Value(json!(1))),
            ("b".to_string(), InputValue::Value(json!(2))),
        ]));
        let out = end.collect(inputs, node_api(&[]), None).await.expect("collect");
        assert_eq!(out, json!({"output": [{"a": 1}, {"b": 2}]}));

        // A generator leaf contributes one chunk per frame, in order, and the
        // leaf walk follows the schema's declaration order (`value` before
        // `const`, matching Python's dict insertion order — module docs).
        let value: GraphStream<Value> =
            Box::pin(futures::stream::iter(vec![Ok(json!(1)), Ok(json!(2))]));
        let inputs = InputValue::Map(IndexMap::from([
            ("value".to_string(), InputValue::Stream(value)),
            ("const".to_string(), InputValue::Value(json!("x"))),
        ]));
        let out = end.collect(inputs, node_api(&[]), None).await.expect("collect");
        assert_eq!(
            out,
            json!({"output": [{"value": 1}, {"value": 2}, {"const": "x"}]})
        );

        // No leaves at all still wraps an empty chunk list.
        let out = end
            .collect(InputValue::Map(IndexMap::new()), node_api(&[]), None)
            .await
            .expect("collect");
        assert_eq!(out, json!({"output": []}));
    }

    #[tokio::test]
    async fn collect_with_template_renders_the_batch_response() {
        // end_comp.py:191-192: collect routes through the batch renderer.
        let end = end_with_template("输出:{{a}}{{op}}{{b}}={{result}}");
        let inputs = InputValue::Map(IndexMap::from([
            ("a".to_string(), InputValue::Value(json!(1))),
            ("op".to_string(), InputValue::Value(json!("+"))),
            ("b".to_string(), InputValue::Value(json!(2))),
            ("result".to_string(), InputValue::Value(json!(3))),
        ]));
        let out = end.collect(inputs, node_api(&[]), None).await.expect("collect");
        assert_eq!(out, json!({"response": "输出:1+2=3"}));
    }

    // ---- _render's mix convergence (end_comp.py:214-245) ----

    #[tokio::test]
    async fn mix_makes_the_waiting_caller_yield_while_the_other_renders() {
        // mix mode: the first batch caller parks the rendezvous and waits
        // (returns None); the concurrent caller renders and notifies, winning
        // with its own inputs (`self._inputs | inputs`).
        let end = Arc::new(end_with_template("hello:{{name}}"));
        set_mix(&end);

        let waiter = Arc::clone(&end);
        let waiting = tokio::spawn(async move {
            waiter
                .invoke(json!({"name": "a"}), node_api(&[]), None)
                .await
        });

        // Let the waiter park the batch processor, then arrive as the second
        // caller (the env default is a 5s wait, so this is the notify path).
        let mut parked = false;
        for _ in 0..10_000 {
            if end
                .batch_template
                .lock()
                .map(|slot| slot.is_some())
                .unwrap_or(false)
            {
                parked = true;
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(parked, "the waiter never parked the batch processor");

        let rendered = end
            .invoke(json!({"name": "b"}), node_api(&[]), None)
            .await
            .expect("second caller");
        assert_eq!(rendered, json!({"response": "hello:b"}));

        let waited = waiting.await.expect("join").expect("waiter");
        assert_eq!(waited, Value::Null, "the waiter yields to the renderer");
        // Both sides cleared the slot.
        assert!(end
            .batch_template
            .lock()
            .map(|slot| slot.is_none())
            .unwrap_or(false));
    }

    #[tokio::test]
    async fn render_is_independent_per_call_without_mix() {
        // Without `set_mix` every caller renders its own response — no
        // rendezvous at all (end_comp.py:216-218 falls through to the shared
        // tail).
        let end = end_with_template("hello:{{name}}");
        let first = end
            .invoke(json!({"name": "a"}), node_api(&[]), None)
            .await
            .expect("first");
        let second = end
            .invoke(json!({"name": "b"}), node_api(&[]), None)
            .await
            .expect("second");
        assert_eq!(first, json!({"response": "hello:a"}));
        assert_eq!(second, json!({"response": "hello:b"}));
        assert!(end.template().expect("template").current_position() == 0);
    }

    #[test]
    fn render_inputs_split_generators_out_of_the_stream_tree() {
        // `End.transform`'s input shape: the generators move to the side table
        // keyed by `format_path`, the skeleton keeps the structure.
        let frames: GraphStream<Value> = Box::pin(futures::stream::iter(vec![Ok(json!(7))]));
        let inputs = RenderInputs::from_input_value(InputValue::Map(IndexMap::from([
            ("n".to_string(), InputValue::Stream(frames)),
            (
                "a".to_string(),
                InputValue::Map(IndexMap::from([(
                    "b".to_string(),
                    InputValue::Value(json!(1)),
                )])),
            ),
        ])));
        let RenderInputs::Stream { skeleton, streams, .. } = &inputs else {
            panic!("stream inputs");
        };
        assert_eq!(skeleton, &json!({"a": {"b": 1}, "n": null}));
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].0, "n");

        // `has` finds both a generator path and a nested value path.
        assert!(inputs.has("n"));
        assert!(inputs.has("a.b"));
        assert!(inputs.has("a"));
        assert!(!inputs.has("missing"));
        // The skeleton's `null` slot is "absent", not a value.
        assert!(!inputs.has("other"));
    }

    #[tokio::test]
    async fn consuming_the_leftovers_drains_generators() {
        // `_consume_all_iterators` (end_comp.py:311-354) on the generators a
        // render never took.
        let frames: GraphStream<Value> =
            Box::pin(futures::stream::iter(vec![Ok(json!(1)), Ok(json!(2))]));
        let mut inputs = RenderInputs::from_input_value(InputValue::Map(IndexMap::from([(
            "value".to_string(),
            InputValue::Stream(frames),
        )])));
        let ctx = RenderContext::of(&node_api(&[]));
        inputs.consume_all(&ctx).await;
        let RenderInputs::Stream { streams, .. } = &inputs else {
            panic!("stream inputs");
        };
        assert!(streams.is_empty(), "every generator was drained");
    }

    // =====================================================================
    // e2e: `tests/unit_tests/core/component/test_end.py` (16 cases)
    // =====================================================================
    //
    // Everything above tests [`End`] in isolation. The cases below are the 1:1
    // port of `test_end.py`: each builds a real [`Workflow`] (`Start` -> ... ->
    // `End`) and runs it through the facade. That is where the vertex's probe
    // wiring (`set_mix`, `template_data_source_count`, `set_data_source_count`)
    // and the `END_NODE_STREAM` framing actually get exercised — the unit tests
    // above cannot reach either.
    //
    // The mock nodes follow `tests/unit_tests/core/workflow/mock_nodes.py`
    // (`Node1` ¶30, `MockStreamCmp` ¶23, `StreamCompNode` ¶158,
    // `ComputeComponent2` ¶324). `ComputeComponent2`'s `collect`/`transform`
    // arms are exercised by `test_workflow.py`'s collector/transformer cases,
    // not by `test_end.py`; only its `invoke`/`stream` arms are needed here.

    use crate::common::constants::END_NODE_STREAM as END_STREAM_TYPE;
    use crate::graph::EdgeSource;
    use crate::session::internal::{BaseSession, WorkflowSession};
    use crate::session::stream::{OutputSchema, StreamMode};
    use crate::workflow::base::{WorkflowCard, WorkflowExecutionState};
    use crate::workflow::components::{ComponentAbility, Start};
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::workflow::Workflow;

    /// `mock_nodes.py`'s `Node1` / `MockStartNode` / `MockEndNode` — `return
    /// inputs` (`mock_nodes.py:30,38,47`).
    #[derive(Clone)]
    struct E2eIdentity;

    #[async_trait]
    impl ComponentExecutable for E2eIdentity {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }
    }

    impl ComponentComposable for E2eIdentity {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// `mock_nodes.py`'s `MockStreamCmp` (`test_end.py:23-25`) and
    /// `MockStreamNode` (`test_end.py:244-246`) — `stream` emits the resolved
    /// inputs as its only frame.
    #[derive(Clone)]
    struct E2eStreamPassThrough;

    #[async_trait]
    impl ComponentExecutable for E2eStreamPassThrough {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            Ok(Box::pin(futures::stream::iter(vec![Ok(inputs)])))
        }
    }

    impl ComponentComposable for E2eStreamPassThrough {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// Python `i * inputs["value"]` (`mock_nodes.py:165`) for the integer
    /// payloads these cases use.
    fn scale(value: &Value, i: i64) -> Value {
        match value.as_i64() {
            Some(v) => json!(i * v),
            None => Value::Null,
        }
    }

    /// Python `int(a) + int(b)` (`mock_nodes.py:341`).
    fn plus(a: &Value, b: &Value) -> Value {
        match (a.as_i64(), b.as_i64()) {
            (Some(x), Some(y)) => json!(x + y),
            _ => Value::Null,
        }
    }

    /// `mock_nodes.py`'s `StreamCompNode` (`mock_nodes.py:158-166`): a `null`
    /// input yields a bare `1`; otherwise `1..3` scaled frames.
    #[derive(Clone, Copy)]
    struct E2eStreamCounter;

    #[async_trait]
    impl ComponentExecutable for E2eStreamCounter {
        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let frames: Vec<Result<Value, BaseError>> = if inputs.is_null() {
                vec![Ok(json!(1))]
            } else {
                let value = inputs.get("value").cloned().unwrap_or(Value::Null);
                (1..3)
                    .map(|i| Ok(json!({"value": scale(&value, i)})))
                    .collect()
            };
            Ok(Box::pin(futures::stream::iter(frames)))
        }
    }

    impl ComponentComposable for E2eStreamCounter {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(*self)
        }
    }

    /// `mock_nodes.py`'s `ComputeComponent2` (`mock_nodes.py:324-378`), the
    /// `invoke` + `stream` arms.
    #[derive(Clone, Copy)]
    struct E2eCompute2;

    #[async_trait]
    impl ComponentExecutable for E2eCompute2 {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
            let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
            Ok(json!({"result": a + b}))
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let a = inputs.get("a").cloned().unwrap_or(Value::Null);
            let b = inputs.get("b").cloned().unwrap_or(Value::Null);
            let frames: Vec<Result<Value, BaseError>> = match &a {
                Value::Array(items) => {
                    let mut out = vec![Ok(json!({"b": b})), Ok(json!({"op": "+"}))];
                    for item in items {
                        out.push(Ok(json!({"a": item})));
                        out.push(Ok(json!({"result": plus(item, &b)})));
                    }
                    out
                }
                _ => vec![
                    Ok(json!({"a": a})),
                    Ok(json!({"op": "+"})),
                    Ok(json!({"b": b})),
                    Ok(json!({"result": plus(&a, &b)})),
                ],
            };
            Ok(Box::pin(futures::stream::iter(frames)))
        }
    }

    impl ComponentComposable for E2eCompute2 {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(*self)
        }
    }

    /// The carrier `create_workflow_session()` of `test_end.py` — a bare
    /// session with a fresh UUID (the same stand-in the workflow.rs tests use).
    fn e2e_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    /// `create_workflow_session(envs={...})` (`test_end.py:287,324`) — the
    /// envs are inherited by the workflow session the facade builds.
    fn e2e_session_with_env(key: &str, value: Value) -> Arc<dyn BaseSession> {
        let session = e2e_session();
        session.config().set_env(key, value);
        session
    }

    fn e2e_workflow() -> Workflow {
        Workflow::new(WorkflowCard::default())
    }

    /// `flow.stream(..., stream_modes=[BaseStreamMode.OUTPUT])` collected into
    /// a `Vec` (the crate's stream surface is callback-based).
    async fn e2e_chunks(
        flow: &mut Workflow,
        inputs: Value,
        session: Arc<dyn BaseSession>,
    ) -> Vec<OutputSchema> {
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(inputs, session, None, Some(vec![StreamMode::Output]), move |chunk| {
            sink.lock().expect("lock").push(chunk);
        })
        .await
        .expect("stream");
        let out = chunks.lock().expect("lock").clone();
        out
    }

    /// The `(type, index, payload)` triples `test_end.py` asserts on (the
    /// `OutputSchema` carries no other field the cases care about).
    fn e2e_frames(chunks: &[OutputSchema]) -> Vec<(&str, u32, Value)> {
        chunks
            .iter()
            .map(|c| (c.type_.as_str(), c.index, c.payload.clone()))
            .collect()
    }

    fn end_conf(template: &str) -> End {
        End::new(Some(json!({"responseTemplate": template}))).expect("valid conf")
    }

    #[tokio::test]
    async fn e2e_simple_template_workflow() {
        // test_end.py:28-47 — start -> a -> end, the template variable resolved
        // off the start node's outputs.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({
                "query": "${a}",
                "response_node": "${response_mode}",
                "d": "${b}",
            })),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &E2eIdentity,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.d}", "ac": "${start.d}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        let end = end_conf("hello:{{end_input}}");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"end_input": "${start.d}", "response_mode": "${start.response_node}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");

        let res = flow
            .invoke(json!({"a": 1, "b": "haha"}), e2e_session(), None)
            .await
            .expect("invoke");
        assert_eq!(res.result, json!({"response": "hello:haha"}));
    }

    #[tokio::test]
    async fn e2e_end_invoke_template() {
        // test_end.py:50-59 — `conf={"response_template": ...}` exercises the
        // pydantic field-name alias.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"query": "${user_inputs.query}", "content": "${user_inputs.content}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(Some(json!({"response_template": "渲染结果:{{param1}},{{param2}}"})))
            .expect("valid conf");
        flow.set_end_comp(
            "e",
            &end,
            Some(json!({"param1": "${s.query}", "param2": "${s.content}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("s".into()), "e")
            .expect("s -> e");

        let res = flow
            .invoke(
                json!({"user_inputs": {"query": "你好", "content": "杭州"}}),
                e2e_session(),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(res.result, json!({"response": "渲染结果:你好,杭州"}));
    }

    #[tokio::test]
    async fn e2e_end_invoke_no_template() {
        // test_end.py:62-70 — `conf={}` is "no template": the resolved inputs
        // ride out under `output`.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"query": "${user_inputs.query}", "content": "${user_inputs.content}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(Some(json!({}))).expect("falsy conf");
        flow.set_end_comp(
            "e",
            &end,
            Some(json!({"param1": "${s.query}", "param2": "${s.content}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("s".into()), "e")
            .expect("s -> e");

        let res = flow
            .invoke(
                json!({"user_inputs": {"query": "你好", "content": "杭州"}}),
                e2e_session(),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(res.result, json!({"output": {"param1": "你好", "param2": "杭州"}}));
    }

    #[tokio::test]
    async fn e2e_end_stream_template() {
        // test_end.py:73-94 — streaming template: one `END_NODE_STREAM` frame
        // per segment, the index carried by the component itself.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"query": "${user_inputs.query}", "content": "${user_inputs.content}"})),
            None,
            None,
        )
        .expect("set start");
        let end = end_conf("渲染结果:{{param1}},{{param2}}");
        flow.set_end_comp(
            "e",
            &end,
            Some(json!({"param1": "${s.query}", "param2": "${s.content}"})),
            None,
            None,
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("s".into()), "e")
            .expect("s -> e");

        let chunks = e2e_chunks(
            &mut flow,
            json!({"user_inputs": {"query": "你好", "content": "杭州"}}),
            e2e_session(),
        )
        .await;
        assert_eq!(
            e2e_frames(&chunks),
            vec![
                (END_STREAM_TYPE, 0, json!({"response": "渲染结果:"})),
                (END_STREAM_TYPE, 1, json!({"response": "你好"})),
                (END_STREAM_TYPE, 2, json!({"response": ","})),
                (END_STREAM_TYPE, 3, json!({"response": "杭州"})),
            ]
        );
    }

    #[tokio::test]
    async fn e2e_end_stream_no_template() {
        // test_end.py:97-118 — the non-template streaming arm yields one
        // `{"output": {key: value}}` dict per input key; those are NOT
        // `OutputSchema`-shaped, so the vertex frames them with its own
        // running index.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"query": "${user_inputs.query}", "content": "${user_inputs.content}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(Some(json!({}))).expect("falsy conf");
        flow.set_end_comp(
            "e",
            &end,
            Some(json!({"param1": "${s.query}", "param2": "${s.content}"})),
            None,
            None,
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("s".into()), "e")
            .expect("s -> e");

        let chunks = e2e_chunks(
            &mut flow,
            json!({"user_inputs": {"query": "你好", "content": "杭州"}}),
            e2e_session(),
        )
        .await;
        assert_eq!(
            e2e_frames(&chunks),
            vec![
                (END_STREAM_TYPE, 0, json!({"output": {"param1": "你好"}})),
                (END_STREAM_TYPE, 1, json!({"output": {"param2": "杭州"}})),
            ]
        );
    }

    #[tokio::test]
    async fn e2e_end_transform() {
        // test_end.py:121-145 — a `[STREAM]` upstream node + `stream_connection`
        // makes the end node a TRANSFORM: the frames match the template case.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"query": "${user_inputs.query}", "content": "${user_inputs.content}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "n",
            &E2eStreamPassThrough,
            AddWorkflowCompArgs {
                wait_for_all: Some(true),
                inputs_schema: Some(json!({"param1": "${s.query}", "param2": "${s.content}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                ..Default::default()
            },
        )
        .expect("add n");
        let end = end_conf("渲染结果:{{param1}},{{param2}}");
        flow.set_end_comp(
            "e",
            &end,
            None,
            None,
            Some(json!({"param1": "${n.param1}", "param2": "${n.param2}"})),
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("s".into()), "n")
            .expect("s -> n");
        flow.add_stream_connection("n", "e").expect("n =stream> e");

        let chunks = e2e_chunks(
            &mut flow,
            json!({"user_inputs": {"query": "你好", "content": "杭州"}}),
            e2e_session(),
        )
        .await;
        assert_eq!(
            e2e_frames(&chunks),
            vec![
                (END_STREAM_TYPE, 0, json!({"response": "渲染结果:"})),
                (END_STREAM_TYPE, 1, json!({"response": "你好"})),
                (END_STREAM_TYPE, 2, json!({"response": ","})),
                (END_STREAM_TYPE, 3, json!({"response": "杭州"})),
            ]
        );
    }

    #[tokio::test]
    async fn e2e_simple_output_schema_workflow() {
        // test_end.py:148-168 — `End()` with no conf under a batch edge.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({
                "query": "${a}",
                "response_node": "${response_mode}",
                "d": "${b}",
            })),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &E2eIdentity,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.d}", "ac": "${start.d}"})),
                ..Default::default()
            },
        )
        .expect("add a");
        let end = End::new(None).expect("no conf");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"end_input": "${start.d}", "response_mode": "${start.response_node}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");

        let res = flow
            .invoke(json!({"a": 1, "b": "haha"}), e2e_session(), None)
            .await
            .expect("invoke");
        assert_eq!(res.result, json!({"output": {"end_input": "haha"}}));
    }

    #[tokio::test]
    async fn e2e_end_stream_workflow() {
        // test_end.py:171-198 — `[STREAM]` counter node feeding the end node's
        // STREAM ability; the variable frame carries the RAW value (`1`), not
        // its string form.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({
                "query": "${a}",
                "response_node": "${response_mode}",
                "d": "${a}",
            })),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &E2eStreamCounter,
            AddWorkflowCompArgs {
                wait_for_all: Some(true),
                inputs_schema: Some(json!({"value": "${a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                ..Default::default()
            },
        )
        .expect("add a");
        let end = end_conf("hello:{{end_input}}");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"end_input": "${start.d}"})),
            None,
            None,
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_stream_connection("a", "end").expect("a =stream> end");

        let chunks = e2e_chunks(&mut flow, json!({"a": 1, "b": "haha"}), e2e_session()).await;
        assert_eq!(
            e2e_frames(&chunks),
            vec![
                (END_STREAM_TYPE, 0, json!({"response": "hello:"})),
                (END_STREAM_TYPE, 1, json!({"response": 1})),
            ]
        );
    }

    #[tokio::test]
    async fn e2e_end_batch_stream_workflow() {
        // test_end.py:200-240 — `stream_inputs_schema` projects a per-path
        // generator out of the upstream frames; the template drains it.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({
                "query": "${a}",
                "response_node": "${response_mode}",
                "d": "${a}",
            })),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &E2eStreamCounter,
            AddWorkflowCompArgs {
                wait_for_all: Some(true),
                inputs_schema: Some(json!({"value": "${a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                ..Default::default()
            },
        )
        .expect("add a");
        let end = end_conf("hello:{{value}}");
        flow.set_end_comp(
            "end",
            &end,
            None,
            None,
            Some(json!({"value": "${a.value}"})),
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_stream_connection("a", "end").expect("a =stream> end");

        let chunks = e2e_chunks(&mut flow, json!({"a": 1, "b": "haha"}), e2e_session()).await;
        assert_eq!(
            e2e_frames(&chunks),
            vec![
                (END_STREAM_TYPE, 0, json!({"response": "hello:"})),
                (END_STREAM_TYPE, 1, json!({"response": 1})),
                (END_STREAM_TYPE, 2, json!({"response": 2})),
            ]
        );
    }

    #[tokio::test]
    async fn e2e_end_no_streaming_no_template() {
        // test_end.py:249-259 — no `response_mode`: the end node is
        // `[INVOKE, COLLECT]`, and the collect arm drains each projected
        // generator into a bare `{path: value}` chunk.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        let end = End::new(None).expect("no conf");
        flow.set_end_comp(
            "end",
            &end,
            None,
            None,
            Some(json!({"a": "${stream.a}", "b": "${stream.b}"})),
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "stream",
            &E2eStreamPassThrough,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add stream");
        flow.add_connection(EdgeSource::Single("start".into()), "stream")
            .expect("start -> stream");
        flow.add_stream_connection("stream", "end")
            .expect("stream =stream> end");

        let res = flow
            .invoke(json!({"user_input": {"a": 1, "b": 2}}), e2e_session(), None)
            .await
            .expect("invoke");
        assert_eq!(res.result, json!({"output": [{"a": 1}, {"b": 2}]}));
    }

    #[tokio::test]
    async fn e2e_end_template_001() {
        // test_end.py:262-295 — streaming + unmatched `{{custom.result}}`: the
        // static text is the first frame, and the short position timeout keeps
        // the render from waiting for the variable that never arrives.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出:{{custom.result}}");
        flow.set_end_comp("end", &end, None, None, None, None, Some("streaming"), None)
            .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_connection(EdgeSource::Single("custom".into()), "end")
            .expect("custom -> end");

        let session = e2e_session_with_env(
            crate::session::constants::END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY,
            json!(0.05),
        );
        let res = flow
            .invoke(json!({"user_input": {"a": 1, "b": 2}}), session, None)
            .await
            .expect("invoke");
        assert_eq!(res.state, WorkflowExecutionState::Completed);
        let chunks = res.result.as_array().expect("chunks");
        assert!(!chunks.is_empty(), "expected non-empty result");
        assert_eq!(
            chunks[0],
            json!({"type": END_STREAM_TYPE, "index": 0, "payload": {"response": "输出:"}})
        );
    }

    #[tokio::test]
    async fn e2e_end_template_002() {
        // test_end.py:298-333 — the same graph through `stream()`.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出是:{{custom.result}}");
        flow.set_end_comp("end", &end, None, None, None, None, Some("streaming"), None)
            .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_connection(EdgeSource::Single("custom".into()), "end")
            .expect("custom -> end");

        let session = e2e_session_with_env(
            crate::session::constants::END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY,
            json!(0.05),
        );
        let chunks = e2e_chunks(&mut flow, json!({"user_input": {"a": 1, "b": 2}}), session).await;
        assert!(!chunks.is_empty(), "expected at least one chunk");
        assert_eq!(chunks[0].type_, END_STREAM_TYPE);
        assert_eq!(chunks[0].payload["response"], json!("输出是:"));
    }

    #[tokio::test]
    async fn e2e_end_template_013() {
        // test_end.py:336-365 — non-streaming invoke: the workflow result holds
        // the rendered response.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出:{{custom.result}}");
        flow.set_end_comp("end", &end, None, None, None, None, None, None)
            .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_connection(EdgeSource::Single("custom".into()), "end")
            .expect("custom -> end");

        let res = flow
            .invoke(json!({"user_input": {"a": 1, "b": 2}}), e2e_session(), None)
            .await
            .expect("invoke");
        assert_eq!(res.state, WorkflowExecutionState::Completed);
        assert_eq!(res.result, json!({"response": "输出:"}));
    }

    #[tokio::test]
    async fn e2e_end_template_014() {
        // test_end.py:368-402 — non-streaming mode consumed through `stream()`:
        // the single chunk is the `workflow_final` frame.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出:{{custom.result}}");
        flow.set_end_comp("end", &end, None, None, None, None, None, None)
            .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_connection(EdgeSource::Single("custom".into()), "end")
            .expect("custom -> end");

        let chunks = e2e_chunks(&mut flow, json!({"user_input": {"a": 1, "b": 2}}), e2e_session()).await;
        assert!(!chunks.is_empty(), "expected at least one chunk");
        assert_eq!(chunks[0].type_, "workflow_final");
        assert_eq!(chunks[0].payload["response"], json!("输出:"));
    }

    #[tokio::test]
    async fn e2e_end_template_017() {
        // test_end.py:405-445 — `stream_inputs_schema` + stream(): every
        // template variable resolves, and the collected result is the
        // `workflow_final` frame.
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出:{{a}}{{op}}{{b}}={{end_result}}");
        flow.set_end_comp(
            "end",
            &end,
            None,
            None,
            Some(json!({
                "op": "${custom.op}",
                "a": "${custom.a}",
                "b": "${custom.b}",
                "end_result": "${custom.result}",
            })),
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_stream_connection("custom", "end")
            .expect("custom =stream> end");

        let chunks = e2e_chunks(
            &mut flow,
            json!({"user_input": {"a": 1, "b": 2, "op": "+"}}),
            e2e_session(),
        )
        .await;
        assert!(!chunks.is_empty(), "expected at least one chunk");
        assert_eq!(chunks[0].type_, "workflow_final");
        assert_eq!(chunks[0].payload["response"], json!("输出:1+2=3"));
    }

    #[tokio::test]
    async fn e2e_end_template_019() {
        // test_end.py:448-483 — the same graph through invoke().
        let mut flow = e2e_workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_input.a}", "b": "${user_input.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "custom",
            &E2eCompute2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        let end = end_conf("输出:{{a}}{{op}}{{b}}={{end_result}}");
        flow.set_end_comp(
            "end",
            &end,
            None,
            None,
            Some(json!({
                "op": "${custom.op}",
                "a": "${custom.a}",
                "b": "${custom.b}",
                "end_result": "${custom.result}",
            })),
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "custom")
            .expect("start -> custom");
        flow.add_stream_connection("custom", "end")
            .expect("custom =stream> end");

        let res = flow
            .invoke(json!({"user_input": {"a": 1, "b": 2, "op": "+"}}), e2e_session(), None)
            .await
            .expect("invoke");
        assert_eq!(res.state, WorkflowExecutionState::Completed);
        assert_eq!(res.result, json!({"response": "输出:1+2=3"}));
    }
}
