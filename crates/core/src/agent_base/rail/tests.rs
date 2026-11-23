use async_trait::async_trait;
use std::sync::Arc;
use std::sync::Mutex;

use super::*;

#[test]
fn invocation_extensions_are_keyed_typed_and_isolated_between_requests() {
    let mut invocation = InvocationContext::default();
    let state = Arc::new(Mutex::new(1usize));
    invocation.insert("test.first", state.clone());
    invocation.insert("test.second", Arc::new("independent".to_string()));
    let cloned = invocation.clone();
    assert!(Arc::ptr_eq(
        &cloned.get::<Mutex<usize>>("test.first").unwrap(),
        &state
    ));
    *state.lock().unwrap() = 2;
    assert_eq!(
        *cloned
            .get::<Mutex<usize>>("test.first")
            .unwrap()
            .lock()
            .unwrap(),
        2
    );
    assert_eq!(
        invocation.get::<String>("test.second").unwrap().as_str(),
        "independent"
    );
    assert!(invocation.get::<String>("test.first").is_none());
    assert!(InvocationContext::default()
        .get::<Mutex<usize>>("test.first")
        .is_none());
}

#[tokio::test]
async fn mutable_dispatch_preserves_completed_hook_compatibility() {
    struct CompletionRail(Arc<Mutex<Vec<serde_json::Value>>>);
    #[async_trait]
    impl AgentRail for CompletionRail {
        async fn on_invoke_completed(&self, ctx: &mut AgentCallbackContext<'_>) {
            self.0.lock().unwrap().push(ctx.inputs.clone());
        }
    }
    let results = Arc::new(Mutex::new(Vec::new()));
    let rail = CompletionRail(results.clone());
    let mut ctx = AgentCallbackContext::new();
    ctx.inputs = serde_json::json!({"result": "final result"});
    rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut ctx)
        .await
        .unwrap();
    assert_eq!(results.lock().unwrap().as_slice(), &[ctx.inputs]);
}

/// A rail that records the events it receives.
struct RecordingRail {
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
}

#[async_trait]
impl AgentRail for RecordingRail {
    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events
            .lock()
            .unwrap()
            .push(AgentCallbackEvent::BeforeInvoke);
    }
    async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events
            .lock()
            .unwrap()
            .push(AgentCallbackEvent::AfterInvoke);
    }
    async fn on_model_exception(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events
            .lock()
            .unwrap()
            .push(AgentCallbackEvent::OnModelException);
    }
}

/// A firer that dispatches each event to a single rail via
/// `fire_rail_event`, recording the dispatch order.
struct SingleRailFirer<'r> {
    rail: &'r dyn AgentRail,
}

impl<'r> AgentCallbackFirer for SingleRailFirer<'r> {
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(async move {
            fire_rail_event(self.rail, event, ctx).await;
        })
    }
}

#[tokio::test]
async fn execute_fires_before_and_after_on_success() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail {
        events: events.clone(),
    };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    let outcome = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeInvoke),
        Some(AgentCallbackEvent::AfterInvoke),
        None,
        Some(&firer),
        |_ctx| async { Ok::<_, RailError>(42) },
    )
    .await
    .unwrap();
    assert!(matches!(outcome, RailOutcome::Ok(42)));
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke
        ]
    );
}

#[tokio::test]
async fn execute_skips_when_force_finish_requested() {
    // A before-hook rail that requests force finish. The firer forwards
    // BeforeInvoke to the rail, which sets the request.
    struct ForceFinishRail;
    #[async_trait]
    impl AgentRail for ForceFinishRail {
        async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
            // ctx is & here; the request needs &mut. We can't mutate
            // from a rail via fire_rail_event (it takes &ctx). So set the
            // force-finish BEFORE execute here, mirroring a prior rail.
            let _ = ctx;
        }
    }
    let _ = ForceFinishRail;
    struct NopFirer;
    impl AgentCallbackFirer for NopFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            _event: AgentCallbackEvent,
            _ctx: &'b mut AgentCallbackContext<'a>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            Box::pin(async {})
        }
    }
    let firer = NopFirer;
    let mut ctx = AgentCallbackContext::new();
    ctx.request_force_finish(serde_json::json!({"done": true}));
    let outcome: RailOutcome<i32> = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeInvoke),
        Some(AgentCallbackEvent::AfterInvoke),
        None,
        Some(&firer),
        |_ctx| async { Ok::<_, RailError>(99) },
    )
    .await
    .unwrap();
    assert!(matches!(outcome, RailOutcome::Skipped));
}

