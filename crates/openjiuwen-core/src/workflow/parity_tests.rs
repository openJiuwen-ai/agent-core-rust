//! Python-parity e2e cases for `test_workflow.py`, one Rust test per Python case.
//!
//! **Convention (方案与计划 §6.1).** Every test here mirrors one Python case
//! 1:1 and cites it in its doc comment (`test_workflow.py:NNN …`). The suite is
//! deliberately separate from the facade's unit tests in `workflow/workflow.rs`:
//! those pin the `Workflow` facade's own behaviour (argument marshalling,
//! schema validation, error mapping) and belong next to it; these are
//! black-box runs of a whole workflow and would otherwise swamp that module
//! (it had grown to ~6.4k lines of tests against ~1k of code before the split).
//!
//! Fixtures shared by two or more families — the `mock_nodes.py` component mocks
//! and the session carriers — live in `super::test_fixtures`, which
//! `workflow/workflow.rs`'s facade tests import from too. A fixture used by one
//! family only stays next to its cases here (the loop family's
//! `AdvancedLoopHandle` / `CheckedAddTenNode` / `drive_loop_interactive` …).
//!
//! Splitting rule for new work: a test that cites a Python case goes here; a
//! test that asserts on the facade's own API stays in `workflow.rs`.
//!
//! Status: every Python-cited e2e has been moved; `workflow.rs` now holds only
//! the `Workflow` facade's own unit tests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use crate::common::constants::INTERACTION;
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::graph::graph::EdgeSource;
use crate::graph::io::ComponentAbility;
use crate::graph::pregel::router::SessionFnSelector;
use crate::session::constants::{FORCE_DEL_WORKFLOW_STATE_KEY, WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY};
use crate::session::interaction::InteractiveInput;
use crate::session::internal::BaseSession;
use crate::session::node_session_api::NodeSessionApi;
use crate::session::stream::{OutputSchema, StreamMode};
use crate::store::checkpoint::get_default_checkpointer;
use crate::workflow::base::{WorkflowCard, WorkflowExecutionState};
use crate::workflow::components::flow::{
    AdvancedLoopComponent, BranchComponent, BranchCondition, BranchRouter, End,
    IntermediateLoopVarCallback, LoopBreakComponent, LoopComponent, LoopGroup,
    LoopSetVariableComponent, OutputCallback, Start,
};
use crate::workflow::components::{
    ArrayCondition, ComponentComposable, ComponentExecutable, NumberCondition, SubWorkflowComponent,
};
use crate::workflow::engine::{execute_single_component, AddWorkflowCompArgs};
use crate::workflow::workflow::Workflow;

use super::test_fixtures::*;

/// `test_workflow.py:586 test_simple_stream_workflow` — the first of the
/// custom-streaming family. `start -> a -> end`, where `a` is a
/// [`StreamNode`] that writes its two `datas` entries as custom frames
/// while `invoke` runs.
///
/// Python iterates `flow.stream(...)` with **no** `stream_modes`
/// argument and filters on `isinstance(chunk, CustomSchema)`, asserting
/// each frame in order: `{"id": 1, "data": "1"}` then `{"id": 2, "data":
/// "2"}`. The default mode set is Output + Trace + Custom, so the custom
/// writer exists; the Rust test asks for the same default (`None`) and
/// filters frames on the `"custom"` type, which is the tag
/// [`NodeSessionApi::write_custom_stream`] puts on them.
#[tokio::test]
async fn simple_stream_workflow_yields_the_nodes_custom_frames_in_order() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamNode {
            datas: vec![json!({"id": 1, "data": "1"}), json!({"id": 2, "data": "2"})],
        },
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    for (source, target) in [("start", "a"), ("a", "end")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"a": 1, "b": "haha"}),
        create_workflow_session(),
        None,
        None,
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let custom: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .filter(|chunk| chunk.type_ == "custom")
        .map(|chunk| chunk.payload.clone())
        .collect();
    assert_eq!(
        custom,
        vec![json!({"id": 1, "data": "1"}), json!({"id": 2, "data": "2"})]
    );
}
/// `test_workflow.py:619 test_seq_exec_stream_workflow` — the same shape
/// with **two** [`StreamNode`]s in sequence: `start -> a -> b -> end`,
/// where `b` reads its inputs from `a` (`ba: "${a.aa}"`, `bc:
/// "${a.ac}"`), so the chain is genuinely sequential.
///
/// Both nodes' frames carry their own `node_id`, and Python keeps a
/// per-node index (`index_dict`) so each node's frames are asserted in
/// order regardless of how the two nodes' frames interleave. The Rust test
/// does the same by grouping the custom frames by `payload["node_id"]` and
/// comparing each group against that node's expected list.
#[tokio::test]
async fn seq_exec_stream_workflow_keeps_each_nodes_frames_in_order() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamNode {
            datas: vec![
                json!({"node_id": "a", "id": 1, "data": "1"}),
                json!({"node_id": "a", "id": 2, "data": "2"}),
            ],
        },
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &StreamNode {
            datas: vec![
                json!({"node_id": "b", "id": 1, "data": "1"}),
                json!({"node_id": "b", "id": 2, "data": "2"}),
            ],
        },
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"ba": "${a.aa}", "bc": "${a.ac}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${b.ba}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    for (source, target) in [("start", "a"), ("a", "b"), ("b", "end")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"a": 1, "b": "haha"}),
        create_workflow_session(),
        None,
        None,
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let custom = chunks.lock().expect("lock").clone();
    let custom: Vec<&Value> = custom
        .iter()
        .filter(|chunk| chunk.type_ == "custom")
        .map(|chunk| &chunk.payload)
        .collect();
    for (node_id, expected) in [
        (
            "a",
            vec![
                json!({"node_id": "a", "id": 1, "data": "1"}),
                json!({"node_id": "a", "id": 2, "data": "2"}),
            ],
        ),
        (
            "b",
            vec![
                json!({"node_id": "b", "id": 1, "data": "1"}),
                json!({"node_id": "b", "id": 2, "data": "2"}),
            ],
        ),
    ] {
        let actual: Vec<Value> = custom
            .iter()
            .filter(|payload| payload["node_id"] == json!(node_id))
            .map(|payload| (*payload).clone())
            .collect();
        assert_eq!(actual, expected, "frames of node {node_id}");
    }
}
/// `test_workflow.py:671 test_parallel_exec_stream_workflow` — the fan-out
/// sibling of the case above: `start` feeds **both** `a` and `b`, and the
/// two [`StreamNode`]s both feed `end`.
///
/// `b` reads from `start` (`ba: "${start.b}"`, `bc: "${start.d}"`) rather
/// than from `a`, so the two producers are genuinely independent and their
/// frames may interleave — which is exactly why Python again asserts
/// per-node via `index_dict` instead of on the whole sequence. The Rust
/// test groups by `payload["node_id"]` the same way.
#[tokio::test]
async fn parallel_exec_stream_workflow_keeps_each_nodes_frames_in_order() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamNode {
            datas: vec![
                json!({"node_id": "a", "id": 1, "data": "1"}),
                json!({"node_id": "a", "id": 2, "data": "2"}),
            ],
        },
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &StreamNode {
            datas: vec![
                json!({"node_id": "b", "id": 1, "data": "1"}),
                json!({"node_id": "b", "id": 2, "data": "2"}),
            ],
        },
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"ba": "${start.b}", "bc": "${start.d}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${b.ba}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    for (source, target) in [("start", "a"), ("start", "b"), ("a", "end"), ("b", "end")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"a": 1, "b": "haha"}),
        create_workflow_session(),
        None,
        None,
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let custom = chunks.lock().expect("lock").clone();
    let custom: Vec<&Value> = custom
        .iter()
        .filter(|chunk| chunk.type_ == "custom")
        .map(|chunk| &chunk.payload)
        .collect();
    for node_id in ["a", "b"] {
        let actual: Vec<Value> = custom
            .iter()
            .filter(|payload| payload["node_id"] == json!(node_id))
            .map(|payload| (*payload).clone())
            .collect();
        assert_eq!(
            actual,
            vec![
                json!({"node_id": node_id, "id": 1, "data": "1"}),
                json!({"node_id": node_id, "id": 2, "data": "2"}),
            ],
            "frames of node {node_id}"
        );
    }
}
/// `test_workflow.py:724 test_sub_stream_workflow` — custom frames
/// produced **inside a sub-workflow** must reach the parent's stream.
///
/// The sub-workflow is `sub_start -> sub_a -> sub_end` with `sub_a` a
/// [`StreamNode`]; the parent wraps it in a [`SubWorkflowComponent`] and
/// exposes it as node `a` (`start -> a -> end`). Python streams the parent
/// with `stream_modes=[BaseStreamMode.CUSTOM]` — **only** Custom — and
/// asserts each custom chunk in order; the expected frames carry
/// `node_id: "sub_start"` (the ids inside the sub graph).
///
/// The Rust test asks for the same single mode, so it also pins that a
/// custom-only parent stream still carries the sub-workflow's frames (the
/// sub session inherits the parent's writer set).
#[tokio::test]
async fn sub_stream_workflow_forwards_the_sub_graph_custom_frames() {
    let mut subflow = Workflow::new(WorkflowCard {
        id: "test_sub_stream_workflow_sub".to_string(),
        ..Default::default()
    });
    subflow
        .set_start_comp(
            "sub_start",
            &IdentityNode,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("sub start");
    subflow
        .add_workflow_comp(
            "sub_a",
            &StreamNode {
                datas: vec![
                    json!({"node_id": "sub_start", "id": 1, "data": "1"}),
                    json!({"node_id": "sub_start", "id": 2, "data": "2"}),
                ],
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${sub_start.a}", "ac": "${sub_start.c}"})),
                ..Default::default()
            },
        )
        .expect("sub a");
    subflow
        .set_end_comp(
            "sub_end",
            &IdentityNode,
            Some(json!({"result": "${sub_a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("sub end");
    for (source, target) in [("sub_start", "sub_a"), ("sub_a", "sub_end")] {
        subflow
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("sub connection");
    }

    let sub_comp = SubWorkflowComponent::new(subflow, false);
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &sub_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    for (source, target) in [("start", "a"), ("a", "end")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"a": 1, "b": "haha"}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Custom]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let custom: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .filter(|chunk| chunk.type_ == "custom")
        .map(|chunk| chunk.payload.clone())
        .collect();
    assert_eq!(
        custom,
        vec![
            json!({"node_id": "sub_start", "id": 1, "data": "1"}),
            json!({"node_id": "sub_start", "id": 2, "data": "2"}),
        ]
    );
}
/// `test_workflow.py:871 test_stream_comp_workflow` — the first
/// **component-to-component streaming** case: `start -> a --> b -> end`
/// where the `a -> b` edge is a *stream* edge rather than a data edge.
///
/// `a` is a `StreamCompNode` (`comp_ability=[STREAM]`): batch in, stream
/// out — it emits `{"value": i * inputs["value"]}` for `i` in `1..=2`. `b`
/// is a `CollectCompNode` (`comp_ability=[COLLECT]`): stream in, batch out
/// — it drains the stream and returns the sum. `invoke({"a": 1})` therefore
/// carries `1 * (1 + 2) == 3` into the end node as `{"result1": 3}`
/// (Python asserts `idx * sum(range(1, 3))`).
///
/// Two schema layers are in play at once: `inputs_schema` describes the
/// *batch* projection (`b`'s `value1` reads `${a.value}`), while
/// `stream_inputs_schema` describes how each *chunk* is projected before
/// the consumer sees it (`b`'s `value` leaf is fed `${a.value}` of every
/// frame). The collect fixture's `value` leaf therefore arrives as a parked
/// chunk stream yielding the numbers `1` and `2`.
#[tokio::test]
async fn stream_comp_workflow_collects_the_producers_chunks() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value": "${start.a}"})),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CollectCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value1": "${a.value}"})),
            stream_inputs_schema: Some(json!({"value": "${a.value}"})),
            comp_ability: Some(vec![ComponentAbility::Collect]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result1": "${b.value}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start->a");
    flow.add_stream_connection("a", "b").expect("a->b (stream)");
    flow.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b->end");

    let idx = 1;
    let out = flow
        .invoke(json!({"a": idx}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result1": idx * 3}));
}
/// `test_workflow.py:889 test_transform_workflow` — `start -> a --> b --> c
/// -> end`, i.e. the previous case with a `TRANSFORM` node spliced into the
/// stream chain: `a` (stream out) `--> b` (stream in/out) `--> c` (stream
/// in, sum out) `-> end`.
///
/// `b` is a `TransformCompNode` (`comp_ability=[TRANSFORM]`,
/// `mock_nodes.py:222-243`): each chunk of its `value` leaf is re-wrapped
/// as `{"value": chunk}` and forwarded. The chunk count and their values
/// are unchanged, so `c` still sums `1 + 2` and the end node sees
/// `{"result": 3}` — the same assertion as the `STREAM -> COLLECT` case,
/// which is the point: a `TRANSFORM` hop is transparent to the values.
#[tokio::test]
async fn transform_workflow_passes_the_chunks_through_unchanged() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value": "${start.a}"})),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &TransformCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value1": "${a.value}"})),
            stream_inputs_schema: Some(json!({"value": "${a.value}"})),
            comp_ability: Some(vec![ComponentAbility::Transform]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "c",
        &CollectCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value1": "${b.value}"})),
            stream_inputs_schema: Some(json!({"value": "${b.value}"})),
            comp_ability: Some(vec![ComponentAbility::Collect]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add c");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${c.value}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start->a");
    flow.add_stream_connection("a", "b").expect("a->b (stream)");
    flow.add_stream_connection("b", "c").expect("b->c (stream)");
    flow.add_connection(EdgeSource::Single("c".to_string()), "end")
        .expect("c->end");

    let out = flow
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": 3}));
}
/// `test_workflow.py:914 test_five_transform_workflow` — `start -> a --> b
/// --> c --> d --> e --> f --> g -> end`: the previous case with **five**
/// `TRANSFORM` nodes chained instead of one.
///
/// Every hop re-wraps each chunk as `{"value": chunk}`, so the payload is
/// unchanged down the whole chain and `g` (the `CollectCompNode`) still sums
/// `1 + 2 == 3`. The point of the case is that a long chain of stream hops
/// neither drops nor reorders a chunk — six stream edges in series.
#[tokio::test]
async fn five_transform_workflow_keeps_the_chunks_along_the_whole_chain() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${a}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &StreamCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value": "${start.a}"})),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add a");
    // b -> c -> d -> e -> f, each a TRANSFORM reading the previous hop.
    for (id, source) in [("b", "a"), ("c", "b"), ("d", "c"), ("e", "d"), ("f", "e")] {
        flow.add_workflow_comp(
            id,
            &TransformCompNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value1": format!("${{{source}.value}}")})),
                stream_inputs_schema: Some(json!({"value": format!("${{{source}.value}}")})),
                comp_ability: Some(vec![ComponentAbility::Transform]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add transform hop");
    }
    flow.add_workflow_comp(
        "g",
        &CollectCompNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value1": "${f.value}"})),
            stream_inputs_schema: Some(json!({"value": "${f.value}"})),
            comp_ability: Some(vec![ComponentAbility::Collect]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add g");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${g.value}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start->a");
    for (source, target) in [
        ("a", "b"),
        ("b", "c"),
        ("c", "d"),
        ("d", "e"),
        ("e", "f"),
        ("f", "g"),
    ] {
        flow.add_stream_connection(source, target)
            .expect("stream hop");
    }
    flow.add_connection(EdgeSource::Single("g".to_string()), "end")
        .expect("g->end");

    let out = flow
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": 3}));
}
/// `test_workflow.py:959 test_end_stream_with_parallel_stream_and_transform_inputs`
/// — a **streaming End node** fed by two producers at once: `A` (STREAM)
/// straight into the end node, and `B` (STREAM) into a `TRANSFORM` `C`
/// which forwards into the same end node.
///
/// The end node carries an `stream_inputs_schema` whose two entries are
/// **nested objects** (`result_a: {a, op, b, result}` from `A`, `result_c:
/// {…}` from `C`), and `response_mode="streaming"` turns those into the
/// `END_NODE_STREAM` wire frames (`end_comp.rs:1022-1035`) — one frame per
/// streamed leaf, `{"output": {"<entry>.<leaf>": value}}`.
///
/// `ComputeComponent2` announces `a + b` field by field (`a`, `op`, `b`,
/// `result`), so `1 + 2` streams out as four frames per producer and the
/// case asserts all eight, in order: `A`'s four first, then `C`'s four.
#[tokio::test]
async fn end_stream_with_parallel_stream_and_transform_inputs_yields_all_eight_frames() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start_id",
        &Start,
        Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "end_id",
        &End::default(),
        None,
        None,
        Some(json!({
            "result_a": {"a": "${A.a}", "op": "${A.op}", "b": "${A.b}", "result": "${A.result}"},
            "result_c": {"a": "${C.a}", "op": "${C.op}", "b": "${C.b}", "result": "${C.result}"},
        })),
        None,
        Some("streaming"),
        None,
    )
    .expect("set end");

    let component_inputs = json!({"a": "${start_id.a}", "b": "${start_id.b}"});
    for id in ["A", "B"] {
        flow.add_workflow_comp(
            id,
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(component_inputs.clone()),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add stream producer");
    }
    flow.add_workflow_comp(
        "C",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            stream_inputs_schema: Some(json!({
                "data": {"a": "${B.a}", "op": "${B.op}", "b": "${B.b}", "result": "${B.result}"},
            })),
            comp_ability: Some(vec![ComponentAbility::Transform]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add C");

    flow.add_connection(EdgeSource::Single("start_id".to_string()), "A")
        .expect("start->A");
    flow.add_connection(EdgeSource::Single("start_id".to_string()), "B")
        .expect("start->B");
    flow.add_stream_connection("A", "end_id")
        .expect("A->end (stream)");
    flow.add_stream_connection("B", "C").expect("B->C (stream)");
    flow.add_stream_connection("C", "end_id")
        .expect("C->end (stream)");

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"user_inputs": {"a": 1, "b": 2}}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let end_frames: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .filter(|chunk| chunk.type_ == "end node stream")
        .map(|chunk| chunk.payload.clone())
        .collect();
    let expected: Vec<Value> = [
        ("result_a", "a", json!(1)),
        ("result_a", "op", json!("+")),
        ("result_a", "b", json!(2)),
        ("result_a", "result", json!(3)),
        ("result_c", "a", json!(1)),
        ("result_c", "op", json!("+")),
        ("result_c", "b", json!(2)),
        ("result_c", "result", json!(3)),
    ]
    .into_iter()
    .map(|(entry, leaf, value)| json!({"output": {format!("{entry}.{leaf}"): value}}))
    .collect();
    assert_eq!(end_frames, expected);
}
/// `test_workflow.py:1002`
/// `test_end_stream_with_mixed_batch_and_stream_dual_ability_node` — batch
/// **and** stream feed one dual-ability `C`: `B` (INVOKE) → `C`
/// (TRANSFORM + STREAM) → `end`, in parallel with `A` (STREAM) → `C` over a
/// *stream* edge. `C` therefore emits both families at once — its own
/// `stream()` output (`a`/`op`/`b`/`result`, computed from `B.result = 3`)
/// and its `transform()` passthrough of `A`'s leaves
/// (`a_A`/`op_A`/`b_A`/`result_A`). The end node's eight *flat* leaves
/// become eight `END_NODE_STREAM` frames.
///
/// Faithful to Python's assertion shape (`:1036-1046`): `len(chunks) == 8`
/// plus **membership** for each expected frame — Python does *not* pin the
/// order here (unlike `:959`), so neither does this test.
#[tokio::test]
async fn end_stream_with_mixed_batch_and_stream_dual_ability_node_yields_eight_frames() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start_id",
        &Start,
        Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "end_id",
        &End::default(),
        None,
        None,
        Some(json!({
            "a": "${C.a}", "op": "${C.op}", "b": "${C.b}", "result": "${C.result}",
            "a_A": "${C.a_A}", "op_A": "${C.op_A}", "b_A": "${C.b_A}",
            "result_A": "${C.result_A}",
        })),
        None,
        Some("streaming"),
        None,
    )
    .expect("set end");

    let component_inputs = json!({"a": "${start_id.a}", "b": "${start_id.b}"});
    flow.add_workflow_comp(
        "A",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            inputs_schema: Some(component_inputs.clone()),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add A");
    flow.add_workflow_comp(
        "B",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            inputs_schema: Some(component_inputs.clone()),
            comp_ability: Some(vec![ComponentAbility::Invoke]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add B");
    flow.add_workflow_comp(
        "C",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"a": "${B.result}", "b": "${B.result}"})),
            stream_inputs_schema: Some(json!({
                "data": {
                    "a_A": "${A.a}", "op_A": "${A.op}",
                    "b_A": "${A.b}", "result_A": "${A.result}",
                },
            })),
            comp_ability: Some(vec![ComponentAbility::Transform, ComponentAbility::Stream]),
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add C");

    flow.add_connection(EdgeSource::Single("start_id".to_string()), "A")
        .expect("start->A");
    flow.add_connection(EdgeSource::Single("start_id".to_string()), "B")
        .expect("start->B");
    flow.add_stream_connection("A", "C").expect("A->C (stream)");
    flow.add_connection(EdgeSource::Single("B".to_string()), "C")
        .expect("B->C");
    flow.add_stream_connection("C", "end_id")
        .expect("C->end (stream)");

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"user_inputs": {"a": 1, "b": 2}}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let end_frames: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .filter(|chunk| chunk.type_ == "end node stream")
        .map(|chunk| chunk.payload.clone())
        .collect();
    // `C.stream()`'s family (from `B.result = 3`), then `C.transform()`'s
    // passthrough of `A`'s leaves (1, "+", 2, 3).
    let expected: Vec<Value> = [
        ("a", json!(3)),
        ("op", json!("+")),
        ("b", json!(3)),
        ("result", json!(6)),
        ("a_A", json!(1)),
        ("op_A", json!("+")),
        ("b_A", json!(2)),
        ("result_A", json!(3)),
    ]
    .into_iter()
    .map(|(leaf, value)| json!({"output": {leaf: value}}))
    .collect();
    assert_eq!(end_frames.len(), 8, "{end_frames:?}");
    for frame in &expected {
        assert!(
            end_frames.contains(frame),
            "missing {frame:?} in {end_frames:?}"
        );
    }
}

