//! Migrated from Java `agent-core-contract/.../rail/RailContractTest.java`.
//!
//! Rust differences:
//! - `AgentCallbackContext::fire` takes an explicit firer argument; the context
//!   does not dispatch through an `agent` field.
//! - `lifecycle` takes the body as an async future and cannot hand `&mut ctx` to
//!   that future while it is already borrowed. The body-result/event contract is
//!   tested; the "inner step overwrites inputs then restore" part is enforced by
//!   the Rust implementation's saved-input restoration.
//! - `RailExecutor::execute` is async and returns `Result<RailOutcome<T>, RailError>`
//!   rather than `Optional<T>`/exceptions.
//! - `SteeringQueue` is not re-exported by `agents::rail`, so the Java
//!   `steeringQueueBindPushDrainAndClear` case cannot be written against the
//!   public facade; the trait + context binding are covered by core unit tests.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, RailError, RailExecutor,
    RailOutcome,
};

struct RecordingFirer {
    events: Mutex<Vec<AgentCallbackEvent>>,
    attempts: Mutex<Vec<u32>>,
    after_inputs: Mutex<Vec<serde_json::Value>>,
    force_finish_on: Option<AgentCallbackEvent>,
    retry_budget: Mutex<usize>,
}

impl RecordingFirer {
    fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            attempts: Mutex::new(Vec::new()),
            after_inputs: Mutex::new(Vec::new()),
            force_finish_on: None,
            retry_budget: Mutex::new(0),
        }
    }

    fn with_force_finish(mut self, event: AgentCallbackEvent) -> Self {
        self.force_finish_on = Some(event);
        self
    }

    fn with_retries(self, retries: usize) -> Self {
        *self.retry_budget.lock().unwrap() = retries;
        self
    }

    fn events(&self) -> Vec<AgentCallbackEvent> {
        self.events.lock().unwrap().clone()
    }

    fn attempts(&self) -> Vec<u32> {
        self.attempts.lock().unwrap().clone()
    }
}

impl AgentCallbackFirer for RecordingFirer {
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        let force_on = self.force_finish_on;
        Box::pin(async move {
            self.events.lock().unwrap().push(event);
            self.attempts.lock().unwrap().push(ctx.retry_attempt);
            if event == AgentCallbackEvent::AfterInvoke {
                self.after_inputs.lock().unwrap().push(ctx.inputs.clone());
            }
            if force_on == Some(event) {
                ctx.request_force_finish(serde_json::json!({"forced": true}));
            }
            if event == AgentCallbackEvent::OnModelException {
                let mut budget = self.retry_budget.lock().unwrap();
                if *budget > 0 {
                    *budget -= 1;
                    drop(budget);
                    ctx.request_retry(0.0);
                }
            }
        })
    }
}

#[test]
fn retry_request_clamps_negative_delay_and_consume_clears() {
    let mut ctx = AgentCallbackContext::new();

    ctx.request_retry(-2.5);
    let negative = ctx.consume_retry_request().expect("retry request set");
    assert_eq!(negative.delay_seconds, 0.0);
    assert!(ctx.consume_retry_request().is_none());

    ctx.request_retry(0.25);
    let positive = ctx.consume_retry_request().expect("retry request set");
    assert_eq!(positive.delay_seconds, 0.25);
    assert!(ctx.retry_request.is_none());
}

#[test]
fn force_finish_request_preserves_payload_and_consumes_once() {
    let mut ctx = AgentCallbackContext::new();
    assert!(!ctx.has_force_finish_request());

    ctx.request_force_finish(serde_json::json!({"answer": "done"}));
    assert!(ctx.has_force_finish_request());

    let request = ctx.consume_force_finish().expect("force finish set");
    assert_eq!(request.result["answer"], "done");
    assert!(!ctx.has_force_finish_request());
    assert!(ctx.consume_force_finish().is_none());
}

#[tokio::test]
async fn lifecycle_fires_before_and_after_and_keeps_inputs() {
    let firer = RecordingFirer::new();
    let original = serde_json::json!({"tool_name": "search"});
    let mut ctx = AgentCallbackContext::new();
    ctx.inputs = original.clone();

    let ran = AtomicUsize::new(0);
    let result = ctx
        .lifecycle(
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke,
            Some(&firer),
            async {
                ran.fetch_add(1, Ordering::SeqCst);
                42
            },
        )
        .await;

    assert_eq!(result, 42);
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke
        ]
    );
    assert_eq!(firer.after_inputs.lock().unwrap().as_slice(), &[original.clone()]);
    assert_eq!(ctx.inputs, original);
}

#[tokio::test]
async fn lifecycle_fires_after_and_keeps_inputs_when_body_returns_error_value() {
    let firer = RecordingFirer::new();
    let original = serde_json::json!({"tool_name": "search"});
    let mut ctx = AgentCallbackContext::new();
    ctx.inputs = original.clone();

    let result: Result<(), &str> = ctx
        .lifecycle(
            AgentCallbackEvent::BeforeToolCall,
            AgentCallbackEvent::AfterToolCall,
            Some(&firer),
            async { Err("boom") },
        )
        .await;

    assert_eq!(result, Err("boom"));
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeToolCall,
            AgentCallbackEvent::AfterToolCall
        ]
    );
    assert_eq!(ctx.inputs, original);
}

