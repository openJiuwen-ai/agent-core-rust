//! Migrated from Java
//! `agent-core-contract/.../scenario/WorkflowExecutionFunctionalTest.java`.
//!
//! Ported cases:
//! - conditional branch routing (callback nodes + `BranchComponent`);
//! - node exception propagation.
//!
//! Not ported: `workflowLoopShouldIterateByNumberConditionAndCollectResults` —
//! Rust `LoopGroup` / `AdvancedLoopComponent` are crate-internal and not
//! re-exported by the public `workflow` facade.

use std::sync::Arc;

use async_trait::async_trait;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::graph::EdgeSource;
use openjiuwen_core::session::create_workflow_session;
use openjiuwen_core::workflow::{
    AddWorkflowCompArgs, BranchComponent, BranchCondition, CallbackComponent, Start, Workflow,
    WorkflowCard, WorkflowExecutionState, WorkflowNodeBody,
};
use serde_json::{json, Value};

struct IdentityBody;

#[async_trait]
impl WorkflowNodeBody for IdentityBody {
    async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
        Ok(inputs)
    }
}

struct AddTenBody;

#[async_trait]
impl WorkflowNodeBody for AddTenBody {
    async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
        let source = inputs
            .get("source")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        Ok(json!({"result": source + 10}))
    }
}

struct FailingBody;

#[async_trait]
impl WorkflowNodeBody for FailingBody {
    async fn run(&self, _inputs: Value) -> Result<Value, BaseError> {
        Err(build_error(StatusCode::WorkflowExecutionError, "node boom"))
    }
}

#[tokio::test]
async fn workflow_branch_should_route_by_condition_and_return_expected_result() {
    let mut card = WorkflowCard::default();
    card.id = "p0-wf-branch".to_string();
    card.name = "branch-workflow".to_string();
    let mut flow = Workflow::new(card);
    flow.set_start_comp("start", &Start, None, None, None)
        .expect("set start");
    let identity = CallbackComponent::new(Arc::new(IdentityBody));
    flow.set_end_comp(
        "end",
        &identity,
        Some(json!({"a": "${a.result}", "b": "${b.result}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");

    let branch = BranchComponent::new();
    branch
        .add_branch(
            BranchCondition::Expression("${a} <= 10".to_string()),
            vec!["b"],
            Some("1"),
        )
        .expect("add branch 1");
    branch
        .add_branch(
            BranchCondition::Expression("${a} > 10".to_string()),
            vec!["a"],
            Some("2"),
        )
        .expect("add branch 2");
    flow.add_workflow_comp("sw", &branch, AddWorkflowCompArgs::default())
        .expect("add branch comp");

    let node_a = CallbackComponent::new(Arc::new(IdentityBody));
    let node_b = CallbackComponent::new(Arc::new(AddTenBody));
    flow.add_workflow_comp(
        "a",
        &node_a,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"result": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    flow.add_workflow_comp(
        "b",
        &node_b,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"source": "${a}"})),
            ..Default::default()
        },
    )
    .expect("add b");
    flow.add_connection(EdgeSource::Single("start".to_string()), "sw")
        .expect("start->sw");
    flow.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a->end");
    flow.add_connection(EdgeSource::Single("b".to_string()), "end")
        .expect("b->end");

    let small = flow
        .invoke(json!({"a": 2}), create_workflow_session(Some("p0-wf-branch-small")), None)
        .await
        .expect("small invoke");
    assert_eq!(small.state, WorkflowExecutionState::Completed);
    assert_eq!(small.result["b"], 12, "result={}", small.result);

    let big = flow
        .invoke(json!({"a": 15}), create_workflow_session(Some("p0-wf-branch-big")), None)
        .await
        .expect("big invoke");
    assert_eq!(big.state, WorkflowExecutionState::Completed);
    assert_eq!(big.result["a"], 15, "result={}", big.result);
}

#[tokio::test]
async fn workflow_node_exception_should_propagate_to_caller() {
    let mut card = WorkflowCard::default();
    card.id = "p0-wf-failure".to_string();
    card.name = "failure-workflow".to_string();
    let mut flow = Workflow::new(card);
    flow.set_start_comp(
        "start",
        &Start,
        Some(json!({"value": "${value}"})),
        None,
        None,
    )
    .expect("set start");
    let boom = CallbackComponent::new(Arc::new(FailingBody));
    flow.add_workflow_comp(
        "boom",
        &boom,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"value": "${start.value}"})),
            ..Default::default()
        },
    )
    .expect("add boom");
    let identity = CallbackComponent::new(Arc::new(IdentityBody));
    flow.set_end_comp(
        "end",
        &identity,
        Some(json!({"value": "${boom.value}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    flow.add_connection(EdgeSource::Single("start".to_string()), "boom")
        .expect("start->boom");
    flow.add_connection(EdgeSource::Single("boom".to_string()), "end")
        .expect("boom->end");

    let error = flow
        .invoke(
            json!({"value": "x"}),
            create_workflow_session(Some("p0-wf-failure-session")),
            None,
        )
        .await
        .expect_err("node failure must propagate");
    assert!(
        error.message().contains("node boom") || format!("{error:?}").contains("node boom"),
        "unexpected error: {error:?}"
    );
}