/// `test_workflow.py:777 test_nested_workflow` — a nested workflow driven
/// by `invoke` (no streaming): the inner `flow2`
/// (`start2 -> a2 -> end2`) is wrapped in a [`SubWorkflowComponent`] and
/// used as node `composite` of the outer `flow1`.
///
/// `flow1` fans `start` out to a plain node `a1` and to `composite`, and
/// both feed `end` (`{"b1": "${a1.value}", "b2":
/// "${composite.result}"}`). `Node1` in `mock_nodes.py:51` is another
/// `return inputs` component, so all the identity nodes here are
/// [`IdentityNode`]. Python asserts only the result payload:
/// `{"b1": 1, "b2": 2}` for inputs `{"a1": 1, "a2": 2}`.
#[tokio::test]
async fn nested_workflow_passes_the_inner_result_through_the_composite_node() {
    let mut flow2 = Workflow::new(WorkflowCard::default());
    flow2
        .set_start_comp(
            "start2",
            &IdentityNode,
            Some(json!({"a1": "${input}"})),
            None,
            None,
        )
        .expect("sub start");
    flow2
        .add_workflow_comp(
            "a2",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start2.a1}"})),
                ..Default::default()
            },
        )
        .expect("sub a2");
    flow2
        .set_end_comp(
            "end2",
            &IdentityNode,
            Some(json!({"result": "${a2.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("sub end");
    for (source, target) in [("start2", "a2"), ("a2", "end2")] {
        flow2
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("sub connection");
    }

    let composite = SubWorkflowComponent::new(flow2, false);
    let mut flow1 = Workflow::new(WorkflowCard::default());
    flow1
        .set_start_comp(
            "start",
            &IdentityNode,
            Some(json!({"a1": "${a1}", "a2": "${a2}"})),
            None,
            None,
        )
        .expect("set start");
    flow1
        .add_workflow_comp(
            "a1",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a1}"})),
                ..Default::default()
            },
        )
        .expect("add a1");
    flow1
        .add_workflow_comp(
            "composite",
            &composite,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input": "${start.a2}"})),
                ..Default::default()
            },
        )
        .expect("add composite");
    flow1
        .set_end_comp(
            "end",
            &IdentityNode,
            Some(json!({"b1": "${a1.value}", "b2": "${composite.result}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
    for (source, target) in [
        ("start", "a1"),
        ("start", "composite"),
        ("a1", "end"),
        ("composite", "end"),
    ] {
        flow1
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow1
        .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"b1": 1, "b2": 2}));
}

/// `test_workflow.py:807 test_nested_workflow_same_node_id` — the same
/// nesting as the case above, but the inner and outer graphs **share node
/// ids** (`start` and `end` in both) and use the real [`Start`] / [`End`]
/// components rather than the identity mocks.
///
/// Sharing ids is the point: the outer references must resolve against the
/// outer graph's `start`/`end` while the inner ones stay inside the
/// sub-workflow. The observable consequence is the **nested output
/// shape** — the sub-workflow's `End` publishes its dict under `output`,
/// which is why the outer references spell `${composite.output.result}`
/// and why the assertion is `{"output": {"b1": 1, "b2": 2, "b3": 2}}`
/// (Python `result.result`, the workflow output's `result` key).
///
/// The outer `end` is `End({})` — a falsy conf, i.e. no response template
/// at all (`end_comp.py:39-51`).
#[tokio::test]
async fn nested_workflow_with_shared_node_ids_uses_the_real_start_and_end() {
    let mut flow2 = Workflow::new(WorkflowCard::default());
    flow2
        .set_start_comp("start", &Start, Some(json!({"a1": "${input}"})), None, None)
        .expect("sub start");
    flow2
        .add_workflow_comp(
            "a1",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a1}"})),
                ..Default::default()
            },
        )
        .expect("sub a1");
    flow2
        .set_end_comp(
            "end",
            &End::new(Some(json!({}))).expect("End({})"),
            Some(json!({"result": "${a1.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("sub end");
    for (source, target) in [("start", "a1"), ("a1", "end")] {
        flow2
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("sub connection");
    }

    let composite = SubWorkflowComponent::new(flow2, false);
    let mut flow1 = Workflow::new(WorkflowCard::default());
    flow1
        .set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a1}", "b": "${a2}"})),
            None,
            None,
        )
        .expect("set start");
    flow1
        .add_workflow_comp(
            "composite",
            &composite,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add composite");
    flow1
        .add_workflow_comp(
            "a1",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "value_different": "${start.a}",
                    "value_different_result": "${composite.output.result}",
                })),
                ..Default::default()
            },
        )
        .expect("add a1");
    flow1
        .set_end_comp(
            "end",
            &End::new(Some(json!({}))).expect("End({})"),
            Some(json!({
                "b1": "${a1.value_different}",
                "b2": "${composite.output.result}",
                "b3": "${a1.value_different_result}",
            })),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
    for (source, target) in [("start", "composite"), ("composite", "a1"), ("a1", "end")] {
        flow1
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow1
        .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"output": {"b1": 1, "b2": 2, "b3": 2}}));
}

/// `test_workflow.py:838 test_nested_workflow_same_node_id_with_template` —
/// the graph of the case above, except the inner `End` now carries a
/// **response template** (`End(conf={"responseTemplate": "填充结果{{result}}"})`)
/// instead of the template-less `End({})`.
///
/// The template turns the sub-workflow's output into the rendered string:
/// the inner `End` publishes its inputs through
/// [`render_template`](crate::workflow::components::flow::render_template)
/// (`{{result}}` → `$result` → `safe_substitute`, `end_comp.py:472-482`),
/// so with `result == 2` the nested output holds `"填充结果2"` under
/// `response` rather than the raw `result` dict under `output`. That is why
/// the outer references spell `${composite.response}` here where the case
/// above spelled `${composite.output.result}`.
///
/// The outer `end` stays `End({})` (no template), still publishing under
/// `output`.
#[tokio::test]
async fn nested_workflow_with_shared_node_ids_renders_the_inner_response_template() {
    let mut flow2 = Workflow::new(WorkflowCard::default());
    flow2
        .set_start_comp("start", &Start, Some(json!({"a1": "${input}"})), None, None)
        .expect("sub start");
    flow2
        .add_workflow_comp(
            "a1",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a1}"})),
                ..Default::default()
            },
        )
        .expect("sub a1");
    flow2
        .set_end_comp(
            "end",
            &End::new(Some(json!({"responseTemplate": "填充结果{{result}}"})))
                .expect("End(template)"),
            Some(json!({"result": "${a1.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("sub end");
    for (source, target) in [("start", "a1"), ("a1", "end")] {
        flow2
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("sub connection");
    }

    let composite = SubWorkflowComponent::new(flow2, false);
    let mut flow1 = Workflow::new(WorkflowCard::default());
    flow1
        .set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a1}", "b": "${a2}"})),
            None,
            None,
        )
        .expect("set start");
    flow1
        .add_workflow_comp(
            "composite",
            &composite,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input": "${start.b}"})),
                ..Default::default()
            },
        )
        .expect("add composite");
    flow1
        .add_workflow_comp(
            "a1",
            &IdentityNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "value_different": "${start.a}",
                    "value_different_result": "${composite.response}",
                })),
                ..Default::default()
            },
        )
        .expect("add a1");
    flow1
        .set_end_comp(
            "end",
            &End::new(Some(json!({}))).expect("End({})"),
            Some(json!({
                "b1": "${a1.value_different}",
                "b2": "${composite.response}",
                "b3": "${a1.value_different_result}",
            })),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
    for (source, target) in [("start", "composite"), ("composite", "a1"), ("a1", "end")] {
        flow1
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow1
        .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"output": {"b1": 1, "b2": "填充结果2", "b3": "填充结果2"}})
    );
}

// -----------------------------------------------------------------------
// test_workflow.py:95 — the identity-mock basics
// -----------------------------------------------------------------------