#[tokio::test]
async fn fire_sets_event_and_delegates_or_ignores_non_firer() {
    let firer = RecordingFirer::new();
    let mut ctx = AgentCallbackContext::new();
    ctx.fire(AgentCallbackEvent::BeforeModelCall, Some(&firer))
        .await;
    assert_eq!(ctx.event, Some(AgentCallbackEvent::BeforeModelCall));
    assert_eq!(firer.events(), vec![AgentCallbackEvent::BeforeModelCall]);

    let mut no_firer = AgentCallbackContext::new();
    no_firer
        .fire(AgentCallbackEvent::AfterToolCall, None)
        .await;
    assert_eq!(no_firer.event, Some(AgentCallbackEvent::AfterToolCall));
}

#[tokio::test]
async fn rail_executor_runs_body_and_fires_before_after() {
    let firer = RecordingFirer::new();
    let mut ctx = AgentCallbackContext::new();
    let body_runs = AtomicUsize::new(0);

    let result = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeInvoke),
        Some(AgentCallbackEvent::AfterInvoke),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_| async {
            body_runs.fetch_add(1, Ordering::SeqCst);
            Ok::<_, RailError>("ok")
        },
    )
    .await
    .expect("executor ok");

    match result {
        RailOutcome::Ok(value) => assert_eq!(value, "ok"),
        RailOutcome::Skipped => panic!("body should have run"),
    }
    assert_eq!(body_runs.load(Ordering::SeqCst), 1);
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke
        ]
    );
    assert!(ctx.exception.is_none());
}

#[tokio::test]
async fn rail_executor_force_finish_skips_body() {
    let firer = RecordingFirer::new().with_force_finish(AgentCallbackEvent::BeforeInvoke);
    let mut ctx = AgentCallbackContext::new();
    let body_runs = AtomicUsize::new(0);

    let result = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeInvoke),
        Some(AgentCallbackEvent::AfterInvoke),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_| async {
            body_runs.fetch_add(1, Ordering::SeqCst);
            Ok::<_, RailError>("should-not-run")
        },
    )
    .await
    .expect("executor ok");

    assert!(matches!(result, RailOutcome::Skipped));
    assert_eq!(body_runs.load(Ordering::SeqCst), 0);
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke
        ]
    );
    assert!(ctx.has_force_finish_request());
}

#[tokio::test]
async fn rail_executor_retries_when_on_exception_requests_retry() {
    let firer = RecordingFirer::new().with_retries(1);
    let mut ctx = AgentCallbackContext::new();
    let body_runs = AtomicUsize::new(0);

    let result = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeModelCall),
        Some(AgentCallbackEvent::AfterModelCall),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_| async {
            if body_runs.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(RailError::new("first attempt fails"))
            } else {
                Ok("second")
            }
        },
    )
    .await
    .expect("second attempt succeeds");

    match result {
        RailOutcome::Ok(value) => assert_eq!(value, "second"),
        RailOutcome::Skipped => panic!("expected Ok"),
    }
    assert_eq!(body_runs.load(Ordering::SeqCst), 2);
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeModelCall,
            AgentCallbackEvent::OnModelException,
            AgentCallbackEvent::AfterModelCall,
            AgentCallbackEvent::BeforeModelCall,
            AgentCallbackEvent::AfterModelCall,
        ]
    );
    assert_eq!(firer.attempts(), vec![0, 0, 0, 1, 1]);
    assert_eq!(ctx.retry_attempt, 1);
}

#[tokio::test]
async fn rail_executor_propagates_error_when_no_retry() {
    let firer = RecordingFirer::new();
    let mut ctx = AgentCallbackContext::new();

    let result = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeModelCall),
        Some(AgentCallbackEvent::AfterModelCall),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_| async { Err::<&str, _>(RailError::new("failed")) },
    )
    .await;

    let err = result.expect_err("error must propagate");
    assert_eq!(err.message(), "failed");
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeModelCall,
            AgentCallbackEvent::OnModelException,
            AgentCallbackEvent::AfterModelCall,
        ]
    );
}

#[tokio::test]
async fn rail_executor_preserves_invoke_error_before_firing_after() {
    let firer = RecordingFirer::new();
    let mut ctx = AgentCallbackContext::new();

    let result = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeInvoke),
        Some(AgentCallbackEvent::AfterInvoke),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_| async { Err::<(), _>(RailError::new("invoke failed")) },
    )
    .await;

    assert_eq!(result.err().expect("error").message(), "invoke failed");
    assert_eq!(
        firer.events(),
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::OnModelException,
            AgentCallbackEvent::AfterInvoke,
        ]
    );
}