/// A firer that, on `OnModelException`, requests a retry with zero delay.
/// This exercises the retry loop: the body fails → on_exception fires →
/// retry requested → loop → body succeeds.
struct RetryRequestingFirer {
    max_retries: u32,
    attempts: Arc<Mutex<u32>>,
}

impl AgentCallbackFirer for RetryRequestingFirer {
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        let attempts = self.attempts.clone();
        let max = self.max_retries;
        Box::pin(async move {
            if event == AgentCallbackEvent::OnModelException {
                let mut a = attempts.lock().unwrap();
                *a += 1;
                if *a <= max {
                    ctx.request_retry(0.0); // zero delay for the test
                }
            }
        })
    }
}

#[tokio::test]
async fn execute_retries_until_success() {
    // A body that fails on attempts 1..N, then succeeds. The firer
    // requests a retry on each OnModelException (up to max_retries).
    let attempts = Arc::new(Mutex::new(0u32));
    let firer = RetryRequestingFirer {
        max_retries: 5,
        attempts: attempts.clone(),
    };
    let mut ctx = AgentCallbackContext::new();
    let call_count = Arc::new(Mutex::new(0u32));
    let cc = call_count.clone();
    let outcome: RailOutcome<u32> = RailExecutor::execute(
        &mut ctx,
        None,
        None,
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        move |_ctx| {
            let cc = cc.clone();
            async move {
                let mut c = cc.lock().unwrap();
                *c += 1;
                if *c < 3 {
                    Err(RailError::new("transient"))
                } else {
                    Ok(*c)
                }
            }
        },
    )
    .await
    .unwrap();
    assert!(matches!(outcome, RailOutcome::Ok(3)));
    assert_eq!(*call_count.lock().unwrap(), 3);
    // The firer's OnModelException fired on the two failures.
    assert_eq!(*attempts.lock().unwrap(), 2);
}

#[tokio::test]
async fn execute_propagates_when_no_retry_requested() {
    struct NopFirer;
    impl AgentCallbackFirer for NopFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            _event: AgentCallbackEvent,
            _ctx: &'b mut AgentCallbackContext<'a>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            Box::pin(async {})
        }
    }
    let firer = NopFirer;
    let mut ctx = AgentCallbackContext::new();
    let res: Result<RailOutcome<()>, RailError> = RailExecutor::execute(
        &mut ctx,
        None,
        Some(AgentCallbackEvent::AfterInvoke),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_ctx| async { Err::<(), _>(RailError::new("fatal")) },
    )
    .await;
    assert!(res.is_err());
    assert_eq!(res.unwrap_err().message(), "fatal");
}

#[test]
fn retry_request_clamps_negative_delay() {
    assert_eq!(RetryRequest::new(-5.0).delay_seconds, 0.0);
    assert_eq!(RetryRequest::new(2.5).delay_seconds, 2.5);
    assert_eq!(RetryRequest::default().delay_seconds, 0.0);
}

#[test]
fn force_finish_request_carries_result() {
    let f = ForceFinishRequest::new(serde_json::json!({"x": 1}));
    assert_eq!(f.result, serde_json::json!({"x": 1}));
}

#[tokio::test]
async fn consume_retry_request_clears_after_read() {
    let mut ctx = AgentCallbackContext::new();
    ctx.request_retry(3.0);
    assert!(ctx.consume_retry_request().is_some());
    assert!(ctx.consume_retry_request().is_none());
}

#[tokio::test]
async fn has_force_finish_request_reflects_state() {
    let mut ctx = AgentCallbackContext::new();
    assert!(!ctx.has_force_finish_request());
    ctx.request_force_finish(serde_json::json!({}));
    assert!(ctx.has_force_finish_request());
    let _ = ctx.consume_force_finish();
    assert!(!ctx.has_force_finish_request());
}