/// `test_workflow.py:95 test_simple_workflow` — the two smallest shapes in
/// the file, both over the identity mocks (`MockStartNode` / `Node1` /
/// `MockEndNode` → [`IdentityNode`], `mock_nodes.py:32-55`).
///
/// The chain (`start -> a -> end`) pins what a start node's
/// `inputs_schema` *is*: `{"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]}`
/// fed `{"a": 1, "b": "haha"}` yields `{"a": 1, "b": "haha", "c": 1,
/// "d": [1, 2, 3]}` — the literals `c`/`d` pass through untouched — and one
/// single-key hop (`{"aa": "${start.a}", "ac": "${start.c}"}`) is enough to
/// carry it on to `end`'s `{"result": "${a.aa}"}`, so only `aa` survives.
///
/// The second is the file's only "two parallel identity nodes onto one end
/// node" case: both `a1` and `a2` hang off `start`, and `end` is a fan-in
/// over `{"b1": "${a1.value}", "b2": "${a2.value}"}`.
#[tokio::test]
async fn simple_workflow_chain_and_fan_in() {
    let node = IdentityNode;

    // flow1: start -> a -> end.
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &node,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.set_end_comp(
        "end",
        &node,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    flow.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");

    let out = flow
        .invoke(
            json!({"a": 1, "b": "haha"}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("invoke flow1");
    assert_eq!(out.result, json!({"result": 1}));

    // flow2: start -> (a1 | a2) -> end.
    let mut flow2 = Workflow::new(WorkflowCard::default());
    flow2
        .set_start_comp(
            "start",
            &node,
            Some(json!({"a1": "${a1}", "a2": "${a2}"})),
            None,
            None,
        )
        .expect("set start");
    for (id, source) in [("a1", "${start.a1}"), ("a2", "${start.a2}")] {
        flow2
            .add_workflow_comp(
                id,
                &node,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": source})),
                    ..Default::default()
                },
            )
            .expect("add fan-out node");
    }
    flow2
        .set_end_comp(
            "end",
            &node,
            Some(json!({"b1": "${a1.value}", "b2": "${a2.value}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
    for (source, target) in [
        ("start", "a1"),
        ("start", "a2"),
        ("a1", "end"),
        ("a2", "end"),
    ] {
        flow2
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow2
        .invoke(json!({"a1": 1, "a2": 2}), create_workflow_session(), None)
        .await
        .expect("invoke flow2");
    assert_eq!(out.result, json!({"b1": 1, "b2": 2}));
}

// -----------------------------------------------------------------------
// test_workflow.py:189 — wait_for_all semantics
// -----------------------------------------------------------------------

/// `test_workflow.py:189 test_workflow_with_wait_for_all` — the same graph
/// run twice, once per `wait_for_all` value:
///
/// ```text
/// start -> a -> a1(SlowNode, 1s)  ┐
///          b                      ├─> collect(CountNode) -> end
///          c                      │
///          d                      ┘
/// ```
///
/// `collect` is a four-way fan-in with no declared `inputs_schema`, so its
/// own output is the only thing it reports: how many times it ran.
/// `wait_for_all=true` gates it on all four parents → one run → `1`;
/// `false` lets each parent fire it → `a1`'s one-second sleep splits the
/// arrivals into two waves → `2`. Both end at `end`'s
/// `{"result": "${collect.count}"}`.
///
/// Python feeds `start` a **callable** `inputs_schema`
/// (`start_input_transformer`, `test_workflow.py:196-199`) whose body is
/// exactly `state.get({"a": "${a}", "b": "${b}", "c": "${c}",
/// "d": "${d}"})`. The port spells that same dict out literally: the
/// transformer branch of `pre_invoke` is unrepresentable through a
/// `serde_json::Value` (`graph/vertex.rs:1064-1079`, module docs), and for
/// this callable the two forms resolve identically.
#[tokio::test]
async fn workflow_with_wait_for_all_gates_the_fan_in_node() {
    let identity = IdentityNode;
    for wait_for_all in [true, false] {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &identity,
            Some(json!({"a": "${a}", "b": "${b}", "c": "${c}", "d": "${d}"})),
            None,
            None,
        )
        .expect("set start");
        for id in ["a", "b", "c", "d"] {
            flow.add_workflow_comp(
                id,
                &identity,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({id: format!("${{start.{id}}}")})),
                    ..Default::default()
                },
            )
            .expect("add start child");
        }
        flow.add_workflow_comp(
            "a1",
            &SlowNode {
                wait: std::time::Duration::from_secs(1),
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${a.a}"})),
                ..Default::default()
            },
        )
        .expect("add a1");
        flow.add_workflow_comp(
            "collect",
            &CountNode::new(),
            AddWorkflowCompArgs {
                wait_for_all: Some(wait_for_all),
                ..Default::default()
            },
        )
        .expect("add collect");
        flow.set_end_comp(
            "end",
            &identity,
            Some(json!({"result": "${collect.count}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        for (source, target) in [
            ("start", "a"),
            ("start", "b"),
            ("start", "c"),
            ("start", "d"),
            ("a", "a1"),
            ("a1", "collect"),
            ("b", "collect"),
            ("c", "collect"),
            ("d", "collect"),
            ("collect", "end"),
        ] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }

        let out = flow
            .invoke(
                json!({"a": 1, "b": 2, "c": 3, "d": 4}),
                create_workflow_session(),
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(
            out.result,
            json!({"result": if wait_for_all { 1 } else { 2 }}),
            "wait_for_all={wait_for_all}"
        );
    }
}

// -----------------------------------------------------------------------
// test_workflow.py:135/167 — the conditional-edge pair
//
// Both cases run on Python's `MockStartNode` / `Node1` / `MockEndNode`
// (`mock_nodes.py:32-55`), which are all "inputs in, inputs out" — the
// port of that trio is [`IdentityNode`] (`Start` is the same passthrough,
// but `End` is **not** an identity: it renders a template and drops
// nulls, while these cases assert a null survives into the result).
// -----------------------------------------------------------------------

#[tokio::test]
async fn simple_workflow_with_condition_routes_on_the_session() {
    // test_workflow.py:135 test_simple_workflow_with_condition, 1:1:
    // `start -> (a | b) -> end`, the router choosing by what `start`
    // produced. Python's `router(session)` reads
    // `session.get_global_state("start.a")`; [`SessionFnSelector`] is the
    // port of the `_workflow.py:280-285` wrapper that hands a plain
    // callable the workflow's session.
    let node = IdentityNode;
    let mut wf = Workflow::new(WorkflowCard::default());
    wf.set_start_comp(
        "start",
        &node,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    wf.add_conditional_connection(
        "start",
        Arc::new(SessionFnSelector::new(|session: &dyn BaseSession| {
            // Python's `val is not None`: a projected-but-absent `${a}`
            // lands in the state as a null, so presence is not the test —
            // nullness is.
            let fed = |path: &str| {
                session
                    .state()
                    .get_global(&json!(path))
                    .is_some_and(|value| !value.is_null())
            };
            if fed("start.a") {
                vec!["a".to_string()]
            } else if fed("start.b") {
                vec!["b".to_string()]
            } else {
                vec!["a".to_string()]
            }
        })),
    )
    .expect("add conditional connection");
    wf.add_workflow_comp(
        "a",
        &node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.add_workflow_comp(
        "b",
        &node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"b": "${start.b}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    wf.set_end_comp(
        "end",
        &node,
        Some(json!({"result1": "${a.a}", "result2": "${b.b}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    wf.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b -> end");

    // Python's two runs: the router picks the branch `start` actually fed.
    let out = wf
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .expect("invoke with a");
    assert_eq!(out.result, json!({"result1": 1, "result2": null}));

    let out = wf
        .invoke(json!({"b": "haha"}), create_workflow_session(), None)
        .await
        .expect("invoke with b");
    assert_eq!(out.result, json!({"result1": null, "result2": "haha"}));
}

#[tokio::test]
async fn simple_workflow_with_branch_condition_routes_on_expressions() {
    // test_workflow.py:167 test_simple_workflow_with_branch_condition,
    // 1:1 — the same graph, wired with a `BranchRouter` whose conditions
    // are expression strings. Its `select` evaluates the expressions
    // against the session (`branch_router.py:83-90`), and Python fills
    // that session at `add_conditional_connection` time
    // (`_workflow.py:273` `router.set_session(self._session)`) — the
    // hand-off the graph compile now performs (see
    // `Selector::set_session`).
    let node = IdentityNode;
    let router = BranchRouter::new(false);
    router
        .add_branch(
            BranchCondition::Expression("${start.a} is not None".into()),
            "a",
            None,
        )
        .expect("branch a");
    router
        .add_branch(
            BranchCondition::Expression("${start.b} is not None".into()),
            "b",
            None,
        )
        .expect("branch b");

    let mut wf = Workflow::new(WorkflowCard::default());
    wf.set_start_comp(
        "start",
        &node,
        Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    wf.add_conditional_connection("start", Arc::new(router))
        .expect("add conditional connection");
    wf.add_workflow_comp(
        "a",
        &node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"a": "${start.a}", "b": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.add_workflow_comp(
        "b",
        &node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"b": "${start.b}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    wf.set_end_comp(
        "end",
        &node,
        Some(json!({"result1": "${a.a}", "result2": "${b.b}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    wf.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b -> end");

    let out = wf
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .expect("invoke with a");
    assert_eq!(out.result, json!({"result1": 1, "result2": null}));

    let out = wf
        .invoke(json!({"b": "haha"}), create_workflow_session(), None)
        .await
        .expect("invoke with b");
    assert_eq!(out.result, json!({"result1": null, "result2": "haha"}));
}

#[tokio::test]
async fn invoke_reports_edge_nodes_that_were_never_registered() {
    // test_workflow.py:1171 test_auto_complete_abilities_detects_
    // unregistered_edge_nodes: the DFX check runs during invoke. Python
    // injects the bad edge by mutating the private `spec.edges` ("to
    // bypass add_connection validation"); Rust's `add_connection` performs
    // the same checks Python's does — none of them about registration — so
    // a plain add produces the same spec.
    let mut wf = identity_workflow();
    wf.add_connection(EdgeSource::Single("a".to_string()), "unregistered_node")
        .expect("add_connection does not validate registration");
    let err = wf
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .err()
        .expect("invoke must reject the dangling edge");
    let msg = err.to_string();
    assert!(msg.contains("unregistered_node"), "{msg}");
    // "Should show registered components".
    assert!(msg.contains("start"), "{msg}");
    assert!(msg.contains("end"), "{msg}");
}

#[tokio::test]
async fn invoke_validates_unregistered_edge_nodes_on_both_ends() {
    // test_workflow.py:1200 test_invoke_validates_unregistered_edge_nodes,
    // 1:1 — unknown target, unknown source, then the same graph wired
    // correctly runs.
    let mut flow1 = identity_workflow();
    flow1
        .add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    flow1
        .add_connection(EdgeSource::Single("a".to_string()), "unknown_target")
        .expect("no validation at add_connection time");
    let err = flow1
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .err()
        .expect("unknown target must be rejected");
    let msg = err.to_string();
    assert!(msg.contains("unknown_target"), "{msg}");
    assert!(msg.contains("start"), "{msg}");

    let mut flow2 = identity_workflow();
    flow2
        .add_connection(EdgeSource::Single("unknown_source".to_string()), "a")
        .expect("no validation at add_connection time");
    flow2
        .add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    let err = flow2
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .err()
        .expect("unknown source must be rejected");
    assert!(err.to_string().contains("unknown_source"), "{err}");

    // Python: `result = await flow3.invoke(...); assert result is not None`.
    let mut flow3 = identity_workflow();
    flow3
        .add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    flow3
        .add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    let out = flow3
        .invoke(json!({"a": 1}), create_workflow_session(), None)
        .await
        .expect("valid connections still run");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
}

#[tokio::test]
async fn simple_interactive_workflow_suspends_on_interact() {
    // test_workflow_with_interrupt.py:568 test_simple_interactive_workflow,
    // first invoke (1:1 with lines 592-597): `a` asks for input with
    // nothing queued, so the graph suspends and `invoke` reports
    // `INPUT_REQUIRED` carrying the INTERACTION chunk `{a, "Please enter
    // any key"}` at index 0.
    //
    // This is the port of Python's `except GraphInterrupt: raise`
    // (vertex.py:206-212) — the component's ability returns a `BaseError`
    // (the C14 signature) with the `GraphInterrupt` as its cause, and
    // `GraphError::from` lifts it back onto the engine's interrupt channel.
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));
    assert_eq!(start.runtime(), 1);
}

#[tokio::test]
async fn simple_interactive_workflow_resumes_and_interrupts_again() {
    // test_workflow_with_interrupt.py:568 test_simple_interactive_workflow,
    // resume half (lines 598-608): the caller answers `a`'s first interact
    // (`user_input.update(interaction_id, {"aa": "any key"})`), the second
    // invoke resumes the checkpointed workflow — the start node is NOT
    // re-run (`start_node.runtime == 1`) — `a` consumes the queued answer
    // and its *second* `interact` suspends again, this time at index 1.
    //
    // This is the C42 path: `recover` restores the state blob, the resumed
    // `InteractiveInput` is routed onto `a`'s per-node queue, and the
    // pending-node retry restarts only `a`.
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);

    // `interaction_id = res.result[0].payload.id` == "a".
    let mut user_input = InteractiveInput::new();
    user_input
        .update("a", json!({"aa": "any key"}))
        .expect("update a");
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(1));
    assert_eq!(start.runtime(), 1);
}

#[tokio::test]
async fn plain_reinvoke_on_lingering_checkpoint_is_rejected() {
    // Python `InMemoryCheckpointer.pre_workflow_execute` (inmemory.py:44-73)
    // resumes the checkpoint ONLY for an `InteractiveInput`; every other
    // input on a session whose checkpoint lingers takes the
    // "force-clear-or-error" branch. The graph call site gates on the wire
    // shape (the `isinstance` stand-in), so a plain inputs dict re-invoke
    // errors rather than silently re-running the workflow.
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);

    let err = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("plain re-invoke must be rejected");
    assert_eq!(
        err.status(),
        StatusCode::CheckpointerPreWorkflowExecutionError
    );
}

#[tokio::test]
async fn simple_workflow_errors_then_resumes_without_rerunning_start() {
    // test_workflow_with_interrupt.py:88 test_simple_workflow.
    //
    // First invoke: plain inputs, `a` raises, `invoke` reports
    // `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming the component, the
    // reason and the workflow.
    let start = StartNode4Cp::new();
    let node = Node4Cp::new("a");
    let mut wf = simple_checkpoint_workflow(&start, &node);
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let err = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("a raises");
    assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
    let msg = err.to_string();
    assert!(
        msg.contains("component 'a' execute 'invoke' error"),
        "{msg}"
    );
    assert!(msg.contains("reason='value < 20'"), "{msg}");
    assert!(msg.contains("workflow='simple_workflow'"), "{msg}");
    assert_eq!(start.runtime(), 1);
    assert_eq!(node.runtime(), 1);

    // Second: a *fresh* workflow object (its own counters) re-invoked with
    // an empty `InteractiveInput` on the same session id. The checkpoint
    // restores the executed-node bookkeeping, so `start` is NOT re-run
    // (`start2.runtime == 0`) while `a` runs again (`node2.runtime == 1`)
    // and raises the same error.
    let start2 = StartNode4Cp::new();
    let node2 = Node4Cp::new("a");
    let mut wf2 = simple_checkpoint_workflow(&start2, &node2);
    let err = wf2
        .invoke(
            InteractiveInput::new().to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("a raises again");
    assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
    assert_eq!(start2.runtime(), 0);
    assert_eq!(node2.runtime(), 1);
}

#[tokio::test]
async fn interactive_workflow_resumes_from_raw_inputs_then_completes() {
    // test_workflow_with_interrupt.py:780 test_simple_interactive_workflow_
    // raw_input — three invokes on one session id. `InteractiveInput({...})`
    // binds its argument to `raw_inputs` (the constructor's sole parameter
    // IS the raw payload, `interactive_input.py:20-30`), so `recover` takes
    // the *workflow partition* branch (`inmemory.py:475-478`) instead of
    // appending to a node queue, and `WorkflowInteraction` then picks the
    // value up as its `default_input` when the node first interacts.
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow_with(
        &start,
        &InteractiveNode4Cp,
        "test_simple_interactive_workflow_raw_input",
        json!({"result": "${a.aa}"}),
    );
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));

    let user_input = InteractiveInput::from_raw(json!({"aa": "any key"})).expect("raw input");
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(1));
    assert_eq!(start.runtime(), 1);

    // Third invoke: the raw payload rides the workflow partition, but the
    // suspended run also wrote the node's queue back into its own partition
    // (Java `initInteractiveInputs`), so the resumed node sees the value
    // twice and its second `interact` returns instead of interrupting.
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("second resume");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": "any key"}));
}

#[tokio::test]
async fn interactive_workflow_rejects_update_on_a_raw_inputs_envelope() {
    // test_workflow_with_interrupt.py:824 test_simple_interactive_workflow_
    // both_raw_input_update — same three-invoke flow as `:780`, preceded by
    // the envelope's own guard: once `raw_inputs` is set, binding a node id
    // is `INTERACTION_INPUT_INVALID` (`interactive_input.py:32-33`), so the
    // raw payload stays the node-independent answer. (The guard is on
    // [`InteractiveInput::update`]; the test lives here because the Python
    // case asserts it mid-flow, before the resumes.)
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow_with(
        &start,
        &InteractiveNode4Cp,
        "test_simple_interactive_workflow_both_raw_input_update",
        json!({"result": "${a.aa}"}),
    );
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));

    let mut user_input = InteractiveInput::from_raw(json!({"aa": "any key"})).expect("raw input");
    let err = user_input
        .update("a", json!({"aa": "abc"}))
        .err()
        .expect("binding a node id on a raw-inputs envelope must be rejected");
    assert_eq!(err.status(), StatusCode::InteractionInputInvalid);

    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(1));
    assert_eq!(start.runtime(), 1);

    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("second resume");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": "any key"}));
}

#[tokio::test]
async fn interactive_workflow_completes_on_empty_list_or_string_raw_inputs() {
    // test_workflow_with_interrupt.py:873 test_simple_interactive_workflow_
    // raw_inputs_empty_str_list. An empty list and an empty string are both
    // *present* raw inputs (`is not None`), so they take the workflow-
    // partition branch and are delivered verbatim — the `end` component
    // projects the whole `a` output (`${a}`), so the result is the empty
    // payload itself. Python's `default_input is not None` gate keeps them
    // as a one-element queue holding the empty value, not an empty queue.
    let card_id = "test_simple_interactive_workflow_raw_inputs_empty_str_list";
    for raw_inputs in [json!([]), json!("")] {
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            card_id,
            json!({"result": "${a}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));

        let user_input = InteractiveInput::from_raw(raw_inputs.clone()).expect("raw input");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": raw_inputs}));
    }
}

#[tokio::test]
async fn interactive_workflow_completes_on_empty_list_or_string_user_inputs() {
    // test_workflow_with_interrupt.py:921 test_simple_interactive_workflow_
    // update_empty_str_list — the mirror case: the empty payload is bound to
    // the node id instead of being raw, so `recover` appends it to `a`'s
    // queue. The third invoke then sees two queued entries (one restored
    // from the checkpoint, one appended by this resume) and completes.
    let card_id = "test_simple_interactive_workflow_update_empty_str_list";
    for raw_inputs in [json!([]), json!("")] {
        let start = StartNode4Cp::new();
        let mut wf = interactive_workflow_with(
            &start,
            &InteractiveNode4Cp,
            card_id,
            json!({"result": "${a}"}),
        );
        let session_id = uuid::Uuid::new_v4().simple().to_string();

        let out = wf
            .invoke(
                json!({"inputs": {"a": 1, "b": "haha"}}),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("first invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(0));

        let mut user_input = InteractiveInput::new();
        user_input
            .update("a", raw_inputs.clone())
            .expect("empty payloads are not null");
        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("resume invoke");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, interaction_chunk(1));
        assert_eq!(start.runtime(), 1);

        let out = wf
            .invoke(
                user_input.to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .expect("second resume");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        assert_eq!(out.result, json!({"result": raw_inputs}));
    }
}

#[tokio::test]
async fn interactive_workflow_with_an_empty_envelope_stays_input_required() {
    // test_workflow_with_interrupt.py:970 test_simple_interactive_workflow_
    // none. `InteractiveInput()` carries neither raw inputs nor node-bound
    // entries, so `recover` restores the workflow but feeds the node
    // nothing: `a`'s first `interact` interrupts again, at index 0 both
    // times (the interaction cache keeps its cursor per run, and a run that
    // never consumed anything starts over).
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow_with(
        &start,
        &InteractiveNode4Cp,
        "test_simple_interactive_workflow_none",
        json!({"result": "${a}"}),
    );
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));

    let user_input = InteractiveInput::new();
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));
    assert_eq!(start.runtime(), 1);

    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("second resume");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));
}

#[tokio::test]
async fn interactive_workflow_checkpointer_tracks_both_channels_until_completion() {
    // test_workflow_with_interrupt.py:1018 test_simple_interactive_workflow_
    // checkpointer — the three-invoke flow from `:568`, with the
    // checkpointer's own surface asserted at each stop: the graph store
    // holds a snapshot while the run is suspended and both channels are gone
    // once the workflow completes (`post_workflow_execute` clears them).
    let workflow_id = "test_simple_interactive_workflow_checkpointer";
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow_with(
        &start,
        &InteractiveNode4Cp,
        workflow_id,
        json!({"result": "${a.aa}"}),
    );
    let session_id = uuid::Uuid::new_v4().simple().to_string();
    let cp = get_default_checkpointer();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));
    let store = cp
        .graph_store()
        .expect("default checkpointer has a graph store");
    assert!(
        store.get(&session_id, workflow_id).is_some(),
        "a suspended run keeps its graph snapshot"
    );
    assert!(cp.session_exists(&session_id).await.expect("exists"));

    let mut user_input = InteractiveInput::new();
    user_input
        .update("a", json!({"aa": "any key"}))
        .expect("update a");
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(1));
    assert_eq!(start.runtime(), 1);
    assert!(store.get(&session_id, workflow_id).is_some());
    assert!(cp.session_exists(&session_id).await.expect("exists"));

    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("second resume");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": "any key"}));
    // Completed -> the checkpoint is dropped from both channels.
    assert!(store.get(&session_id, workflow_id).is_none());
    assert!(!cp.session_exists(&session_id).await.expect("exists"));
}

#[tokio::test]
async fn interactive_workflow_checkpointer_release_clears_both_channels() {
    // test_workflow_with_interrupt.py:1080 test_simple_interactive_workflow_
    // checkpointer_manual_release — a suspended run holds both channels, and
    // `release(session_id)` (Java `Checkpointer.release`) wipes the graph
    // snapshot and the state map together, without completing the workflow.
    let workflow_id = "test_simple_interactive_workflow_checkpointer";
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow_with(
        &start,
        &InteractiveNode4Cp,
        workflow_id,
        json!({"result": "${a.aa}"}),
    );
    let session_id = uuid::Uuid::new_v4().simple().to_string();
    let cp = get_default_checkpointer();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    let store = cp
        .graph_store()
        .expect("default checkpointer has a graph store");
    assert!(store.get(&session_id, workflow_id).is_some());
    assert!(cp.session_exists(&session_id).await.expect("exists"));

    cp.release(&session_id).await.expect("release");
    assert!(store.get(&session_id, workflow_id).is_none());
    assert!(!cp.session_exists(&session_id).await.expect("exists"));
}

#[tokio::test]
async fn plain_reinvoke_with_force_delete_restarts_from_the_start_node() {
    // test_workflow_with_interrupt.py:1124 test_simple_interactive_workflow_
    // clear_checkpointer — the counterpart of
    // `plain_reinvoke_on_lingering_checkpoint_is_rejected`: the same plain
    // re-invoke, but the carrier carries `FORCE_DEL_WORKFLOW_STATE_KEY=true`,
    // so `pre_workflow_execute` takes the force-clear branch instead of
    // erroring. The checkpoint is dropped, so the workflow genuinely starts
    // over — `start_node.runtime == 2`, and the run suspends at index 0
    // again.
    let start = StartNode4Cp::new();
    let mut wf = interactive_workflow(&start, &InteractiveNode4Cp);
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(start.runtime(), 1);

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_envs(
                &session_id,
                &[(FORCE_DEL_WORKFLOW_STATE_KEY, json!(true))],
            ),
            None,
        )
        .await
        .expect("force-delete re-invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(out.result, interaction_chunk(0));
    assert_eq!(start.runtime(), 2);
}

// -----------------------------------------------------------------------
// test_workflow_with_interrupt.py — interaction under the other run
// shapes (concurrent super-step / streaming façade / non-interactive
// ability).
// -----------------------------------------------------------------------

#[tokio::test]
async fn sub_workflow_component_error_then_resume_keeps_the_inner_start_from_rerunning() {
    // test_workflow_with_interrupt.py:132 test_workflow_comp — the error →
    // checkpoint → resume path across a **sub-workflow** boundary. The
    // outer graph is `start -> a(sub) -> end`, and the sub-workflow (card
    // id `test_workflow_comp`) is `a1 -> a2 -> a3` where `a1` is the
    // counting [`StartNode4Cp`] and `a2` the always-raising [`Node4Cp`].
    //
    // Both invokes fail; what the case pins is *whose* error survives
    // (Python: `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming `a2` and the
    // SUB workflow id — the outer vertex re-raises a typed `BaseError`
    // untouched, only the raw `StatusCode::Error` stand-in gets wrapped,
    // `pregel/engine.rs:331-339`) and that the nested resume finds the sub
    // graph's checkpoint: `a1` does NOT re-run (`runtime == 1`) while `a2`
    // does (`runtime == 2`).
    let sub_start = StartNode4Cp::new();
    let sub_node = Node4Cp::new("a2");
    let mut subflow = Workflow::new(WorkflowCard {
        id: "test_workflow_comp".to_string(),
        ..Default::default()
    });
    subflow
        .set_start_comp(
            "a1",
            &sub_start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("sub start");
    subflow
        .add_workflow_comp(
            "a2",
            &sub_node,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("sub a2");
    subflow
        .set_end_comp(
            "a3",
            &IdentityNode,
            Some(json!({"result": "${a.aa}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("sub end");
    subflow
        .add_connection(EdgeSource::Single("a1".to_string()), "a2")
        .expect("a1 -> a2");
    subflow
        .add_connection(EdgeSource::Single("a2".to_string()), "a3")
        .expect("a2 -> a3");

    let sub_comp = SubWorkflowComponent::new(subflow, false);
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &IdentityNode,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "a",
        &sub_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    flow.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");

    let session_id = uuid::Uuid::new_v4().simple().to_string();
    let err = flow
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("a2 raises");
    assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
    let msg = err.to_string();
    assert!(
        msg.contains("component 'a2' execute 'invoke' error"),
        "{msg}"
    );
    assert!(msg.contains("reason='value < 20'"), "{msg}");
    assert!(msg.contains("workflow='test_workflow_comp'"), "{msg}");
    assert_eq!(sub_start.runtime(), 1);
    assert_eq!(sub_node.runtime(), 1);

    // Python sleeps 0.1s here (the checkpoint write is asynchronous); the
    // port's checkpointing is synchronous, so the resume ordering is
    // already established by the time `invoke` returns.
    let err = flow
        .invoke(
            InteractiveInput::new().to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("a2 raises again");
    assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
    let msg = err.to_string();
    assert!(msg.contains("reason='value < 20'"), "{msg}");
    assert_eq!(sub_start.runtime(), 1);
    assert_eq!(sub_node.runtime(), 2);
}

#[tokio::test]
async fn concurrent_interactive_nodes_suspend_and_resume_in_one_super_step() {
    // test_workflow_with_interrupt.py:687 test_simple_concurrent_
    // interactive_workflow — `start` fans out into TWO interactive nodes
    // in the same super-step, so one run yields one INTERACTION chunk per
    // suspended node. Python compares order-insensitively
    // (`sorted(..., key=lambda x: x.payload.id)`), reproduced by
    // [`sorted_by_interaction_id`].
    let start = StartNode4Cp::new();
    let mut wf = Workflow::new(WorkflowCard {
        id: "test_simple_concurrent_interactive_workflow".to_string(),
        ..Default::default()
    });
    wf.set_start_comp(
        "start",
        &start,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    for node_id in ["a", "b"] {
        wf.add_workflow_comp(
            node_id,
            &InteractiveNode4Cp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
                ..Default::default()
            },
        )
        .expect("add interactive node");
    }
    wf.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": ["${a.aa}", "${b.aa}"]})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    for (src, dst) in [("start", "a"), ("start", "b"), ("a", "end"), ("b", "end")] {
        wf.add_connection(EdgeSource::Single(src.to_string()), dst)
            .expect("connection");
    }
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let out = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("first invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(
        sorted_by_interaction_id(&out.result),
        sorted_by_interaction_id(&json!([
            interaction_event("a", 0),
            interaction_event("b", 0),
        ]))
    );

    // Both nodes resume off the one envelope and both interrupt again, on
    // their SECOND `interact` — index 1.
    let mut user_input = InteractiveInput::new();
    user_input
        .update("a", json!({"aa": "any key a"}))
        .expect("update a");
    user_input
        .update("b", json!({"aa": "any key b"}))
        .expect("update b");
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("resume invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(
        sorted_by_interaction_id(&out.result),
        sorted_by_interaction_id(&json!([
            interaction_event("a", 1),
            interaction_event("b", 1),
        ]))
    );
    assert_eq!(start.runtime(), 1);

    let mut user_input = InteractiveInput::new();
    user_input
        .update("a", json!({"aa": "any key a"}))
        .expect("update a");
    user_input
        .update("b", json!({"aa": "any key b"}))
        .expect("update b");
    let out = wf
        .invoke(
            user_input.to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("second resume");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"result": ["any key a", "any key b"]}));
}

#[tokio::test]
async fn streaming_interactive_workflow_emits_the_interaction_then_the_output_frame() {
    // test_workflow_with_interrupt.py:610 test_simple_stream_interactive_
    // workflow — the same suspension, observed through `stream`. The first
    // run hands out the INTERACTION frame (the node's `interact` before it
    // interrupts); the resumed run is asked for `[OUTPUT]` only and hands
    // out the frame the node wrote after its answer.
    let mut wf = Workflow::new(WorkflowCard {
        id: "test_simple_stream_interactive_workflow".to_string(),
        ..Default::default()
    });
    let start = StartNode4Cp::new();
    wf.set_start_comp(
        "start",
        &start,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    let interactive = InteractiveNode4StreamCp {
        node_id: "a".to_string(),
    };
    wf.add_workflow_comp(
        "a",
        &interactive,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    wf.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    let session_id = uuid::Uuid::new_v4().simple().to_string();

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    wf.stream(
        json!({"inputs": {"a": 1, "b": "haha"}}),
        create_workflow_session_with_id(&session_id),
        None,
        None,
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("first stream");
    let first = chunks.lock().expect("lock").clone();
    let interaction = first
        .iter()
        .find(|chunk| chunk.type_ == INTERACTION)
        .expect("the suspended run yields an INTERACTION frame");
    assert_eq!(interaction.payload["id"], json!("a"));
    assert_eq!(interaction.payload["value"], json!("Please enter any key"));

    let mut user_input = InteractiveInput::new();
    user_input
        .update("a", json!({"aa": "any key"}))
        .expect("update a");
    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    wf.stream(
        user_input.to_value(),
        create_workflow_session_with_id(&session_id),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("resume stream");
    let resumed = chunks.lock().expect("lock").clone();
    let output = resumed
        .iter()
        .find(|chunk| chunk.type_ == "output")
        .expect("the resumed run yields the node's output frame");
    assert_eq!(output.payload[0], json!("a"));
    assert_eq!(output.payload[1], json!({"aa": "any key"}));
    assert_eq!(start.runtime(), 1);
}

#[tokio::test]
async fn interact_in_a_collect_ability_is_rejected() {
    // test_workflow_with_interrupt.py:654 test_collect_node_interactive_
    // workflow — `b` consumes `a`'s stream through the COLLECT ability, and
    // COLLECT is one of the two abilities Python calls "streaming process"
    // (`node.py:43-46`): `interact` there raises
    // `COMP_SESSION_INTERACT_ERROR` (111005) instead of suspending. The
    // engine re-raises it untouched — only the raw `StatusCode::Error`
    // stand-in gets wrapped (`pregel/engine.rs:331-339`).
    let node = IdentityNode;
    let mut wf = Workflow::new(WorkflowCard::default());
    wf.set_start_comp(
        "start",
        &node,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    wf.add_workflow_comp(
        "a",
        &MockStreamNode,
        AddWorkflowCompArgs {
            wait_for_all: Some(true),
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.add_workflow_comp(
        "b",
        &InteractiveNode4Collect,
        AddWorkflowCompArgs {
            wait_for_all: Some(true),
            inputs_schema: Some(json!({"aa1": "${a.aa}", "ac1": "${a.ac}"})),
            stream_inputs_schema: Some(json!({"aa": "${a.aa}", "ac": "${a.ac}"})),
            comp_ability: Some(vec![ComponentAbility::Collect]),
            ..Default::default()
        },
    )
    .expect("add b");
    wf.set_end_comp(
        "end",
        &node,
        Some(json!({"result": "${b.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    wf.add_stream_connection("a", "b").expect("a =stream> b");
    wf.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b -> end");

    let error = wf
        .invoke(
            json!({"inputs": {"a": 1, "b": "haha"}}),
            create_workflow_session(),
            None,
        )
        .await
        .expect_err("collect cannot interact");
    assert_eq!(error.status(), StatusCode::CompSessionInteractError);
}

// -----------------------------------------------------------------------
// test_workflow_with_interrupt.py — branch routing over a streamed run.
// -----------------------------------------------------------------------

#[tokio::test]
async fn branch_component_stream_route_takes_the_add_ten_arm_or_the_identity_arm() {
    // test_workflow_with_interrupt.py:745 test_workflow_with_branch — two
    // streamed runs of the same graph, the branch component picking the
    // target from the *input* (`${a}`):
    //
    // - `{"a": 2}`  → `${a} <= 10` → `b` (`AddTenNode`) → end sees `b.result
    //   == 12`.
    // - `{"a": 15}` → `${a} > 10`  → `a` (`CommonNode`) → end sees
    //   `a.result == 15`.
    //
    // Python asserts on EVERY `OutputSchema` chunk (`chuck.payload.get(...)
    // == …`); the port asserts the same over the collected chunks.
    let mut flow = Workflow::new(WorkflowCard {
        id: "test_workflow_with_branch".to_string(),
        ..Default::default()
    });
    flow.set_start_comp("start", &CommonNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "end",
        &CommonNode,
        Some(json!({"a": "${a.result}", "b": "${b.result}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");

    let sw = BranchComponent::new();
    sw.add_branch(
        BranchCondition::Expression("${a} <= 10".into()),
        vec!["b"],
        Some("1"),
    )
    .expect("branch 1");
    sw.add_branch(
        BranchCondition::Expression("${a} > 10".into()),
        vec!["a"],
        Some("2"),
    )
    .expect("branch 2");
    flow.add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
        .expect("add sw");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"result": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &AddTenNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"source": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_connection(EdgeSource::Single("start".to_string()), "sw")
        .expect("start -> sw");
    flow.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    flow.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b -> end");

    // Python's loop skips the `TraceSchema` chunks (its `isinstance`
    // branch only prints them); the port filters on the same framing
    // (`StreamMode::Trace.mode()` is the `type` a trace frame carries).
    let chunks = stream_chunks(&mut flow, json!({"a": 2})).await;
    let outputs: Vec<&OutputSchema> = chunks
        .iter()
        .filter(|chunk| chunk.type_ != StreamMode::Trace.mode())
        .collect();
    assert!(
        !outputs.is_empty(),
        "the run yields at least one output chunk"
    );
    for chunk in outputs {
        assert_eq!(chunk.payload.get("b"), Some(&json!(12)), "{chunk:?}");
    }

    let chunks = stream_chunks(&mut flow, json!({"a": 15})).await;
    let outputs: Vec<&OutputSchema> = chunks
        .iter()
        .filter(|chunk| chunk.type_ != StreamMode::Trace.mode())
        .collect();
    assert!(
        !outputs.is_empty(),
        "the run yields at least one output chunk"
    );
    for chunk in outputs {
        assert_eq!(chunk.payload.get("a"), Some(&json!(15)), "{chunk:?}");
    }
}

/// `test_workflow.py:231 test_workflow_with_branch` — the **batch twin** of
/// the streamed case above: the same `start -> sw -> {a | b} -> end` graph
/// and the same branch conditions, run through `invoke` and asserted on
/// `result.result[...]` rather than on individual `OutputSchema` chunks.
///
/// The two Python tests differ only in that (`test_workflow.py:231-256`
/// takes `Workflow()`'s default card where `test_workflow_with_interrupt.py:745`
/// names it, and one awaits `invoke` while the other iterates `stream`).
/// That is exactly what this pair pins: the branch component picks its
/// target from the input (`${a}`) identically on both faces.
#[tokio::test]
async fn workflow_with_branch_routes_the_same_on_the_invoke_face() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("start", &CommonNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "end",
        &CommonNode,
        Some(json!({"a": "${a.result}", "b": "${b.result}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");

    let sw = BranchComponent::new();
    sw.add_branch(
        BranchCondition::Expression("${a} <= 10".into()),
        vec!["b"],
        Some("1"),
    )
    .expect("branch 1");
    sw.add_branch(
        BranchCondition::Expression("${a} > 10".into()),
        vec!["a"],
        Some("2"),
    )
    .expect("branch 2");
    flow.add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
        .expect("add sw");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"result": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &AddTenNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"source": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    for (source, target) in [("start", "sw"), ("a", "end"), ("b", "end")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    // The two arms, indexed exactly as Python does (`result.result["b"]`).
    let out = flow
        .invoke(json!({"a": 2}), create_workflow_session(), None)
        .await
        .expect("invoke with a=2");
    assert_eq!(out.result["b"], json!(12));

    let out = flow
        .invoke(json!({"a": 15}), create_workflow_session(), None)
        .await
        .expect("invoke with a=15");
    assert_eq!(out.result["a"], json!(15));
}

// =======================================================================
// test_workflow_with_interrupt.py — the loop family + its family-local
// fixtures. Both are used only here, so — unlike the shared `mock_nodes.py`
// set in `super::test_fixtures` — they stay next to their cases.
// =======================================================================

// -----------------------------------------------------------------------
// test_workflow_with_interrupt.py — the loop family nested in a
// checkpointed workflow. Python reaches the loop **directly** through
// `AdvancedLoopComponent` (`:189` / `:268`), so the port wires the same
// component into the outer graph instead of going through the declarative
// `LoopComponent` wrapper.
// -----------------------------------------------------------------------

/// Python's `AdvancedLoopComponent` is a `ComponentComposable` whose
/// default `to_executable` returns `self` — the class *is* an `Executable`
/// (`loop_comp.py:339`). The Rust [`AdvancedLoopComponent`] hands out
/// `Arc<Self>` from its constructor and implements [`Executable`] directly,
/// so there is no `ComponentComposable` impl that could clone an `Arc` out
/// of a bare `&self`; this one-field adapter reproduces exactly what
/// Python's default does (hand the graph the same shared instance).
struct AdvancedLoopHandle(Arc<AdvancedLoopComponent>);

impl ComponentComposable for AdvancedLoopHandle {
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.0.clone()
    }
}

/// `test_workflow_with_interrupt.py:189` `test_workflow_with_loop` — the
/// error → checkpoint → resume path through a **loop body**:
///
/// ```text
/// s -> a -> l(1 -> 2 -> 3) -> b -> e
/// ```
///
/// `l` is an [`AdvancedLoopComponent`] over the group
/// `1: AddTenNode("${l.item}") -> 2: AddTenNode4Cp("${l.user_var}") ->
/// 3: LoopSetVariable("${l.user_var}" = "${2.result}")`, driven by
/// `ArrayCondition({"item": "${a.array}"})` over `input_array`, with the
/// output callback publishing `{results, user_var}` and the intermediate
/// callback seeding `user_var` from the loop node's `input_number`.
///
/// Seven invokes on one session: because `2` raises on every other call and
/// the loop body is its own pregel graph, each failing invoke checkpoints
/// *inside* the body (node `1` does not re-run) and the next one continues
/// from there. That walks `user_var` 1 → 11 → 21 → 31 for `[1, 2, 3]`, then
/// 2 → 12 → 22 for the second cycle `[4, 5]` / `input_number=2`.
#[tokio::test]
async fn workflow_with_loop_resumes_the_body_from_its_nested_checkpoint() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode4Cp::new("2"),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group.start_comp("1").expect("start 1");
    group.end_comp("3").expect("end 3");
    group
        .add_connection(EdgeSource::Single("1".to_string()), "2")
        .expect("1 -> 2");
    group
        .add_connection(EdgeSource::Single("2".to_string()), "3")
        .expect("2 -> 3");

    let loop_comp = AdvancedLoopComponent::new(
        Arc::new(group),
        Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
        Vec::new(),
        vec![
            Arc::new(OutputCallback::new(
                json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
            )),
            Arc::new(IntermediateLoopVarCallback::new(
                json!({"user_var": "${input_number}"}),
            )),
        ],
    )
    .expect("advanced loop");

    let mut flow = Workflow::new(WorkflowCard {
        id: "test_workflow_with_loop".to_string(),
        ..Default::default()
    });
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &AdvancedLoopHandle(loop_comp),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"input_number": "${input_number}"})),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    // Python's four assertions all read the same shape: the workflow error
    // names the body node `2` and starts `workflow='` with the loop's
    // enclosing workflow (the tail is deliberately left unpinned upstream).
    let assert_inner_error = |err: BaseError, reason: &str| {
        assert_eq!(err.status(), StatusCode::WorkflowComponentExecutionError);
        let msg = err.to_string();
        assert!(
            msg.contains(&format!(
                "component '2' execute 'invoke' error, reason='inner error: {reason}', \
                 workflow='"
            )),
            "{msg}"
        );
    };

    let session_id = uuid::Uuid::new_v4().simple().to_string();
    let err = flow
        .invoke(
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("2 raises");
    assert_inner_error(err, "1");

    for reason in ["11", "21"] {
        let err = flow
            .invoke(
                InteractiveInput::new().to_value(),
                create_workflow_session_with_id(&session_id),
                None,
            )
            .await
            .err()
            .expect("2 raises again");
        assert_inner_error(err, reason);
    }

    let out = flow
        .invoke(
            InteractiveInput::new().to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [11, 12, 13], "user_var": 31})
    );

    // The second cycle restarts the array with fresh inputs on the same
    // session: `[4, 5]` with `input_number=2` walks 2 → 12 → 22.
    let err = flow
        .invoke(
            json!({"input_array": [4, 5], "input_number": 2}),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("2 raises");
    assert_inner_error(err, "2");

    let err = flow
        .invoke(
            InteractiveInput::new().to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .err()
        .expect("2 raises again");
    assert_inner_error(err, "12");

    let out = flow
        .invoke(
            InteractiveInput::new().to_value(),
            create_workflow_session_with_id(&session_id),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [14, 15], "user_var": 22})
    );
}

/// The outer graph shared by `test_workflow_with_loop_interactive` (`:268`)
/// and `test_workflow_with_loop_comp_interactive` (`:417`):
/// `s -> a -> l -> b -> e`, `s`/`e`/`a`/`b` identity (`MockStartNode` /
/// `MockEndNode` / `CommonNode`), with the loop component and its
/// `inputs_schema` supplied by the caller — Python builds the same `l`
/// node twice, once from a raw `AdvancedLoopComponent` and once from the
/// declarative `LoopComponent`.
fn loop_interactive_workflow(
    card_id: &str,
    loop_comp: &dyn ComponentComposable,
    loop_args: AddWorkflowCompArgs,
) -> Workflow {
    let mut flow = Workflow::new(WorkflowCard {
        id: card_id.to_string(),
        ..Default::default()
    });
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp("l", loop_comp, loop_args)
        .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }
    flow
}

/// One resume payload for the loop-interactive cases — Python's
/// `user_input = InteractiveInput(); user_input.update(interaction_id,
/// {"aa": "any key"})`, with the id read back off the suspended result.
fn loop_interactive_resume(interaction_id: &str) -> Value {
    let mut user_input = InteractiveInput::new();
    user_input
        .update(interaction_id, json!({"aa": "any key"}))
        .expect("update");
    user_input.to_value()
}

/// Drive one loop-interactive cycle the way Python's two cases do: the
/// opening plain `invoke` yields INTERACTION index 0, then `resume_indexes`
/// resume steps each yield the next INTERACTION, and the last resume
/// completes the workflow with `expected`.
///
/// Python asserts the whole `OutputSchema` **including** the payload id
/// (`'l.2'` — the loop node's id, a dot, the body node's id), so the id is
/// pinned here too rather than merely round-tripped.
async fn drive_loop_interactive(
    flow: &mut Workflow,
    session_id: &str,
    inputs: Value,
    resume_indexes: &[u32],
    expected: Value,
) {
    let out = flow
        .invoke(inputs, create_workflow_session_with_id(session_id), None)
        .await
        .expect("invoke");
    assert_eq!(out.state, WorkflowExecutionState::InputRequired);
    assert_eq!(
        interaction_id_of(&out.result),
        "l.2",
        "the interaction is reported under the loop body node's dotted id"
    );
    assert_eq!(out.result, json!([interaction_event("l.2", 0)]));
    let mut interaction_id = interaction_id_of(&out.result).to_string();

    for index in resume_indexes {
        let out = flow
            .invoke(
                loop_interactive_resume(&interaction_id),
                create_workflow_session_with_id(session_id),
                None,
            )
            .await
            .expect("resume");
        assert_eq!(out.state, WorkflowExecutionState::InputRequired);
        assert_eq!(out.result, json!([interaction_event("l.2", *index)]));
        interaction_id = interaction_id_of(&out.result).to_string();
    }

    let out = flow
        .invoke(
            loop_interactive_resume(&interaction_id),
            create_workflow_session_with_id(session_id),
            None,
        )
        .await
        .expect("complete");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, expected);
}

/// `res.result[0].payload.id` — the suspended node the caller must answer.
fn interaction_id_of(result: &Value) -> &str {
    result[0]["payload"]["id"].as_str().expect("payload id")
}

/// `test_workflow_with_interrupt.py:268 test_workflow_with_loop_interactive`
/// — the same `s -> a -> l(1 -> 2 -> 3) -> b -> e` as the C48 case, but the
/// body's node `2` is the **interactive** [`InteractiveNode4Cp`] (two
/// `interact` calls, so indexes 0 then 1). Reserve the loop's array of `n`
/// items and each round therefore suspends twice, which is what Python's
/// comment counts ("循环三次，共6个输入").
///
/// The interaction is reported under `l.2` — the loop node's id, a dot, the
/// body node's id — because the body runs inside the loop's own nested
/// session. `user_var` lands on `None` (not the answer dict): node `2`
/// returns the raw interaction payload `{"aa": "any key"}`, so node `3`'s
/// `${2.result}` finds no `result` key.
#[tokio::test]
async fn workflow_with_loop_interactive_suspends_twice_per_round() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &InteractiveNode4Cp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group.start_comp("1").expect("start 1");
    group.end_comp("3").expect("end 3");
    group
        .add_connection(EdgeSource::Single("1".to_string()), "2")
        .expect("1 -> 2");
    group
        .add_connection(EdgeSource::Single("2".to_string()), "3")
        .expect("2 -> 3");

    let loop_comp = AdvancedLoopComponent::new(
        Arc::new(group),
        Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
        Vec::new(),
        vec![
            Arc::new(OutputCallback::new(
                json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
            )),
            Arc::new(IntermediateLoopVarCallback::new(
                json!({"user_var": "${input_number}"}),
            )),
        ],
    )
    .expect("advanced loop");

    let mut flow = loop_interactive_workflow(
        "test_workflow_with_loop_interactive",
        &AdvancedLoopHandle(loop_comp),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"input_number": "${input_number}"})),
            ..Default::default()
        },
    );

    let session_id = uuid::Uuid::new_v4().simple().to_string();
    drive_loop_interactive(
        &mut flow,
        &session_id,
        json!({"input_array": [1, 2, 3], "input_number": 1}),
        &[1, 0, 1, 0, 1],
        json!({"array_result": [11, 12, 13], "user_var": null}),
    )
    .await;

    // Python's "重复执行" — the second cycle restarts the array with fresh
    // inputs on the same session: two rounds, so indexes 0,1,0,1.
    drive_loop_interactive(
        &mut flow,
        &session_id,
        json!({"input_array": [4, 5], "input_number": 2}),
        &[1, 0, 1],
        json!({"array_result": [14, 15], "user_var": null}),
    )
    .await;
}

/// `test_workflow_with_interrupt.py:417 test_workflow_with_loop_comp_interactive`
/// — the same graph, session and expected outputs as the `:268` case, but
/// the loop is built through the **declarative** [`LoopComponent`] wrapper
/// instead of a raw [`AdvancedLoopComponent`] plus two callbacks.
///
/// That moves everything the `:268` case passed as constructor arguments
/// into the loop node's `inputs_schema`: `loop_type` / `loop_array`
/// (→ the condition), `intermediate_var` (→ the intermediate callback) and
/// `output_schema` (→ the output callback, as `LoopComponent::new`'s second
/// argument). The observable behavior is identical on purpose — this is the
/// one case in the file that pins the two construction paths against each
/// other.
#[tokio::test]
async fn workflow_with_loop_comp_interactive_matches_the_advanced_form() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &InteractiveNode4Cp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group.start_comp("1").expect("start 1");
    group.end_comp("3").expect("end 3");
    group
        .add_connection(EdgeSource::Single("1".to_string()), "2")
        .expect("1 -> 2");
    group
        .add_connection(EdgeSource::Single("2".to_string()), "3")
        .expect("2 -> 3");

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
    )
    .expect("loop component");

    let mut flow = loop_interactive_workflow(
        "test_workflow_with_loop_interactive",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "input_number": "${input_number}",
                "loop_type": "array",
                "loop_array": {"item": "${a.array}"},
                "intermediate_var": {"user_var": "${input_number}"},
            })),
            ..Default::default()
        },
    );

    let session_id = uuid::Uuid::new_v4().simple().to_string();
    drive_loop_interactive(
        &mut flow,
        &session_id,
        json!({"input_array": [1, 2, 3], "input_number": 1}),
        &[1, 0, 1, 0, 1],
        json!({"array_result": [11, 12, 13], "user_var": null}),
    )
    .await;

    drive_loop_interactive(
        &mut flow,
        &session_id,
        json!({"input_array": [4, 5], "input_number": 2}),
        &[1, 0, 1],
        json!({"array_result": [14, 15], "user_var": null}),
    )
    .await;
}

/// `test_workflow.py:39 test_workflow_with_loop_number_condition` — the
/// count-driven sibling of `test_workflow_with_interrupt.py:189`, over the
/// module-level `create_workflow()` (`test_workflow.py:63-92`):
///
/// ```text
/// s -> a -> l(1 -> 2 -> 3) -> b -> e
/// ```
///
/// Three things differ from the array-driven loop. The body's `1` reads its
/// counter from `${l.index}` (`NumberCondition`'s round counter, 0-based)
/// instead of `${l.item}`; the running value lives in the **rooted**
/// intermediate variable `intermediate_loop_var.user_var`, so every
/// reference spells the root out — including `1`'s sibling `2`, the
/// `set_variable` target, and the output callback; and the condition is
/// `NumberCondition("${loop_number}")`, i.e. the round count is itself a
/// caller input.
///
/// All three invokes run to `Completed`: `l.index` walks 0 → 1 → 2 (so `1`
/// yields 10, 11, 12) while `2` accumulates `input_number + 10 * round`
/// into `user_var` through `3`. Python's third invoke rebuilds the workflow
/// first, so this port does too — the expected values are identical to the
/// second invoke, the point being that a fresh graph reproduces them.
#[tokio::test]
async fn workflow_with_loop_number_condition_counts_rounds_and_accumulates() {
    /// `test_workflow.py:63-92` `create_workflow()`.
    fn number_loop_workflow() -> Workflow {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp(
                "1",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.index}"})),
                    ..Default::default()
                },
            )
            .expect("add 1");
        group
            .add_workflow_comp(
                "2",
                &AddTenNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"source": "${l.intermediate_loop_var.user_var}"})),
                    ..Default::default()
                },
            )
            .expect("add 2");
        let set_variable: Map<String, Value> =
            serde_json::from_value(json!({"${l.intermediate_loop_var.user_var}": "${2.result}"}))
                .expect("mapping");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(set_variable).expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("add 3");
        // Python's list form (`start_nodes(["1"])`), which *replaces* the
        // start set rather than appending to it.
        group.start_nodes(["1"]).expect("start 1");
        group.end_nodes(["3"]).expect("end 3");
        group
            .add_connection(EdgeSource::Single("1".to_string()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".to_string()), "3")
            .expect("2 -> 3");

        let loop_comp = AdvancedLoopComponent::new(
            Arc::new(group),
            Arc::new(NumberCondition::new(json!("${loop_number}"))),
            Vec::new(),
            vec![
                Arc::new(OutputCallback::new(json!({
                    "results": "${1.result}",
                    "user_var": "${l.intermediate_loop_var.user_var}"
                }))),
                Arc::new(
                    IntermediateLoopVarCallback::new(json!({"user_var": "${input_number}"}))
                        .with_root("intermediate_loop_var"),
                ),
            ],
        )
        .expect("advanced loop");

        let mut flow = Workflow::new(WorkflowCard {
            id: "test_workflow_with_loop_number_condition".to_string(),
            ..Default::default()
        });
        flow.set_start_comp("s", &IdentityNode, None, None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &IdentityNode,
            Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        // Python registers `a` **without** an `inputs_schema`
        // (`test_workflow.py:68`) — nothing reads its output, and the port
        // must accept a spec-less registration on a non-start node too.
        flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
            .expect("add a");
        flow.add_workflow_comp(
            "b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(
                    json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
                ),
                ..Default::default()
            },
        )
        .expect("add b");
        flow.add_workflow_comp(
            "l",
            &AdvancedLoopHandle(loop_comp),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"input_number": "${input_number}"})),
                ..Default::default()
            },
        )
        .expect("add l");
        for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
            flow.add_connection(EdgeSource::Single(source.to_string()), target)
                .expect("connection");
        }
        flow
    }

    async fn run(flow: &mut Workflow, inputs: Value) -> Value {
        // Python creates a fresh session per invoke, so no checkpoint
        // carries between them.
        let out = flow
            .invoke(inputs, create_workflow_session(), None)
            .await
            .expect("loop completes");
        assert_eq!(out.state, WorkflowExecutionState::Completed);
        out.result
    }

    let mut flow = number_loop_workflow();
    assert_eq!(
        run(&mut flow, json!({"input_number": 1, "loop_number": 3})).await,
        json!({"array_result": [10, 11, 12], "user_var": 31})
    );
    assert_eq!(
        run(&mut flow, json!({"input_number": 2, "loop_number": 2})).await,
        json!({"array_result": [10, 11], "user_var": 22})
    );

    let mut rebuilt = number_loop_workflow();
    assert_eq!(
        run(&mut rebuilt, json!({"input_number": 2, "loop_number": 2})).await,
        json!({"array_result": [10, 11], "user_var": 22})
    );
}

