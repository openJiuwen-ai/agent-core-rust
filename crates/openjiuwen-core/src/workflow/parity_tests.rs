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
//! Everything the cases need — the `mock_nodes.py` component fixtures and the
//! session carrier — comes from `super::test_fixtures`. Only the tests
//! themselves and their case-specific wiring live here.
//!
//! Splitting rule for new work: a test that cites a Python case goes here; a
//! test that asserts on the facade's own API stays in `workflow.rs`.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::graph::graph::EdgeSource;
use crate::graph::io::ComponentAbility;
use crate::graph::pregel::router::SessionFnSelector;
use crate::session::internal::BaseSession;
use crate::session::stream::{OutputSchema, StreamMode};
use crate::workflow::base::{WorkflowCard, WorkflowExecutionState};
use crate::workflow::components::flow::{BranchCondition, BranchRouter, End, Start};
use crate::workflow::components::SubWorkflowComponent;
use crate::workflow::engine::AddWorkflowCompArgs;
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