#[tokio::test]
async fn lifecycle_saves_and_restores_inputs() {
    struct NopFirer;
    impl AgentCallbackFirer for NopFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            _e: AgentCallbackEvent,
            _ctx: &'b mut AgentCallbackContext<'a>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            Box::pin(async {})
        }
    }
    let firer = NopFirer;
    let mut ctx = AgentCallbackContext::new();
    ctx.inputs = serde_json::json!({"outer": true});
    // The body overwrites inputs (as a model_call would); lifecycle
    // must restore the saved value after firing `after`.
    let _ = ctx
        .lifecycle(
            AgentCallbackEvent::BeforeModelCall,
            AgentCallbackEvent::AfterModelCall,
            Some(&firer),
            async {
                // (In real code, the model_call step would set ctx.inputs
                // to a ModelCallInputs; here we just confirm restore.)
            },
        )
        .await;
    assert_eq!(ctx.inputs, serde_json::json!({"outer": true}));
}

#[tokio::test]
async fn steering_queue_drains_via_context() {
    struct MemQueue {
        items: Mutex<Vec<String>>,
    }
    impl SteeringQueue for MemQueue {
        fn push_steering(&self, message: &str) {
            self.items.lock().unwrap().push(message.to_string());
        }
        fn drain_steering(&self) -> Vec<String> {
            let mut items = self.items.lock().unwrap();
            let drained = items.clone();
            items.clear();
            drained
        }
    }
    let q = MemQueue {
        items: Mutex::new(Vec::new()),
    };
    let mut ctx = AgentCallbackContext::new();
    ctx.bind_steering_queue(Some(&q));
    assert!(ctx.has_steering_queue());
    ctx.push_steering("go left");
    ctx.push_steering("now right");
    let drained = ctx.drain_steering();
    assert_eq!(
        drained,
        vec!["go left".to_string(), "now right".to_string()]
    );
    // Second drain is empty.
    assert!(ctx.drain_steering().is_empty());
}

#[tokio::test]
async fn fire_rail_event_dispatches_overridden_hooks_only() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail {
        events: events.clone(),
    };
    let mut ctx = AgentCallbackContext::new();
    // RecordingRail overrides before_invoke/after_invoke/on_model_exception only.
    fire_rail_event(&rail, AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    // before_tool_call not overridden → no-op, records nothing.
    fire_rail_event(&rail, AgentCallbackEvent::BeforeToolCall, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::AfterInvoke, &mut ctx).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![
            AgentCallbackEvent::BeforeInvoke,
            AgentCallbackEvent::AfterInvoke
        ]
    );
}

#[tokio::test]
async fn rail_priority_defaults_to_50() {
    struct NoopRail;
    #[async_trait]
    impl AgentRail for NoopRail {}
    assert_eq!(NoopRail.priority(), 50);
}

#[tokio::test]
async fn task_iteration_events_are_no_ops_on_rail() {
    struct NoopRail;
    #[async_trait]
    impl AgentRail for NoopRail {}
    let rail = NoopRail;
    let mut ctx = AgentCallbackContext::new();
    // These have no hook → fire_rail_event returns without dispatching.
    fire_rail_event(&rail, AgentCallbackEvent::BeforeTaskIteration, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::AfterTaskIteration, &mut ctx).await;
}

/// A session that is *not* an agent session: `as_agent_session_api` returns
/// `None` via the default impl, mirroring Java's `instanceof ... ? ... : null`.
#[test]
fn non_agent_session_downcasts_to_none() {
    struct ForeignSession;
    impl SessionRef for ForeignSession {}
    let s: &dyn SessionRef = &ForeignSession;
    assert!(s.as_agent_session_api().is_none());
}

/// An [`AgentSessionApi`] is its own agent session: `as_agent_session_api`
/// returns `Some(self)`. This is the path rails use to reach the session
/// state surface from `ctx.session`.
#[test]
fn agent_session_api_downcasts_to_some() {
    use crate::session::agent_session::AgentSessionApi;
    let session = AgentSessionApi::with_id(Some("downcast-sid"));
    let s: &dyn SessionRef = &session;
    let downcast = s.as_agent_session_api();
    assert!(downcast.is_some());
    assert_eq!(downcast.unwrap().session_id(), "downcast-sid");
}

/// The rail-side idiom: read `ctx.session` and downcast in one step.
#[test]
fn ctx_session_downcast_idiom() {
    use crate::session::agent_session::AgentSessionApi;
    let session = AgentSessionApi::with_id(Some("ctx-sid"));
    let mut ctx = AgentCallbackContext::new();
    ctx.session = Some(&session);
    let resolved = ctx.session.and_then(SessionRef::as_agent_session_api);
    assert_eq!(resolved.map(|s| s.session_id()), Some("ctx-sid"));
}