/// `mock_nodes.py:287` `AddTenNode` *with* its optional `check_map`
/// (`mock_nodes.py:299-301`): before returning `{"result": source + 10}` it
/// asserts each checked key equals the global it names — Python's
/// `generate_value` resolves a `"${ref}"` string through
/// `session.get_global_state(extract_origin_key(value))`. Only the
/// single-entry shape `{"check": "${s.a}"}` is exercised by the port, so
/// the fixture carries the key/path pair rather than a map.
///
/// The assertion is the test's own: it pins that a node **inside** a loop
/// body can still read an **outer** node's output (`${s.a}`), which is the
/// point of `test_workflow.py`'s `check_map` here.
#[derive(Clone)]
struct CheckedAddTenNode {
    key: String,
    global_path: String,
}

#[async_trait::async_trait]
impl ComponentExecutable for CheckedAddTenNode {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let expected = session
            .get_global_state(&json!(self.global_path))
            .unwrap_or(Value::Null);
        assert_eq!(
            inputs.get(&self.key).cloned().unwrap_or(Value::Null),
            expected,
            "check_map[{}] vs ${}",
            self.key,
            self.global_path
        );
        let source = inputs.get("source").and_then(Value::as_i64).unwrap_or(0);
        Ok(json!({"result": source + 10}))
    }
}

impl ComponentComposable for CheckedAddTenNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:260 test_workflow_with_loop` — the loop body grown to
/// four nodes, one of which reads an **outer** node's output:
///
/// ```text
/// s -> a -> l(1 -> 2 -> 3 -> 4) -> b -> e
/// ```
///
/// Against the `test_workflow_with_interrupt.py:189` loop, three things are
/// new. `s` carries an `inputs_schema` (`{"a": "${input_number}"}`) instead
/// of being a bare identity, so its output is readable as `${s.a}` from
/// *inside* the body — which is exactly what node `1`'s `check_map`
/// (`CheckedAddTenNode`, `mock_nodes.py:287`) asserts every round, and what
/// the intermediate callback seeds `user_var` from. The body ends on a
/// fourth node `4: CommonNode({"index": "${l.index}"})`, whose value the
/// output callback appends per round as `index_collect` — so the loop's
/// outputs gain a third key, `index`, reporting the round counter.
///
/// Both invokes use a **fresh session** (Python calls
/// `create_workflow_session()` per run), so neither resumes anything:
/// `[1, 2, 3]`/`input_number=1` → `{"array_result": [11, 12, 13],
/// "user_var": 31, "index": [0, 1, 2]}` and `[4, 5]`/`2` →
/// `{"array_result": [14, 15], "user_var": 22, "index": [0, 1]}`.
#[tokio::test]
async fn workflow_with_loop_reads_an_outer_node_and_collects_the_index() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &CheckedAddTenNode {
                key: "check".to_string(),
                global_path: "s.a".to_string(),
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}", "check": "${s.a}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group
        .add_workflow_comp(
            "4",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"index": "${l.index}"})),
                ..Default::default()
            },
        )
        .expect("add 4");
    // Python's `start_comp("1")` / `end_comp("4")`: `str` *appends*, so
    // these are the two the port keeps.
    group.start_comp("1").expect("start 1");
    group.end_comp("4").expect("end 4");
    for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = AdvancedLoopComponent::new(
        Arc::new(group),
        Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
        Vec::new(),
        vec![
            Arc::new(OutputCallback::new(json!({
                "results": "${1.result}",
                "user_var": "${l.user_var}",
                "index_collect": "${4.index}"
            }))),
            Arc::new(IntermediateLoopVarCallback::new(
                json!({"user_var": "${s.a}"}),
            )),
        ],
    )
    .expect("advanced loop");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "s",
        &IdentityNode,
        Some(json!({"a": "${input_number}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({
            "array_result": "${b.array_result}",
            "user_var": "${b.user_var}",
            "index": "${l.index_collect}"
        })),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &AdvancedLoopHandle(loop_comp),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"input_number": "${input_number}"})),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [11, 12, 13], "user_var": 31, "index": [0, 1, 2]})
    );

    let out = flow
        .invoke(
            json!({"input_array": [4, 5], "input_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [14, 15], "user_var": 22, "index": [0, 1]})
    );
}

/// `test_workflow.py:308 test_workflow_with_loop_component` — the
/// **declarative twin** of the case above: same four-node body, same outer
/// graph, same expected outputs, but the loop is a
/// [`LoopComponent`] rather than an [`AdvancedLoopComponent`] plus two
/// explicit callbacks.
///
/// Everything the `:260` case passed as constructor arguments moves into
/// the loop node's `inputs_schema`: `loop_type: "array"` + `loop_array:
/// {"item": "${a.array}"}` describe the condition, `intermediate_var:
/// {"user_var": "${s.a}"}` the intermediate callback, and the output
/// callback's format is `LoopComponent::new`'s second argument. The second
/// assertion below is a *fresh session* run of a different array — as in
/// `:260`, nothing resumes.
#[tokio::test]
async fn workflow_with_loop_component_matches_the_advanced_form() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &CheckedAddTenNode {
                key: "check".to_string(),
                global_path: "s.a".to_string(),
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}", "check": "${s.a}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group
        .add_workflow_comp(
            "4",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"index": "${l.index}"})),
                ..Default::default()
            },
        )
        .expect("add 4");
    group.start_comp("1").expect("start 1");
    group.end_comp("4").expect("end 4");
    for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({
            "results": "${1.result}",
            "user_var": "${l.user_var}",
            "index_collect": "${4.index}"
        }),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "s",
        &IdentityNode,
        Some(json!({"a": "${input_number}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({
            "array_result": "${b.array_result}",
            "user_var": "${b.user_var}",
            "index": "${l.index_collect}"
        })),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "array",
                "loop_array": {"item": "${a.array}"},
                "intermediate_var": {"user_var": "${s.a}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [11, 12, 13], "user_var": 31, "index": [0, 1, 2]})
    );

    let out = flow
        .invoke(
            json!({"input_array": [4, 5], "input_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [14, 15], "user_var": 22, "index": [0, 1]})
    );
}

/// `test_workflow.py:355 test_workflow_with_loop_component_number_condition`
/// — the declarative twin of `:39` (the `AdvancedLoopComponent` +
/// `NumberCondition` case), the same way the previous test twins `:260`.
///
/// `loop_type: "number"` + `loop_number: "${loop_number}"` become the
/// `NumberCondition`, and `intermediate_var: {"user_var":
/// "${input_number}"}` the (rootless) intermediate callback. The body is
/// the three-node `1 (${l.index}) -> 2 (${l.user_var}) -> 3
/// (LoopSetVariable)` chain, so `1` counts rounds while `2` accumulates.
///
/// Python runs the **two-round** case first and the three-round one second;
/// both use a fresh session, so each is an independent run.
#[tokio::test]
async fn workflow_with_loop_component_number_condition_matches_the_advanced_form() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.index}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group.start_nodes(["1"]).expect("start 1");
    group.end_nodes(["3"]).expect("end 3");
    for (source, target) in [("1", "2"), ("2", "3")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
        .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "number",
                "loop_number": "${loop_number}",
                "intermediate_var": {"user_var": "${input_number}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_number": 2, "loop_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11], "user_var": 22})
    );

    let out = flow
        .invoke(
            json!({"input_number": 1, "loop_number": 3}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11, 12], "user_var": 31})
    );
}

/// `test_workflow.py:397 test_workflow_with_loop_component_expression_condition`
/// — the same graph, body and expected values as the number-condition test
/// above; only the loop node's `inputs_schema` changes. `loop_type:
/// "expression"` + `bool_expression: "(${l.index} != ${loop_number})"`
/// replaces `loop_number` with an expression over the very same two
/// globals, so the round count it produces has to agree: `loop_number == 2`
/// stops after index 1, `loop_number == 3` after index 2.
#[tokio::test]
async fn workflow_with_loop_component_expression_condition_matches_the_advanced_form() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.index}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group.start_nodes(["1"]).expect("start 1");
    group.end_nodes(["3"]).expect("end 3");
    for (source, target) in [("1", "2"), ("2", "3")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
        .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "expression",
                "bool_expression": "(${l.index} != ${loop_number})",
                "intermediate_var": {"user_var": "${input_number}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_number": 2, "loop_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11], "user_var": 22})
    );

    let out = flow
        .invoke(
            json!({"input_number": 1, "loop_number": 3}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11, 12], "user_var": 31})
    );
}

/// `test_workflow.py:439 test_workflow_with_loop_component_always_true`
/// — the declarative `loop_type: "always_true"` form, which has no
/// condition of its own: the loop only stops because a body node is a
/// [`LoopBreakComponent`].
///
/// The body grows two nodes past the three-node chain: `sw`, a
/// [`BranchComponent`] routing on `${l.index} >= ${loop_number} - 1` to
/// `4` (the break node) or on `${l.index} < ${loop_number} - 1` to `5`
/// (the group's end node), plus the `4 -> 5` edge. Both routes still reach
/// `5`, so every round runs `1 -> 2 -> 3`, only the last one also runs
/// `4` — which asks the controller to break and therefore ends the loop
/// after that round. The expected values are the same as in the number /
/// expression cases: two rounds give `[10, 11]` / `22`, three give
/// `[10, 11, 12]` / `31`.
#[tokio::test]
async fn workflow_with_loop_component_always_true_matches_the_advanced_form() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.index}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");

    let sw = BranchComponent::new();
    sw.add_branch(
        BranchCondition::Expression("${l.index} >= ${loop_number} - 1".into()),
        vec!["4"],
        Some("1"),
    )
    .expect("branch 1");
    sw.add_branch(
        BranchCondition::Expression("${l.index} < ${loop_number} - 1".into()),
        vec!["5"],
        Some("2"),
    )
    .expect("branch 2");
    group
        .add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
        .expect("add sw");

    group
        .add_workflow_comp(
            "4",
            &LoopBreakComponent::new(),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 4");
    group
        .add_workflow_comp(
            "5",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({})),
                ..Default::default()
            },
        )
        .expect("add 5");

    group.start_nodes(["1"]).expect("start 1");
    group.end_nodes(["5"]).expect("end 5");
    for (source, target) in [("1", "2"), ("2", "3"), ("3", "sw"), ("4", "5")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp("a", &CommonNode, AddWorkflowCompArgs::default())
        .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "always_true",
                "intermediate_var": {"user_var": "${input_number}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_number": 2, "loop_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11], "user_var": 22})
    );

    let out = flow
        .invoke(
            json!({"input_number": 1, "loop_number": 3}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"array_result": [10, 11, 12], "user_var": 31})
    );
}

/// `test_workflow.py:494 test_workflow_with_loop_component_break`
/// — an `array` loop that stops on the **first** round because the body's
/// last node is a [`LoopBreakComponent`]: the `3 -> 4` edge runs `4` after
/// the round's output has been produced, and `4` asks the controller to
/// break, so the loop never advances to the second element.
///
/// `4` is deliberately **not** part of `start_nodes` / `end_nodes` — the
/// group still ends at `3` (as in Python); the break node is only reachable
/// through the `3 -> 4` edge.
///
/// `input_array: [1, 2, 3]` / `input_number: 1` gives `[11]` / `11`
/// (`1` gets `10 + 1`, `2` gets `10 + 1`, `user_var` picks up `2.result`);
/// `[4, 5]` / `2` gives `[14]` / `12`.
#[tokio::test]
async fn workflow_with_loop_component_break_stops_after_the_first_round() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    group
        .add_workflow_comp(
            "4",
            &LoopBreakComponent::new(),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 4");
    group.start_nodes(["1"]).expect("start 1");
    group.end_nodes(["3"]).expect("end 3");
    for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "array",
                "loop_array": {"item": "${a.array}"},
                "intermediate_var": {"user_var": "${input_number}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"array_result": [11], "user_var": 11}));

    let out = flow
        .invoke(
            json!({"input_array": [4, 5], "input_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"array_result": [14], "user_var": 12}));
}

/// `test_workflow.py:540 test_workflow_with_loop_break` — the
/// **explicit-construction twin** of the case above: same body (`1 -> 2 ->
/// 3 -> 4`, the break node hanging off the chain end and reachable only by
/// the `3 -> 4` edge), same outer graph, same expected outputs.
///
/// The difference is *how the loop is built*: an [`AdvancedLoopComponent`]
/// with `ArrayCondition({"item": "${a.array}"})`, the `OutputCallback` and
/// the (rootless) `IntermediateLoopVarCallback` passed as constructor
/// callbacks, and the break node passed as `break_nodes=[break_node]` —
/// the very same instance the group registered, so the controller wired in
/// `AdvancedLoopComponent::new` is visible to the graph's copy. The loop
/// node's `inputs_schema` is then just `{"input_number":
/// "${input_number}"}`, since the condition no longer travels through it.
#[tokio::test]
async fn workflow_with_loop_break_stops_after_the_first_round() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &AddTenNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"source": "${l.user_var}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    let set_variable: Map<String, Value> =
        serde_json::from_value(json!({"${l.user_var}": "${2.result}"})).expect("mapping");
    group
        .add_workflow_comp(
            "3",
            &LoopSetVariableComponent::new(set_variable).expect("set variable"),
            AddWorkflowCompArgs::default(),
        )
        .expect("add 3");
    let break_node = LoopBreakComponent::new();
    group
        .add_workflow_comp("4", &break_node, AddWorkflowCompArgs::default())
        .expect("add 4");
    group.start_nodes(["1"]).expect("start 1");
    group.end_nodes(["3"]).expect("end 3");
    for (source, target) in [("1", "2"), ("2", "3"), ("3", "4")] {
        group
            .add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("body connection");
    }

    let loop_comp = AdvancedLoopComponent::new(
        Arc::new(group),
        Arc::new(ArrayCondition::new(json!({"item": "${a.array}"}))),
        vec![break_node],
        vec![
            Arc::new(OutputCallback::new(json!({
                "results": "${1.result}",
                "user_var": "${l.user_var}"
            }))),
            Arc::new(IntermediateLoopVarCallback::new(
                json!({"user_var": "${input_number}"}),
            )),
        ],
    )
    .expect("advanced loop");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &IdentityNode, None, None, None)
        .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "a",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"array": "${input_array}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &CommonNode,
        AddWorkflowCompArgs {
            inputs_schema: Some(
                json!({"array_result": "${l.results}", "user_var": "${l.user_var}"}),
            ),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_workflow_comp(
        "l",
        &AdvancedLoopHandle(loop_comp),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"input_number": "${input_number}"})),
            ..Default::default()
        },
    )
    .expect("add l");
    for (source, target) in [("s", "a"), ("a", "l"), ("l", "b"), ("b", "e")] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"input_array": [1, 2, 3], "input_number": 1}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"array_result": [11], "user_var": 11}));

    let out = flow
        .invoke(
            json!({"input_array": [4, 5], "input_number": 2}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"array_result": [14], "user_var": 12}));
}

/// `test_workflow.py:1058 test_sub_workflow_mixed_batch_and_stream_output` —
/// the C73 graph, but the dual-ability node lives inside a **sub workflow**
/// (`SubWorkflowComponent`) whose streaming End feeds the outer streaming End.
///
/// The inner `flow` is exactly C73's shape (`start -> {A(stream), B(invoke)} ->
/// C(transform+stream) -> end(streaming)`); the outer workflow is
/// `s -> sub_flow -> e`, both Ends streaming, with the outer End's
/// `stream_inputs_schema` reading the sub-workflow's `output` map as a single
/// leaf. Python drains `stream_modes=[OUTPUT]` and asserts **8** frames in
/// declaration order, each shaped `{"output": {"result": {"<leaf>": value}}}` —
/// i.e. the inner End's eight leaves arrive nested under the outer `result`.
#[tokio::test]
async fn sub_workflow_mixed_batch_and_stream_output_nests_the_inner_end_frames() {
    // ---- inner flow: C73's graph, `start -> A/B -> C -> end`, End streaming.
    let mut sub_flow = Workflow::new(WorkflowCard::default());
    sub_flow
        .set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
            None,
            None,
        )
        .expect("sub start");
    let component_inputs = json!({"a": "${start.a}", "b": "${start.b}"});
    sub_flow
        .add_workflow_comp(
            "A",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(component_inputs.clone()),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("sub add A");
    sub_flow
        .add_workflow_comp(
            "B",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(component_inputs),
                comp_ability: Some(vec![ComponentAbility::Invoke]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("sub add B");
    sub_flow
        .add_workflow_comp(
            "C",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${B.result}", "b": "${B.result}"})),
                stream_inputs_schema: Some(json!({
                    "data": {
                        "a_A": "${A.a}", "op_A": "${A.op}",
                        "b_A": "${A.b}", "result_A": "${A.result}",
                    },
                })),
                comp_ability: Some(vec![ComponentAbility::Transform, ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("sub add C");
    sub_flow
        .set_end_comp(
            "end",
            &End::default(),
            None,
            None,
            Some(json!({
                "a": "${C.a}", "op": "${C.op}", "b": "${C.b}", "result": "${C.result}",
                "a_A": "${C.a_A}", "op_A": "${C.op_A}", "b_A": "${C.b_A}",
                "result_A": "${C.result_A}",
            })),
            None,
            Some("streaming"),
            None,
        )
        .expect("sub end");
    sub_flow
        .add_connection(EdgeSource::Single("start".to_string()), "A")
        .expect("start->A");
    sub_flow
        .add_connection(EdgeSource::Single("start".to_string()), "B")
        .expect("start->B");
    sub_flow
        .add_stream_connection("A", "C")
        .expect("A->C (stream)");
    sub_flow
        .add_connection(EdgeSource::Single("B".to_string()), "C")
        .expect("B->C");
    sub_flow
        .add_stream_connection("C", "end")
        .expect("C->end (stream)");

    // ---- outer workflow: `s -> sub_flow -> e`, both Ends streaming.
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp("s", &Start, Some(json!({"data": "${inputs}"})), None, None)
        .expect("set start");
    flow.add_workflow_comp(
        "sub_flow",
        &SubWorkflowComponent::new(sub_flow, false),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"user_inputs": "${s.data}"})),
            ..Default::default()
        },
    )
    .expect("add sub_flow");
    flow.set_end_comp(
        "e",
        &End::default(),
        None,
        None,
        Some(json!({"result": "${sub_flow.output}"})),
        None,
        Some("streaming"),
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("s".to_string()), "sub_flow")
        .expect("s->sub_flow");
    flow.add_stream_connection("sub_flow", "e")
        .expect("sub_flow->e (stream)");

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"inputs": {"a": 1, "b": 2}}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let end_frames: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .filter(|chunk| chunk.type_ == "end node stream")
        .map(|chunk| chunk.payload.clone())
        .collect();
    // Declaration order of the inner End's `stream_inputs_schema`; the inner
    // leaves arrive nested under the outer End's single `result` leaf.
    let expected: Vec<Value> = [
        ("a", json!(3)),
        ("op", json!("+")),
        ("b", json!(3)),
        ("result", json!(6)),
        ("a_A", json!(1)),
        ("op_A", json!("+")),
        ("b_A", json!(2)),
        ("result_A", json!(3)),
    ]
    .into_iter()
    .map(|(leaf, value)| json!({"output": {"result": {leaf: value}}}))
    .collect();
    assert_eq!(end_frames.len(), 8, "{end_frames:?}");
    for frame in &expected {
        assert!(
            end_frames.contains(frame),
            "missing {frame:?} in {end_frames:?}"
        );
    }
}

/// `test_workflow.py:1114` `BranchMergeTransform` — a per-case TRANSFORM that
/// merges its keyed input streams into one, tagging each chunk
/// `"{key}:{value}"`. Python iterates `inputs.items()` (dict order = the
/// `stream_inputs_schema` declaration order) and drains each stream in turn.
#[derive(Clone)]
struct BranchMergeTransform;

#[async_trait::async_trait]
impl ComponentExecutable for BranchMergeTransform {
    async fn transform(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let InputValue::Map(leaves) = inputs else {
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[("reason", json!("merge transform inputs must be a map"))],
            ));
        };
        let mut parts: Vec<GraphStream<Value>> = Vec::new();
        for (key, leaf) in leaves {
            if let InputValue::Stream(source) = leaf {
                parts.push(Box::pin(futures::StreamExt::map(source, move |item| {
                    item.map(|chunk| json!({"value": format!("{key}:{}", python_str(&chunk))}))
                })));
            }
        }
        Ok(Box::pin(futures::StreamExt::flatten(
            futures::stream::iter(parts),
        )))
    }
}

impl ComponentComposable for BranchMergeTransform {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:1114 test_end_stream_with_mutually_exclusive_branch_stream_inputs`
/// — a `BranchRouter` picks `A` or `B` from `${start_id.route}`; the two
/// producers are **mutually exclusive**, so the merge TRANSFORM `C` sees only
/// one live stream even though its `stream_inputs_schema` declares both keys.
/// Python runs the graph twice and asserts two frames each time, the payload
/// carrying the winning key's prefix (`a_value:` for route `A`, `b_value:`
/// for route `B`) and the producer's 1/2 chunks.
#[tokio::test]
async fn end_stream_with_mutually_exclusive_branch_stream_inputs_picks_the_routed_producer() {
    let build = || {
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start_id",
            &Start,
            Some(json!({
                "route": "${user_inputs.route}",
                "a": "${user_inputs.a}",
                "b": "${user_inputs.b}",
            })),
            None,
            None,
        )
        .expect("set start");
        let router = BranchRouter::new(false);
        router
            .add_branch(
                BranchCondition::Expression("${start_id.route} == 'A'".into()),
                "A",
                Some("A"),
            )
            .expect("branch A");
        router
            .add_branch(
                BranchCondition::Expression("${start_id.route} == 'B'".into()),
                "B",
                Some("B"),
            )
            .expect("branch B");
        flow.add_conditional_connection("start_id", Arc::new(router))
            .expect("conditional connection");
        for name in ["A", "B"] {
            flow.add_workflow_comp(
                name,
                &StreamCompNode,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"value": "${start_id.a}"})),
                    comp_ability: Some(vec![ComponentAbility::Stream]),
                    wait_for_all: Some(true),
                    ..Default::default()
                },
            )
            .expect("add producer");
        }
        flow.add_workflow_comp(
            "C",
            &BranchMergeTransform,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({
                    "b_value": "${B.value}",
                    "a_value": "${A.value}",
                })),
                comp_ability: Some(vec![ComponentAbility::Transform]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add C");
        flow.set_end_comp(
            "end_id",
            &End::default(),
            None,
            None,
            Some(json!({"result": "${C.value}"})),
            None,
            Some("streaming"),
            None,
        )
        .expect("set end");
        flow.add_stream_connection("A", "C").expect("A->C (stream)");
        flow.add_stream_connection("B", "C").expect("B->C (stream)");
        flow.add_stream_connection("C", "end_id")
            .expect("C->end (stream)");
        flow
    };

    for (route, prefix) in [("A", "a_value"), ("B", "b_value")] {
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        build()
            .stream(
                json!({"user_inputs": {"route": route, "a": 1, "b": 2}}),
                create_workflow_session(),
                None,
                Some(vec![StreamMode::Output]),
                move |chunk| {
                    sink.lock().expect("lock").push(chunk);
                },
            )
            .await
            .expect("stream completes");
        let payloads: Vec<Value> = chunks
            .lock()
            .expect("lock")
            .iter()
            .filter(|chunk| chunk.type_ == "end node stream")
            .map(|chunk| chunk.payload.clone())
            .collect();
        assert_eq!(
            payloads,
            vec![
                json!({"output": {"result": format!("{prefix}:1")}}),
                json!({"output": {"result": format!("{prefix}:2")}}),
            ],
            "route {route}"
        );
    }
}

/// `test_workflow.py:1430 test_workflow_with_loop_component_multi_abilities`
/// — a loop body whose round output is consumed **twice at once**: once as a
/// batch edge and once as a stream edge into a collect node.
///
/// ```text
/// s -> l -> e            l's body:
///                        1 --> 2 - -+
///                        |         +--> 4
///                        +-- 3 - -+
/// ```
///
/// The body's `1` is a plain identity (`CommonNode`), so both of its faces
/// carry the same value: the batch edge `1 -> 2` hands `{"result": item}` to
/// `2`, and the **stream** edge `1 =stream> 3` hands the same `result` leaf to
/// `3` — a `CollectCompNode` (`comp_ability=[collect]`) whose
/// `stream_inputs_schema {"value": "${1.result}"}` makes each chunk a raw
/// number, so `3` sums the round's single item back into `{"value": item}`.
/// `4` merges the two faces as `result1` (batch) / `result2` (stream) and the
/// loop's output callback accumulates one entry per round for each.
///
/// Because `1.result`, `2.result` and `3.value` all reduce to the item, both
/// loops over `[1, 2, 3]` return the same `[1, 2, 3]` — which is exactly what
/// the Python assertion pins (`result1` proves the batch face ran, `result2`
/// proves the collect face did).
#[tokio::test]
async fn workflow_with_loop_component_multi_abilities_collects_and_forwards_each_round() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "1",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"result": "${l.item}"})),
                ..Default::default()
            },
        )
        .expect("add 1");
    group
        .add_workflow_comp(
            "2",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"result": "${1.result}"})),
                ..Default::default()
            },
        )
        .expect("add 2");
    group
        .add_workflow_comp(
            "3",
            &CollectCompNode,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({"value": "${1.result}"})),
                ..Default::default()
            },
        )
        .expect("add 3");
    group
        .add_workflow_comp(
            "4",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"result1": "${2.result}", "result2": "${3.value}"})),
                ..Default::default()
            },
        )
        .expect("add 4");
    group.start_comp("1").expect("start 1");
    group.end_comp("4").expect("end 4");
    group
        .add_connection(EdgeSource::Single("1".to_string()), "2")
        .expect("1 -> 2");
    group.add_stream_connection("1", "3").expect("1 =stream> 3");
    group
        .add_connection(EdgeSource::Single("2".to_string()), "4")
        .expect("2 -> 4");
    group
        .add_connection(EdgeSource::Single("3".to_string()), "4")
        .expect("3 -> 4");

    let loop_comp = LoopComponent::new(
        Arc::new(group),
        json!({"result1": "${4.result1}", "result2": "${4.result2}"}),
    )
    .expect("loop component");

    let mut flow = Workflow::new(WorkflowCard {
        id: "test_workflow_with_loop_component_multi_abilities".to_string(),
        ..Default::default()
    });
    flow.set_start_comp(
        "s",
        &IdentityNode,
        Some(json!({"a": "${input_array}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "e",
        &IdentityNode,
        Some(json!({"result1": "${l.result1}", "result2": "${l.result2}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_workflow_comp(
        "l",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "array",
                "loop_array": {"item": "${s.a}"},
            })),
            ..Default::default()
        },
    )
    .expect("add l");
    flow.add_connection(EdgeSource::Single("s".to_string()), "l")
        .expect("s -> l");
    flow.add_connection(EdgeSource::Single("l".to_string()), "e")
        .expect("l -> e");

    let out = flow
        .invoke(
            json!({"input_array": [1, 2, 3]}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"result1": [1, 2, 3], "result2": [1, 2, 3]})
    );
}

/// `test_workflow.py:1512 test_sub_flow_multi_stream_output` — a **streaming
/// sub-workflow invoked as a batch**, whose frames come back as one
/// `{"stream": [...]}` dict.
///
/// ```text
/// sub_start --> +--> sub_a (slow invoke) - - +
///               |                           +--> sub_end (streaming)
///               +--> sub_b (stream) - - - - +
///
/// start -> sub_flow -> end
/// ```
///
/// The inner End declares a batch leaf (`result_a`) and a stream leaf
/// (`result_b`), so it emits one frame per leaf: the stream leaf first, then
/// the batch leaf (the 100 ms `sub_a` invoke keeps that order stable, as in
/// Python; the frame order is unchanged with a zero wait, so the wait is
/// pacing, not a race guard). Because the inner End sits under a
/// **sub**-graph, `vertex.py:647` sends each frame's *payload* (not the whole
/// `OutputSchema`) into the sub-workflow queue, which is why the collected
/// entries are `{"output": {...}}` dicts; `Workflow::_sub_invoke`
/// (`workflow.py:600-618`) then hands them back as `dict(stream=messages)`
/// instead of reading the end node's state.
///
/// The outer End is a plain batch node whose single leaf is a **bare node
/// reference** — `inputs_schema {"result": "${sub_flow}"}`. That resolves
/// through `get_by_schema` to `io_state["sub_flow"]`, the node's whole io
/// subtree, not just its outputs: the sub-workflow runs on a `NodeSession`
/// whose `executable_id` is `sub_flow`, so its user inputs land at
/// `sub_flow.query` (`commit_user_inputs` wraps them under the node id) and
/// its inner nodes' outputs at `sub_flow.<inner>`. Python's assertion indexes
/// straight through to `["stream"]` for exactly that reason; this port does
/// the same.
///
/// The outer stream is therefore exactly **one** frame, carrying the inner
/// End's two frames under `result.stream`.
#[tokio::test]
async fn sub_flow_multi_stream_output_returns_the_frames_as_one_stream_dict() {
    // ---- inner flow: streaming End with one batch + one stream leaf.
    let mut sub_flow = Workflow::new(WorkflowCard::default());
    sub_flow
        .set_start_comp(
            "sub_start",
            &Start,
            Some(json!({"out": "${query}"})),
            None,
            None,
        )
        .expect("sub start");
    sub_flow
        .add_workflow_comp(
            "sub_a",
            &SlowNode {
                wait: std::time::Duration::from_millis(100),
            },
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"out": "${sub_start.out}"})),
                ..Default::default()
            },
        )
        .expect("sub add sub_a");
    sub_flow
        .add_workflow_comp(
            "sub_b",
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"out": "${sub_start.out}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                ..Default::default()
            },
        )
        .expect("sub add sub_b");
    sub_flow
        .set_end_comp(
            "sub_end",
            &End::default(),
            Some(json!({"result_a": "${sub_a.out}"})),
            None,
            Some(json!({"result_b": "${sub_b.out}"})),
            None,
            Some("streaming"),
            None,
        )
        .expect("sub end");
    sub_flow
        .add_connection(EdgeSource::Single("sub_start".to_string()), "sub_a")
        .expect("sub_start->sub_a");
    sub_flow
        .add_connection(EdgeSource::Single("sub_start".to_string()), "sub_b")
        .expect("sub_start->sub_b");
    sub_flow
        .add_connection(EdgeSource::Single("sub_a".to_string()), "sub_end")
        .expect("sub_a->sub_end");
    sub_flow
        .add_stream_connection("sub_b", "sub_end")
        .expect("sub_b->sub_end (stream)");

    // ---- outer workflow: `start -> sub_flow -> end`, all batch.
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &Start,
        Some(json!({"out": "${query}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "sub_flow",
        &SubWorkflowComponent::new(sub_flow, false),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"query": "${start.out}"})),
            ..Default::default()
        },
    )
    .expect("add sub_flow");
    flow.set_end_comp(
        "end",
        &End::default(),
        Some(json!({"result": "${sub_flow}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "sub_flow")
        .expect("start->sub_flow");
    flow.add_connection(EdgeSource::Single("sub_flow".to_string()), "end")
        .expect("sub_flow->end");

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"query": "hello"}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let payloads: Vec<Value> = chunks
        .lock()
        .expect("lock")
        .iter()
        .map(|chunk| chunk.payload.clone())
        .collect();
    assert_eq!(payloads.len(), 1);
    assert_eq!(
        payloads[0]["output"]["result"]["stream"],
        json!([
            {"output": {"result_b": "hello"}},
            {"output": {"result_a": "hello"}},
        ])
    );
}

// ===========================================================================
// 分支 + End 死锁复现族（Topology A / B）
//
// Python `test_workflow.py:1995-2248` 的第二套 `StreamMockLLM` /
// `_build_topology_a_flow` / `_build_topology_b_flow` / `_run_stream_and_collect`
// 夹具，以及四个用例（`test_workflow.py:2384/2410/2446/2470`）。同一份夹具与用例
// 在 `:1995-2248` 处**逐字节重复了一遍**（Python 模块级重定义只保留后一份，前一份
// 是死代码），所以这里只对位后来那一份的行号。
//
// 拓扑 A（`:2018`，规范里叫 "Branch-default direct to End"）：
//
// ```text
// node_start -> node_branch --if------> node_llm --stream--> node_end
//                           --default-------------------------> node_end
// ```
//
// End 的能力是 `[STREAM, TRANSFORM]` 混合模式（同时给了 `inputs_schema={}`
// 与 `stream_inputs_schema`），屏障 CNF 为 `[{llm, branch}]` 的 **OR 组**——任一
// 到达即放行。默认分支下 `node_llm` 根本不执行，所以没有流数据、`TRANSFORM` 的
// `stream_call` 不触发，`STREAM` 渲染 `{{result}}` 时拿到的是空段。
//
// 拓扑 B（`:2041`）：
//
// ```text
// node_start -> node_branch --if------> node_llm2 --stream--> node_end
//                           --default--> node_llm1 --stream--> node_end
// ```
//
// End 只有 `[TRANSFORM]`（没给 `inputs_schema`），`node_branch` **没有**直达
// End 的边，屏障 CNF 是 `[{llm1, llm2}]` 的 OR 组。未被选中的那一路 `raw_output`
// 为 `None`，模板里的 `{{result}}`/`{{result2}}` 被 sanitize 成空串。

/// `test_workflow.py:2285` `StreamMockLLM` — 同时具备 **invoke 与 stream**
/// 两种能力的假 LLM：两者都把 `{"raw_output": <response>}` 交出去，并置位
/// `ran`。
///
/// Python 用一个可变属性 `self.ran` 记录"跑过没有"，用例直接读组件实例——因为
/// Python 的 `add_workflow_comp` 存的就是传进去的那个对象。Rust 的
/// [`ComponentComposable::to_executable`] 会克隆出一个可执行体，所以这里用
/// `Arc<AtomicBool>` 让用例与图内副本共享同一个标志位。
///
/// Python 的 `__init__(name, response)` 里 `self._name` 只赋值、从不读取，
/// Rust 侧因此不带 `name` 字段（文档化分歧）。
#[derive(Clone)]
pub(crate) struct StreamMockLlm {
    response: String,
    pub(crate) ran: Arc<AtomicBool>,
}

impl StreamMockLlm {
    fn new(response: &str) -> Self {
        Self {
            response: response.to_string(),
            ran: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for StreamMockLlm {
    async fn invoke(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.ran.store(true, Ordering::SeqCst);
        Ok(json!({"raw_output": self.response}))
    }

    async fn stream(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        self.ran.store(true, Ordering::SeqCst);
        Ok(Box::pin(futures::stream::iter(std::iter::once(Ok(
            json!({"raw_output": self.response}),
        )))))
    }
}

impl ComponentComposable for StreamMockLlm {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:2303` `_build_topology_a_flow`：`node_start -> node_branch
/// -> (default -> End, if -> LLM -> End)`。
fn build_topology_a_flow(llm: &StreamMockLlm) -> Workflow {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "node_start",
        &Start,
        Some(json!({"query": "${query}"})),
        None,
        None,
    )
    .expect("set node_start");

    let branch = BranchComponent::new();
    branch
        .add_branch(
            BranchCondition::Expression("${node_start.query} == 'trigger_if'".into()),
            vec!["node_llm"],
            Some("node_branch-if"),
        )
        .expect("branch if");
    // `"True"` 是兜底分支：表达式语法里 `True`/`true` 都是布尔字面量。
    branch
        .add_branch(
            BranchCondition::Expression("True".into()),
            vec!["node_end"],
            Some("node_branch-default"),
        )
        .expect("branch default");
    flow.add_workflow_comp("node_branch", &branch, AddWorkflowCompArgs::default())
        .expect("add node_branch");
    flow.add_workflow_comp("node_llm", llm, AddWorkflowCompArgs::default())
        .expect("add node_llm");

    flow.set_end_comp(
        "node_end",
        &End::new(Some(json!({"responseTemplate": "End output: {{result}}"}))).expect("End"),
        Some(json!({})),
        None,
        Some(json!({"result": "${node_llm.raw_output}"})),
        None,
        Some("streaming"),
        None,
    )
    .expect("set node_end");

    flow.add_connection(EdgeSource::Single("node_start".to_string()), "node_branch")
        .expect("node_start -> node_branch");
    flow.add_stream_connection("node_llm", "node_end")
        .expect("node_llm -> node_end (stream)");
    flow
}

/// `test_workflow.py:2326` `_build_topology_b_flow`：两条分支都经一路 LLM
/// 再汇到 End，`node_branch` **不直连** End。
fn build_topology_b_flow(llm1: &StreamMockLlm, llm2: &StreamMockLlm) -> Workflow {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "node_start",
        &Start,
        Some(json!({"query": "${query}"})),
        None,
        None,
    )
    .expect("set node_start");

    let branch = BranchComponent::new();
    branch
        .add_branch(
            BranchCondition::Expression("length(${node_start.query}) >= 5".into()),
            vec!["node_llm2"],
            Some("node_branch-if"),
        )
        .expect("branch if");
    branch
        .add_branch(
            BranchCondition::Expression("True".into()),
            vec!["node_llm1"],
            Some("node_branch-default"),
        )
        .expect("branch default");
    flow.add_workflow_comp("node_branch", &branch, AddWorkflowCompArgs::default())
        .expect("add node_branch");
    flow.add_workflow_comp("node_llm1", llm1, AddWorkflowCompArgs::default())
        .expect("add node_llm1");
    flow.add_workflow_comp("node_llm2", llm2, AddWorkflowCompArgs::default())
        .expect("add node_llm2");

    flow.set_end_comp(
        "node_end",
        &End::new(Some(json!({
            "responseTemplate": "End: default: {{result}}...if branch:{{result2}}",
        })))
        .expect("End"),
        None,
        None,
        Some(json!({
            "result": "${node_llm1.raw_output}",
            "result2": "${node_llm2.raw_output}",
        })),
        None,
        Some("streaming"),
        None,
    )
    .expect("set node_end");

    flow.add_connection(EdgeSource::Single("node_start".to_string()), "node_branch")
        .expect("node_start -> node_branch");
    flow.add_stream_connection("node_llm1", "node_end")
        .expect("node_llm1 -> node_end (stream)");
    flow.add_stream_connection("node_llm2", "node_end")
        .expect("node_llm2 -> node_end (stream)");
    flow
}

/// `test_workflow.py:2353` `_run_stream_and_collect`：以
/// `stream_modes=[BaseStreamMode.OUTPUT]` 跑一遍 `flow.stream()`，把
/// `type == "end node stream"` 的帧的 `payload["response"]` 拼起来。
///
/// Python 的 `timeout=15.0` 是给 `asyncio.wait_for` 的死锁看门狗；Rust 侧没有
/// 对应包装，超时由测试框架自己的时长兜底（分歧，仅影响诊断体验）。
async fn run_topology_stream_and_collect(flow: &mut Workflow, inputs: Value) -> String {
    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        inputs,
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let collected = chunks.lock().expect("lock");
    collected
        .iter()
        .filter(|chunk| chunk.type_ == "end node stream")
        .map(|chunk| match chunk.payload.get("response") {
            // Python 的 `payload.get("response", "")` + `str(...)`：本族的
            // response 永远是字符串，`str()` 即恒等；缺键落到 `""`。
            None => String::new(),
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        })
        .collect::<Vec<String>>()
        .concat()
}

/// `test_workflow.py:2384 test_topology_a_default_path` — 拓扑 A 走默认分支：
/// End 直收 `node_branch`，LLM **不执行**。
///
/// LLM 不跑 → 没有流数据 → `TRANSFORM` 的 `stream_call` 不触发，`STREAM` 渲染
/// `{{result}}` 时拿不到变量。端到端只断言静态文本在，正是 Python 的
/// `"End output:" in rendered`（`:2405`）。
#[tokio::test]
async fn topology_a_default_path_renders_only_the_static_text() {
    let llm = StreamMockLlm::new("llm_stream_response");
    let mut flow = build_topology_a_flow(&llm);

    let rendered = run_topology_stream_and_collect(&mut flow, json!({"query": "other"})).await;

    assert!(
        !llm.ran.load(Ordering::SeqCst),
        "LLM should NOT execute on default path"
    );
    assert!(
        rendered.contains("End output:"),
        "Output should contain static text, got: {rendered}"
    );
}

/// `test_workflow.py:2410 test_topology_a_if_path` — 拓扑 A 走 if 分支：LLM
/// 执行并把流数据送到 End。
///
/// LLM 跑 → `stream_call` 触发 `TRANSFORM` → 渲染出
/// `"End output: llm_stream_response"`（`:2440`）。
#[tokio::test]
async fn topology_a_if_path_renders_the_llm_stream_response() {
    let llm = StreamMockLlm::new("llm_stream_response");
    let mut flow = build_topology_a_flow(&llm);

    let rendered = run_topology_stream_and_collect(&mut flow, json!({"query": "trigger_if"})).await;

    assert!(
        llm.ran.load(Ordering::SeqCst),
        "LLM should execute on if path"
    );
    assert!(
        rendered.contains("llm_stream_response"),
        "Output should contain LLM result, got: {rendered}"
    );
}

/// `test_workflow.py:2446 test_topology_b_default_path` — 拓扑 B 走默认分支：
/// LLM1 执行、LLM2 不执行。
///
/// LLM2 从未执行 → `result2` 为 `None` → sanitize 成 `""`；端到端断言
/// `"llm1_default_resp" in rendered`（`:2467`）。
#[tokio::test]
async fn topology_b_default_path_renders_llm1_only() {
    let llm1 = StreamMockLlm::new("llm1_default_resp");
    let llm2 = StreamMockLlm::new("llm2_if_resp");
    let mut flow = build_topology_b_flow(&llm1, &llm2);

    let rendered = run_topology_stream_and_collect(&mut flow, json!({"query": "abc"})).await;

    assert!(
        llm1.ran.load(Ordering::SeqCst),
        "LLM1 should execute on default path"
    );
    assert!(
        !llm2.ran.load(Ordering::SeqCst),
        "LLM2 should NOT execute on default path"
    );
    assert!(
        rendered.contains("llm1_default_resp"),
        "Output should contain LLM1 result, got: {rendered}"
    );
}

/// `test_workflow.py:2470 test_topology_b_if_path` — 拓扑 B 走 if 分支：LLM2
/// 执行、LLM1 不执行。
///
/// 与上一例镜像：`result` 为 `None` → sanitize 成 `""`，断言
/// `"llm2_if_resp" in rendered`（`:2490`）。
#[tokio::test]
async fn topology_b_if_path_renders_llm2_only() {
    let llm1 = StreamMockLlm::new("llm1_default_resp");
    let llm2 = StreamMockLlm::new("llm2_if_resp");
    let mut flow = build_topology_b_flow(&llm1, &llm2);

    let rendered =
        run_topology_stream_and_collect(&mut flow, json!({"query": "long_query_value"})).await;

    assert!(
        !llm1.ran.load(Ordering::SeqCst),
        "LLM1 should NOT execute on if path"
    );
    assert!(
        llm2.ran.load(Ordering::SeqCst),
        "LLM2 should execute on if path"
    );
    assert!(
        rendered.contains("llm2_if_resp"),
        "Output should contain LLM2 result, got: {rendered}"
    );
}

/// `test_workflow.py:2494 test_nested_branch_barrier_cnf_merge` — 嵌套分支的
/// 出口必须在 `wait_for_all` 处**按 OR 合并**，而不是跨层 AND。
///
/// ```text
/// start -> outer --if("inner")--> inner --if(val==1)--> a --+
///               --if("direct")-> c -------------------------+-> merge -> end
///                          inner --if(val==2)--> b --+
/// ```
///
/// `outer`/`inner` 都是 [`BranchComponent`]，分支 id 省略（Python 两参调用），
/// 目标写作裸节点名。`merge` 是 `wait_for_all=True` 的 [`CountNode`]：一次
/// 运行只应触发**一次**，所以 `{"count": 1}` 既是结果也是断言——若屏障把
/// `{a, b}` 或 `{inner, outer, c}` 当成 AND 组，`merge` 会等到永不出现的那
/// 一路而卡死，或按父节点数重复触发。
///
/// 输入 `{"route": "inner", "val": 1}` 只有 `a` 会真正产出，`merge` 因此把
/// `a`/`b`/`c` 看成一组的**首个到达**（OR 语义）。
///
/// 夹具映射：Python 的 `MockStartNode`/`Node1`/`MockEndNode` 三者
/// `invoke` 都是恒等（`mock_nodes.py:32/49/40`，前两者分别继承
/// `Start`/`MockNodeBase`），对应共享夹具 [`CommonNode`]；`MockEndNode` 覆写
/// 了 `End.invoke` 直接回输入，所以结果**不带** `End` 的 `{"output": …}` 包装，
/// 断言才写作裸 `{"count": 1}`。
#[tokio::test]
async fn nested_branch_barrier_cnf_merge_or_merges_nested_exits() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &CommonNode,
        Some(json!({"route": "${route}", "val": "${val}"})),
        None,
        None,
    )
    .expect("set start");

    let outer = BranchComponent::new();
    outer
        .add_branch(
            BranchCondition::Expression("${start.route} == 'inner'".into()),
            "inner",
            None,
        )
        .expect("outer if inner");
    outer
        .add_branch(
            BranchCondition::Expression("${start.route} == 'direct'".into()),
            "c",
            None,
        )
        .expect("outer if direct");

    let inner = BranchComponent::new();
    inner
        .add_branch(
            BranchCondition::Expression("${start.val} == 1".into()),
            "a",
            None,
        )
        .expect("inner if a");
    inner
        .add_branch(
            BranchCondition::Expression("${start.val} == 2".into()),
            "b",
            None,
        )
        .expect("inner if b");

    flow.add_workflow_comp("outer", &outer, AddWorkflowCompArgs::default())
        .expect("add outer");
    flow.add_workflow_comp("inner", &inner, AddWorkflowCompArgs::default())
        .expect("add inner");
    for (name, schema) in [
        ("a", json!({"a": "${start.val}"})),
        ("b", json!({"b": "${start.val}"})),
        ("c", json!({"c": "${start.route}"})),
    ] {
        flow.add_workflow_comp(
            name,
            &CommonNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(schema),
                ..Default::default()
            },
        )
        .expect("add leaf");
    }
    flow.add_workflow_comp(
        "merge",
        &CountNode::new(),
        AddWorkflowCompArgs {
            wait_for_all: Some(true),
            ..Default::default()
        },
    )
    .expect("add merge");
    flow.set_end_comp(
        "end",
        &CommonNode,
        Some(json!({"count": "${merge.count}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");

    for (source, target) in [
        ("start", "outer"),
        ("a", "merge"),
        ("b", "merge"),
        ("c", "merge"),
        ("merge", "end"),
    ] {
        flow.add_connection(EdgeSource::Single(source.to_string()), target)
            .expect("connection");
    }

    let out = flow
        .invoke(
            json!({"route": "inner", "val": 1}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(out.result, json!({"count": 1}));
}

/// `test_workflow.py:1888 test_consumer_fast_than_producer_node` —
/// “消费者比生产者快”的一张图，只靠 `stream_inputs_schema` 的**键控流**把两个
/// 生产者汇到同一个 COLLECT 消费者。
///
/// ```text
/// start_id -> A -batch-> B ------------------+
///             |                              +-- D -> end_id
///             +--stream--> C ---------------+
///               (A --stream--> C, B/C --stream--> D)
/// ```
///
/// 四项能力**全部由拓扑推导**（用例未给 `comp_ability`，本移植同此）：
/// `A`/`B` 各得 `[STREAM, INVOKE]`（既有批量入、又有批量出，且都出流边），
/// `C` 得 `[TRANSFORM]`（只吃流、只出流），`D` 得 `[COLLECT]`（吃两条流、出批量）。
/// 这正是 `_complete_stream_node_abilities` / `_complete_invoke_abilities`
/// 的判定结果（`_workflow.py:409-437`），也是"消费者快"的来源：`D` 不等
/// 两个生产者，而是各自按 `result` 叶子收集。
///
/// `D` 的 `stream_inputs_schema` 是**嵌套**的——`data1` 收 `C` 的四个叶子、
/// `data` 收 `B` 的四个叶子；`ComputeExecutor2.collect` 只对 `result` 叶子求和：
/// `C.result = 3`（来自 `A.result = 1+2`）、`B.result = 6`（`3+3`），故 9。
///
/// 断言与 Python 同形（`:1934-1936`）：输出流**恰一帧**，载荷
/// `{"output": {"final_result": 9}}`——`End()` 无 `responseTemplate`，
/// 所以发的是 `output` 包装而非 `response`。
#[tokio::test]
async fn consumer_fast_than_producer_node_collects_both_streams_into_nine() {
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start_id",
        &Start,
        Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
        None,
        None,
    )
    .expect("set start");
    flow.set_end_comp(
        "end_id",
        &End::default(),
        Some(json!({"final_result": "${D.result_collect}"})),
        None,
        None,
        None,
        Some("streaming"),
        None,
    )
    .expect("set end");

    flow.add_workflow_comp(
        "A",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"a": "${start_id.a}", "b": "${start_id.b}"})),
            ..Default::default()
        },
    )
    .expect("add A");
    flow.add_workflow_comp(
        "B",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"a": "${A.result}", "b": "${A.result}"})),
            ..Default::default()
        },
    )
    .expect("add B");
    flow.add_workflow_comp(
        "C",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            stream_inputs_schema: Some(json!({
                "a": "${A.a}", "op": "${A.op}", "b": "${A.b}", "result": "${A.result}",
            })),
            ..Default::default()
        },
    )
    .expect("add C");
    flow.add_workflow_comp(
        "D",
        &ComputeComponent2,
        AddWorkflowCompArgs {
            stream_inputs_schema: Some(json!({
                "data1": {
                    "a": "${C.a}", "op": "${C.op}",
                    "b": "${C.b}", "result": "${C.result}",
                },
                "data": {
                    "a": "${B.a}", "op": "${B.op}",
                    "b": "${B.b}", "result": "${B.result}",
                },
            })),
            ..Default::default()
        },
    )
    .expect("add D");

    flow.add_connection(EdgeSource::Single("start_id".to_string()), "A")
        .expect("start_id->A");
    flow.add_connection(EdgeSource::Single("A".to_string()), "B")
        .expect("A->B");
    flow.add_stream_connection("A", "C").expect("A->C (stream)");
    flow.add_stream_connection("B", "D").expect("B->D (stream)");
    flow.add_stream_connection("C", "D").expect("C->D (stream)");
    flow.add_connection(EdgeSource::Single("D".to_string()), "end_id")
        .expect("D->end_id");

    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    flow.stream(
        json!({"user_inputs": {"a": 1, "b": 2}}),
        create_workflow_session(),
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream completes");

    let collected = chunks.lock().expect("lock");
    assert_eq!(collected.len(), 1, "{collected:?}");
    assert_eq!(collected[0].payload, json!({"output": {"final_result": 9}}));
}

/// `test_workflow.py:1929` `PrintInputsNode` — 把 `data` 叶子摊成 `"k:v"`
/// 再以 `;;;` 连接；非 dict 的 `data` 原样返回。
///
/// 只被 `:1940` 使用，故留作本族本地夹具。Python 的 `f"{k}:{v}"` 对字符串值
/// 渲染裸串、对数字渲染十进制，Rust 侧用 [`Value::to_string`]（JSON 标量的
/// 数字/布尔与 `f"{v}"` 同形，字符串会带引号——本用例的 `v` 恒为数字）。
#[derive(Clone)]
struct PrintInputsNode;

#[async_trait::async_trait]
impl ComponentExecutable for PrintInputsNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let data = inputs.get("data").cloned().unwrap_or(Value::Null);
        Ok(match data {
            Value::Object(map) => Value::String(
                map.iter()
                    .map(|(key, value)| format!("{key}:{value}"))
                    .collect::<Vec<String>>()
                    .join(";;;"),
            ),
            other => other,
        })
    }
}

impl ComponentComposable for PrintInputsNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:1940 test_loop_with_stream` — 环路的**数组循环**版本，
/// 循环体就是 `:1888` 那张「消费者比生产者快」的键控流图，只是多了个
/// `print` 收束节点。
///
/// ```text
/// start -> loop -> end              loop body:
///                                     A -batch-> B --------------+
///                                     |                          +-- D -> print
///                                     +--stream--> C -----------+
/// ```
///
/// 每一轮的 `D.result_collect`（`C.result + B.result`）经 [`PrintInputsNode`]
/// 摊成 `"final_result:<n>"`，被 `output_schema={"prints": "${print}"}` 逐轮
/// 累积；两轮输入 `{"a": 1, "b": 2}` 与 `{"a": 3, "b": 1}` 分别得 9 与 12，
/// 断言 `["final_result:9", "final_result:12"]`（Python `:1985`）。
///
/// 循环体的能力仍**全部由拓扑推导**（用例未给 `comp_ability`）：`A`/`B` =
/// `[STREAM, INVOKE]`、`C` = `[TRANSFORM]`、`D` = `[COLLECT]`，与上一例同一套
/// 规则，只是这次跑在 `LoopGroup` 自己的 spec 上。
#[tokio::test]
async fn loop_with_stream_collects_per_round_prints() {
    let mut group = LoopGroup::new();
    group
        .add_workflow_comp(
            "A",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${loop.item.a}", "b": "${loop.item.b}"})),
                ..Default::default()
            },
        )
        .expect("add A");
    group
        .add_workflow_comp(
            "B",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${A.result}", "b": "${A.result}"})),
                ..Default::default()
            },
        )
        .expect("add B");
    group
        .add_workflow_comp(
            "C",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({
                    "a": "${A.a}", "op": "${A.op}", "b": "${A.b}", "result": "${A.result}",
                })),
                ..Default::default()
            },
        )
        .expect("add C");
    group
        .add_workflow_comp(
            "D",
            &ComputeComponent2,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({
                    "data1": {
                        "a": "${C.a}", "op": "${C.op}",
                        "b": "${C.b}", "result": "${C.result}",
                    },
                    "data": {
                        "a": "${B.a}", "op": "${B.op}",
                        "b": "${B.b}", "result": "${B.result}",
                    },
                })),
                ..Default::default()
            },
        )
        .expect("add D");
    group
        .add_workflow_comp(
            "print",
            &PrintInputsNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"data": {"final_result": "${D.result_collect}"}})),
                ..Default::default()
            },
        )
        .expect("add print");

    group.start_nodes(["A"]).expect("start A");
    group
        .add_connection(EdgeSource::Single("A".to_string()), "B")
        .expect("A->B");
    group
        .add_stream_connection("A", "C")
        .expect("A->C (stream)");
    group
        .add_stream_connection("B", "D")
        .expect("B->D (stream)");
    group
        .add_stream_connection("C", "D")
        .expect("C->D (stream)");
    group
        .add_connection(EdgeSource::Single("D".to_string()), "print")
        .expect("D->print");
    group.end_nodes(["print"]).expect("end print");

    let loop_comp =
        LoopComponent::new(Arc::new(group), json!({"prints": "${print}"})).expect("loop component");

    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &Start,
        Some(json!({"datas": "${inputs}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "loop",
        &loop_comp,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({
                "loop_type": "array",
                "loop_array": {"item": "${start.datas}"},
            })),
            ..Default::default()
        },
    )
    .expect("add loop");
    flow.set_end_comp(
        "end",
        &End::new(Some(json!({}))).expect("End({})"),
        Some(json!({"end_out": "${loop.prints}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "loop")
        .expect("start->loop");
    flow.add_connection(EdgeSource::Single("loop".to_string()), "end")
        .expect("loop->end");

    let out = flow
        .invoke(
            json!({"inputs": [{"a": 1, "b": 2}, {"a": 3, "b": 1}]}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("loop completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"output": {"end_out": ["final_result:9", "final_result:12"]}})
    );
}

/// `test_workflow.py:1556`（`test_sub_flow_stream_output` 内联的 `CustomComponent`）
/// —— 同时具备 `invoke`（`{"result": a + b}`，`a` 缺席按 0）与 `stream`
/// （逐帧出 `a`/`op`/`b`/`result`，帧间 0.1 s）。
///
/// Python 的 `_FRAME_DELAY` 在这里是硬编码的 0.1 s——它是 End 混合模式
/// 渲染会合点的**配速**（同 C77 的 `SlowNode`），不是竞态屏障。
#[derive(Clone)]
struct SubFlowStreamComponent;

#[async_trait::async_trait]
impl ComponentExecutable for SubFlowStreamComponent {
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
        let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
        let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
        let frames: Vec<(u64, Value)> = vec![
            (100, json!({"a": a})),
            (100, json!({"op": "+"})),
            (100, json!({"b": b})),
            (0, json!({"result": a + b})),
        ];
        let stream = async_stream::stream! {
            for (delay, frame) in frames {
                if delay > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
                yield Ok(frame);
            }
        };
        Ok(Box::pin(stream))
    }
}

impl ComponentComposable for SubFlowStreamComponent {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:1555 test_sub_flow_stream_output` — 流式子工作流的输出
/// 被外层**批量** End 收走：外层 End 只有 `stream_inputs_schema`、没有
/// `response_mode`，于是按 `workflow.py:258-263` 拿到 `[INVOKE, COLLECT]`，
/// `collect` 把 `${sub_flow.response}` 的每一帧收集成
/// `{"output": [{path: frame}, …]}`。
///
/// ```text
/// sub_start --> +--> custom_comp  - -stream- - +
///               |                              +--> sub_end (模板, mix)
///               +--> custom_comp1 -batch-------+
///
/// start -> sub_flow -stream-> end (INVOKE+COLLECT)
/// ```
///
/// 内层 End 的模板 `输出:{{a}}{{op}}{{b}}={{result}};输出1:{{result1}}` 逐段
/// 成帧：字面量 `输出:`、`{{a}}`=1、`{{op}}`=+、`{{b}}`=2、`=`、`{{result}}`=3、
/// 字面量 `;输出1:`、`{{result1}}`=3（批量叶来自 `custom_comp1.result`）。外层
/// `collect` 把这些帧按 `result` 叶子各包一层，得到 8 元素列表 —— 与 Python
/// `:1631-1634` 的断言逐项同形。
#[tokio::test]
async fn sub_flow_stream_output_is_collected_by_the_outer_batch_end() {
    // ---- inner flow: template End in mix mode (batch leaf + stream leaves).
    let mut sub_flow = Workflow::new(WorkflowCard::default());
    sub_flow
        .set_start_comp(
            "sub_start",
            &Start,
            Some(json!({"a": "${user_inputs.a}", "b": "${user_inputs.b}"})),
            None,
            None,
        )
        .expect("sub start");
    sub_flow
        .add_workflow_comp(
            "custom_comp",
            &SubFlowStreamComponent,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${sub_start.a}", "b": "${sub_start.b}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("sub add custom_comp");
    sub_flow
        .add_workflow_comp(
            "custom_comp1",
            &SubFlowStreamComponent,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${sub_start.a}", "b": "${sub_start.b}"})),
                ..Default::default()
            },
        )
        .expect("sub add custom_comp1");
    sub_flow
        .set_end_comp(
            "sub_end",
            &End::new(Some(json!({
                "responseTemplate": "输出:{{a}}{{op}}{{b}}={{result}};输出1:{{result1}}",
            })))
            .expect("End(template)"),
            Some(json!({"result1": "${custom_comp1.result}"})),
            None,
            Some(json!({
                "op": "${custom_comp.op}",
                "a": "${custom_comp.a}",
                "b": "${custom_comp.b}",
                "result": "${custom_comp.result}",
            })),
            None,
            Some("streaming"),
            None,
        )
        .expect("sub end");
    sub_flow
        .add_connection(EdgeSource::Single("sub_start".to_string()), "custom_comp")
        .expect("sub_start->custom_comp");
    sub_flow
        .add_connection(EdgeSource::Single("sub_start".to_string()), "custom_comp1")
        .expect("sub_start->custom_comp1");
    sub_flow
        .add_stream_connection("custom_comp", "sub_end")
        .expect("custom_comp->sub_end (stream)");
    sub_flow
        .add_connection(EdgeSource::Single("custom_comp1".to_string()), "sub_end")
        .expect("custom_comp1->sub_end");

    // ---- outer workflow: batch End that COLLECTs the sub-flow's stream.
    let mut flow = Workflow::new(WorkflowCard::default());
    flow.set_start_comp(
        "start",
        &Start,
        Some(json!({"data": "${inputs}"})),
        None,
        None,
    )
    .expect("set start");
    flow.add_workflow_comp(
        "sub_flow",
        &SubWorkflowComponent::new(sub_flow, false),
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"user_inputs": "${start.data}"})),
            ..Default::default()
        },
    )
    .expect("add sub_flow");
    flow.set_end_comp(
        "end",
        &End::default(),
        None,
        None,
        Some(json!({"result": "${sub_flow.response}"})),
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "sub_flow")
        .expect("start->sub_flow");
    flow.add_stream_connection("sub_flow", "end")
        .expect("sub_flow->end (stream)");

    let out = flow
        .invoke(
            json!({"inputs": {"a": 1, "b": 2}}),
            create_workflow_session(),
            None,
        )
        .await
        .expect("workflow completes");
    assert_eq!(out.state, WorkflowExecutionState::Completed);
    assert_eq!(
        out.result,
        json!({"output": [
            {"result": "输出:"},
            {"result": 1},
            {"result": "+"},
            {"result": 2},
            {"result": "="},
            {"result": 3},
            {"result": ";输出1:"},
            {"result": 3},
        ]})
    );
}

// ---------------------------------------------------------------------------
// C83: `execute_single_component` 的交互中断 / 恢复（test_workflow.py:1468）
// ---------------------------------------------------------------------------

/// `test_workflow.py:1468`'s `CustomQuesNode`: one `session.interact` ("please
/// input:"), then the answer echoed back next to the resolved inputs.
#[derive(Clone)]
struct CustomQuesNode;

#[async_trait::async_trait]
impl ComponentExecutable for CustomQuesNode {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let result = session
            .interact(json!("please input:"))
            .map_err(|error| BaseError::from(&error))?;
        Ok(json!({"result": result, "inputs": inputs}))
    }
}

impl ComponentComposable for CustomQuesNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `test_workflow.py:1468 test_executor_single_interupt_component`, 1:1 — the
/// single-component helper over a component that calls `interact`:
///
/// 1. the first `execute_single_component` has nothing queued, so `interact`
///    raises `GraphInterrupt` and the helper returns its first interrupt value
///    (`e.value[0].value`) — `{type, index, payload:{id, value}}` carrying the
///    `"please input:"` descriptor;
/// 2. the second call hands in `InteractiveInput({"a": "shanghai"})` — a *raw*
///    input — which `pre_workflow_execute` routes onto the workflow partition;
///    `interact` consumes it, so `invoke` returns `{result: {a: "shanghai"},
///    inputs: …}` and the helper returns that node output.
///
/// The `inputs` half is the fidelity crux: Python's `post_workflow_execute`
/// sees the `GraphInterrupt` as `exception` and therefore *saves* the workflow
/// checkpoint (`inmemory.py:83-89`), so the user inputs committed by the first
/// call survive into the second; `recover` restores them and `inputs_schema`
/// resolves `${a}`/`${b}` from them.
#[tokio::test]
async fn executor_single_interrupt_component_suspends_then_resumes_with_raw_input() {
    let session_id = "123";
    let inputs = json!({"a": "测试输入", "b": "测试输入2"});
    let inputs_schema = Some(json!({"a": "${a}", "b": "${b}"}));

    // 1. First call: nothing queued -> interrupt.
    let result = execute_single_component(
        "test_component",
        create_workflow_session_with_id(session_id),
        &CustomQuesNode,
        inputs.clone(),
        inputs_schema.clone(),
        None,
        None,
    )
    .await
    .expect("first call");
    assert!(!result["payload"].is_null(), "payload属性为空");
    let value = &result["payload"]["value"];
    assert!(!value.is_null(), "value属性为空");
    assert!(
        value.as_str().unwrap_or_default().contains("please input"),
        "未找到'please input'，实际value：{value}"
    );

    // 2. Resume with a raw `InteractiveInput({"a": "shanghai"})`.
    let interactive =
        crate::session::interaction::InteractiveInput::from_raw(json!({"a": "shanghai"}))
            .expect("raw input");
    let result = execute_single_component(
        "test_component",
        create_workflow_session_with_id(session_id),
        &CustomQuesNode,
        interactive.to_value(),
        inputs_schema,
        None,
        None,
    )
    .await
    .expect("resume call");

    assert!(!result["result"].is_null());
    assert!(!result["inputs"].is_null());
    assert_eq!(result["result"], json!({"a": "shanghai"}));
    assert_eq!(result["inputs"], json!({"a": "测试输入", "b": "测试输入2"}));
}

// ---------------------------------------------------------------------------
// C84: 两个交互流节点逐个恢复（test_workflow.py:1847）
// ---------------------------------------------------------------------------

/// `test_workflow.py:1835`'s `TransformNode` / `:1841`'s `TransformNode2`: a
/// node whose only ability is `stream` — one `session.interact`, and the answer
/// re-emitted as the frame payload `{question: <answer>}`. The two nodes differ
/// only in the prompt, so the port parameterises it.
#[derive(Clone)]
struct TransformNode {
    prompt: &'static str,
}

#[async_trait::async_trait]
impl ComponentExecutable for TransformNode {
    async fn stream(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let result = session
            .interact(json!(self.prompt))
            .map_err(|error| BaseError::from(&error))?;
        Ok(Box::pin(futures::stream::iter(std::iter::once(Ok(
            json!({"question": result}),
        )))))
    }
}

impl ComponentComposable for TransformNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `workflow.stream(...)` with `stream_modes=[OUTPUT]`, collecting every chunk
/// the caller would see (`async for chunk in workflow.stream(...)`).
async fn stream_all_chunks(
    wf: &mut Workflow,
    inputs: Value,
    session: Arc<dyn BaseSession>,
) -> Vec<OutputSchema> {
    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    wf.stream(
        inputs,
        session,
        None,
        Some(vec![StreamMode::Output]),
        move |chunk| sink.lock().unwrap().push(chunk),
    )
    .await
    .expect("workflow stream");
    let collected = chunks.lock().unwrap().clone();
    collected
}

/// `test_workflow.py:1847 test_two_iterative_node_and_recover_each`, 1:1 —
/// `start` fans out to two **stream-only** interactive nodes (`quest1` asks
/// "输入1", `quest2` asks "输入2") whose frames both land on a streaming `End`
/// rendering `####result1={{result1}}, result2={{result2}}####`.
///
/// Three `stream` runs on the same session: (1) nothing queued → `quest1`
/// interrupts; (2) `quest1` answered → `quest2` interrupts; (3) `quest2`
/// answered → the run completes.
///
/// The third run's chunks are the fidelity crux: only `quest2` re-runs (the
/// pending-node retry of the restored checkpoint), so `result1` has **no**
/// frames — the `{{result1}}` slot contributes zero frames and only the
/// template's literal segments survive around it, while `{{result2}}` renders
/// `quest2`'s dict payload:
/// `"####result1="`, `", result2="`, `{"question": "bb"}`, `"####"`.
#[tokio::test]
async fn two_iterative_nodes_recover_each_and_the_end_streams_the_rendered_template() {
    let mut wf = Workflow::new(WorkflowCard {
        id: "test".to_string(),
        ..Default::default()
    });
    wf.set_start_comp("start", &Start, None, None, None)
        .expect("set start");
    wf.add_workflow_comp(
        "quest1",
        &TransformNode { prompt: "输入1" },
        AddWorkflowCompArgs::default(),
    )
    .expect("add quest1");
    wf.add_workflow_comp(
        "quest2",
        &TransformNode { prompt: "输入2" },
        AddWorkflowCompArgs::default(),
    )
    .expect("add quest2");
    let end = End::new(Some(
        json!({"responseTemplate": "####result1={{result1}}, result2={{result2}}####"}),
    ))
    .expect("end comp");
    wf.set_end_comp(
        "end",
        &end,
        None,
        None,
        Some(json!({"result1": "${quest1}", "result2": "${quest2}"})),
        None,
        Some("streaming"),
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("start".to_string()), "quest1")
        .expect("start->quest1");
    wf.add_connection(EdgeSource::Single("start".to_string()), "quest2")
        .expect("start->quest2");
    wf.add_stream_connection("quest1", "end")
        .expect("quest1->end");
    wf.add_stream_connection("quest2", "end")
        .expect("quest2->end");

    let timeout =
        || create_workflow_session_with_envs("1", &[(WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY, json!(10))]);

    // 1. Nothing queued: the first interactive node suspends.
    stream_all_chunks(&mut wf, json!({}), timeout()).await;

    // 2. Answer `quest1` — `quest2` then suspends.
    let mut inputs = InteractiveInput::new();
    inputs.update("quest1", json!("aa")).expect("update quest1");
    stream_all_chunks(&mut wf, inputs.to_value(), timeout()).await;

    // 3. Answer `quest2` — the run completes.
    let mut inputs = InteractiveInput::new();
    inputs.update("quest2", json!("bb")).expect("update quest2");
    let chunks = stream_all_chunks(&mut wf, inputs.to_value(), timeout()).await;

    assert_eq!(
        chunks,
        vec![
            OutputSchema::new("end node stream", 0, json!({"response": "####result1="})),
            OutputSchema::new("end node stream", 1, json!({"response": ", result2="})),
            OutputSchema::new(
                "end node stream",
                2,
                json!({"response": {"question": "bb"}})
            ),
            OutputSchema::new("end node stream", 3, json!({"response": "####"})),
        ]
    );
}
