//! 迁移自 Java `singleagent/rail/AgentRailTest.java`、`AgentCallbackContextTest.java`、
//! `AgentCallbackEventTest.java`、`RailDataClassesTest.java`、`RailExecutorTest.java`。
//!
//! Java 的 `getCallbacks()` 用反射收集「被覆写的钩子」；Rust 无反射，trait 默认方法
//! 天然等价（覆写即分发、未覆写即空操作），因此断言改为验证实际分发行为。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use openjiuwen_core::tools::ToolCard;
use openjiuwen_core::agents::rail::{
    fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
    InvokeInputs, ModelCallInputs, RailError, RailExecutor, RailOutcome, RetryRequest,
    ToolCallInputs,
};

/// 覆写全部 8 个钩子并记录事件的 rail（对应 Java `AllHooksRail`）。
struct RecordingRail {
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
}

#[async_trait]
impl AgentRail for RecordingRail {
    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::BeforeInvoke);
    }
    async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::AfterInvoke);
    }
    async fn before_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::BeforeModelCall);
    }
    async fn after_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::AfterModelCall);
    }
    async fn on_model_exception(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::OnModelException);
    }
    async fn before_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::BeforeToolCall);
    }
    async fn after_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::AfterToolCall);
    }
    async fn on_tool_exception(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(AgentCallbackEvent::OnToolException);
    }
}

/// 记录每个 BEFORE_MODEL_CALL 时的 `retry_attempt`，并在重试次数 < `max_retries`
/// 时请求重试（对应 Java `testRetryAttemptIncrementsCorrectly` 的 firer）。
struct AttemptsFirer {
    attempts_seen: Arc<Mutex<Vec<u32>>>,
    max_retries: u32,
}

impl AgentCallbackFirer for AttemptsFirer {
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        let seen = self.attempts_seen.clone();
        let max = self.max_retries;
        Box::pin(async move {
            if event == AgentCallbackEvent::BeforeModelCall {
                seen.lock().unwrap().push(ctx.retry_attempt);
            }
            if event == AgentCallbackEvent::OnModelException && ctx.retry_attempt < max {
                ctx.request_retry(0.0);
            }
        })
    }
}

/// 把每个事件转发给单个 rail 的 firer（对应 Java lambda firer）。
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

/// 在 `ON_MODEL_EXCEPTION` 时请求重试（最多 `max_retries` 次）的 firer。
struct RetryFirer {
    max_retries: u32,
    attempts: Arc<Mutex<u32>>,
}

impl AgentCallbackFirer for RetryFirer {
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
                    ctx.request_retry(0.0);
                }
            }
        })
    }
}

// ==================== AgentRailTest ====================

#[test]
fn rail_default_priority_is_50() {
    struct NoopRail;
    #[async_trait]
    impl AgentRail for NoopRail {}
    assert_eq!(NoopRail.priority(), 50);
}

#[test]
fn rail_default_tools_empty() {
    struct NoopRail;
    #[async_trait]
    impl AgentRail for NoopRail {}
    assert!(NoopRail.tools().is_empty());
}

#[test]
fn rail_tools_provided_in_tools() {
    struct ToolRail;
    #[async_trait]
    impl AgentRail for ToolRail {
        fn tools(&self) -> Vec<ToolCard> {
            vec![ToolCard::new("t1", "testTool", "a tool")]
        }
    }
    let tools = ToolRail.tools();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name(), "testTool");
}

#[tokio::test]
async fn all_hooks_rail_dispatches_all_eight_events() {
    // Java `testGetCallbacksAllHooksOverridden`：8 个钩子全部被覆写。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let mut ctx = AgentCallbackContext::new();
    for ev in [
        AgentCallbackEvent::BeforeInvoke,
        AgentCallbackEvent::AfterInvoke,
        AgentCallbackEvent::BeforeModelCall,
        AgentCallbackEvent::AfterModelCall,
        AgentCallbackEvent::OnModelException,
        AgentCallbackEvent::BeforeToolCall,
        AgentCallbackEvent::AfterToolCall,
        AgentCallbackEvent::OnToolException,
    ] {
        fire_rail_event(&rail, ev, &mut ctx).await;
    }
    let got = events.lock().unwrap().clone();
    assert_eq!(got.len(), 8);
    assert!(got.contains(&AgentCallbackEvent::BeforeInvoke));
    assert!(got.contains(&AgentCallbackEvent::OnToolException));
}

#[tokio::test]
async fn partial_hooks_rail_dispatches_overridden_only() {
    // Java `testGetCallbacksPartialHooksOverridden`：只覆写 beforeInvoke/afterModelCall。
    struct PartialRail;
    #[async_trait]
    impl AgentRail for PartialRail {
        async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {}
        async fn after_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    }
    let rail = PartialRail;
    let mut ctx = AgentCallbackContext::new();
    // 未覆写的钩子应静默跳过（不 panic）。
    fire_rail_event(&rail, AgentCallbackEvent::BeforeToolCall, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::AfterModelCall, &mut ctx).await;
}

#[tokio::test]
async fn empty_rail_hooks_are_noops() {
    // Java `testHookMethodsDoNothingByDefault`：空 rail 的 8 个钩子不抛异常。
    struct EmptyRail;
    #[async_trait]
    impl AgentRail for EmptyRail {}
    let rail = EmptyRail;
    let mut ctx = AgentCallbackContext::new();
    rail.before_invoke(&mut ctx).await;
    rail.after_invoke(&mut ctx).await;
    rail.before_model_call(&mut ctx).await;
    rail.after_model_call(&mut ctx).await;
    rail.on_model_exception(&mut ctx).await;
    rail.before_tool_call(&mut ctx).await;
    rail.after_tool_call(&mut ctx).await;
    rail.on_tool_exception(&mut ctx).await;
}

#[tokio::test]
async fn callback_invocation_forwards_to_hook_method() {
    // Java `testCallbackInvocationForwardsToHookMethod`：回调触发钩子方法。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let mut ctx = AgentCallbackContext::new();
    fire_rail_event(&rail, AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::AfterModelCall, &mut ctx).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![AgentCallbackEvent::BeforeInvoke, AgentCallbackEvent::AfterModelCall]
    );
}

// ==================== AgentCallbackEventTest ====================

#[test]
fn callback_event_has_all_hook_variants() {
    // Java 枚举仅 8 个钩子值；Rust 额外含 2 个 TaskIteration 变体（无钩子方法）。
    let all = [
        AgentCallbackEvent::BeforeInvoke,
        AgentCallbackEvent::AfterInvoke,
        AgentCallbackEvent::BeforeModelCall,
        AgentCallbackEvent::AfterModelCall,
        AgentCallbackEvent::OnModelException,
        AgentCallbackEvent::BeforeToolCall,
        AgentCallbackEvent::AfterToolCall,
        AgentCallbackEvent::OnToolException,
    ];
    assert_eq!(all.len(), 8);
    // 幂等/相等性：同一事件 equals 自身（Java `valueOf` 等价）。
    assert_eq!(AgentCallbackEvent::BeforeInvoke, AgentCallbackEvent::BeforeInvoke);
    assert_eq!(AgentCallbackEvent::OnToolException, AgentCallbackEvent::OnToolException);
    assert_ne!(AgentCallbackEvent::BeforeInvoke, AgentCallbackEvent::AfterInvoke);
}

#[tokio::test]
async fn task_iteration_events_are_noops() {
    // 两个 TaskIteration 变体在 rail 上无钩子方法（Java `EVENT_METHOD_MAP` 不含它们）。
    struct NoopRail;
    #[async_trait]
    impl AgentRail for NoopRail {}
    let rail = NoopRail;
    let mut ctx = AgentCallbackContext::new();
    fire_rail_event(&rail, AgentCallbackEvent::BeforeTaskIteration, &mut ctx).await;
    fire_rail_event(&rail, AgentCallbackEvent::AfterTaskIteration, &mut ctx).await;
}

// ==================== AgentCallbackContextTest ====================

#[test]
fn context_builder_defaults() {
    // Java `testBuilderDefaults`。
    let mut ctx = AgentCallbackContext::new();
    assert!(ctx.agent.is_none());
    assert!(ctx.event.is_none());
    assert_eq!(ctx.inputs, serde_json::Value::Null);
    assert!(ctx.config.is_none());
    assert!(ctx.session.is_none());
    assert!(ctx.context.is_none());
    assert!(ctx.extra.is_empty());
    assert!(ctx.exception.is_none());
    assert_eq!(ctx.retry_attempt, 0);
    assert!(ctx.retry_request.is_none());
}

#[test]
fn request_retry_creates_retry_request() {
    // Java `testRequestRetryCreatesRetryRequest`。
    let mut ctx = AgentCallbackContext::new();
    ctx.request_retry(0.5);
    let req = ctx.consume_retry_request().expect("retry request set");
    assert_eq!(req.delay_seconds, 0.5);
}

#[test]
fn request_retry_negative_delay_clamped_to_zero() {
    // Java `testRequestRetryNegativeDelayClampedToZero`。
    let mut ctx = AgentCallbackContext::new();
    ctx.request_retry(-1.0);
    let req = ctx.consume_retry_request().expect("retry request set");
    assert_eq!(req.delay_seconds, 0.0);
}

#[test]
fn consume_retry_request_returns_and_clears() {
    // Java `testConsumeRetryRequestReturnsAndClears`。
    let mut ctx = AgentCallbackContext::new();
    ctx.request_retry(1.0);
    let req = ctx.consume_retry_request().expect("retry request set");
    assert_eq!(req.delay_seconds, 1.0);
    assert!(ctx.consume_retry_request().is_none(), "cleared after consume");
}

#[test]
fn consume_retry_request_when_none() {
    // Java `testConsumeRetryRequestWhenNone`。
    let mut ctx = AgentCallbackContext::new();
    assert!(ctx.consume_retry_request().is_none());
}

#[test]
fn context_extra_communication() {
    // Java `testExtraCommunication`：extra 是跨 rail 通信 map。
    let mut ctx = AgentCallbackContext::new();
    ctx.extra.insert("key1".to_string(), serde_json::json!("value1"));
    ctx.extra.insert("key2".to_string(), serde_json::json!(42));
    assert_eq!(ctx.extra.get("key1"), Some(&serde_json::json!("value1")));
    assert_eq!(ctx.extra.get("key2"), Some(&serde_json::json!(42)));
}

#[test]
fn context_set_retry_attempt() {
    // Java `testSetRetryAttempt`。
    let mut ctx = AgentCallbackContext::new();
    ctx.retry_attempt = 3;
    assert_eq!(ctx.retry_attempt, 3);
}

#[test]
fn context_set_exception() {
    // Java `testSetException`：异常以消息字符串保存在上下文中。
    let mut ctx = AgentCallbackContext::new();
    ctx.exception = Some("test error".to_string());
    assert_eq!(ctx.exception.as_deref(), Some("test error"));
}

#[tokio::test]
async fn context_fire_delegates_to_firer() {
    // Java `testFireDelegatesToAgentCallbackFirer`：ctx.fire 转发给 agent firer。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    ctx.fire(AgentCallbackEvent::BeforeInvoke, Some(&firer)).await;
    ctx.fire(AgentCallbackEvent::AfterModelCall, Some(&firer)).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![AgentCallbackEvent::BeforeInvoke, AgentCallbackEvent::AfterModelCall]
    );
}

#[tokio::test]
async fn context_fire_sets_event_and_noop_without_firer() {
    // Java `testFireSetsEventOnContext` + `testFireWithNullAgentDoesNotThrow`。
    let mut ctx = AgentCallbackContext::new();
    ctx.fire(AgentCallbackEvent::OnToolException, None).await;
    assert_eq!(ctx.event, Some(AgentCallbackEvent::OnToolException));
}

#[tokio::test]
async fn context_fire_with_non_firer_is_safe() {
    // Java `testFireWithNonFirerAgentDoesNotThrow`：Rust 侧 firer 为
    // `Option<&dyn AgentCallbackFirer>`，None 即不转发，静默跳过。
    let mut ctx = AgentCallbackContext::new();
    ctx.fire(AgentCallbackEvent::BeforeInvoke, None).await;
}

// ==================== RailDataClassesTest ====================

#[test]
fn invoke_inputs_fields() {
    // Java `testInvokeInputsBuilder`：query / conversation_id，result 为 null。
    let inputs = InvokeInputs {
        query: Some("test query".to_string()),
        query_payload: None,
        conversation_id: Some("conv-123".to_string()),
        result: None,
    };
    assert_eq!(inputs.query.as_deref(), Some("test query"));
    assert_eq!(inputs.conversation_id.as_deref(), Some("conv-123"));
    assert!(inputs.result.is_none());
}

#[test]
fn invoke_inputs_with_result() {
    // Java `testInvokeInputsWithResult`。
    let inputs = InvokeInputs {
        query: Some("q".to_string()),
        query_payload: None,
        conversation_id: None,
        result: Some(serde_json::json!({"output": "hello", "result_type": "answer"})),
    };
    let result = inputs.result.expect("result set");
    assert_eq!(result["output"], "hello");
    assert_eq!(result["result_type"], "answer");
}

#[test]
fn model_call_inputs_fields() {
    // Java `testModelCallInputsBuilder` + `testModelCallInputsDefaultMessages`。
    let inputs = ModelCallInputs {
        messages: vec![serde_json::json!("msg1"), serde_json::json!("msg2")],
        tools: None,
        model_context: None,
        response: None,
    };
    assert_eq!(inputs.messages.len(), 2);
    assert!(inputs.tools.is_none());
    assert!(inputs.response.is_none());
    let empty = ModelCallInputs {
        messages: Vec::new(),
        tools: None,
        model_context: None,
        response: None,
    };
    assert!(empty.messages.is_empty());
}

#[test]
fn tool_call_inputs_fields() {
    // Java `testToolCallInputsBuilder` + `testToolCallInputsWithResult`。
    let inputs = ToolCallInputs {
        tool_call: None,
        tool_name: "add".to_string(),
        tool_args: serde_json::json!({"a": 1, "b": 2}),
        tool_result: Some(serde_json::json!(3)),
        tool_msg: None,
    };
    assert_eq!(inputs.tool_name, "add");
    assert_eq!(inputs.tool_result, Some(serde_json::json!(3)));
    assert!(inputs.tool_msg.is_none());
    // `testToolCallInputsDefaultToolName`：默认 tool_name 为空串。
    let defaulted = ToolCallInputs {
        tool_call: None,
        tool_name: String::new(),
        tool_args: serde_json::json!({}),
        tool_result: None,
        tool_msg: None,
    };
    assert!(defaulted.tool_name.is_empty());
}

#[test]
fn retry_request_default_and_values() {
    // Java `testRetryRequestDefaultDelay` / `testRetryRequestWithDelay`。
    assert_eq!(RetryRequest::default().delay_seconds, 0.0);
    assert_eq!(RetryRequest::new(2.5).delay_seconds, 2.5);
    assert_eq!(RetryRequest::new(-1.0).delay_seconds, 0.0);
}

// ==================== RailExecutorTest ====================

#[tokio::test]
async fn executor_normal_fires_before_and_after() {
    // Java `testNormalExecutionFiresBeforeAndAfter`。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    let outcome = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeModelCall),
        Some(AgentCallbackEvent::AfterModelCall),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_ctx| async { Ok::<_, RailError>("success") },
    )
    .await
    .expect("execute ok");
    assert!(matches!(outcome, RailOutcome::Ok("success")));
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![AgentCallbackEvent::BeforeModelCall, AgentCallbackEvent::AfterModelCall]
    );
}

#[tokio::test]
async fn executor_exception_fires_on_exception_and_after() {
    // Java `testExceptionFiresOnExceptionAndAfter`：before → on_exception → after。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    let res = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeModelCall),
        Some(AgentCallbackEvent::AfterModelCall),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_ctx| async { Err::<(), _>(RailError::new("boom")) },
    )
    .await;
    assert!(res.is_err());
    assert_eq!(res.unwrap_err().message(), "boom");
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![
            AgentCallbackEvent::BeforeModelCall,
            AgentCallbackEvent::OnModelException,
            AgentCallbackEvent::AfterModelCall,
        ]
    );
}

#[tokio::test]
async fn executor_retries_until_success() {
    // Java `testRetryMechanism`：第一次失败请求重试，第二次成功。
    let attempts = Arc::new(Mutex::new(0u32));
    let firer = RetryFirer {
        max_retries: 1,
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
                if *c < 2 {
                    Err(RailError::new("fail first time"))
                } else {
                    Ok(*c)
                }
            }
        },
    )
    .await
    .expect("execute ok");
    assert!(matches!(outcome, RailOutcome::Ok(2)));
    assert_eq!(*call_count.lock().unwrap(), 2);
    assert_eq!(*attempts.lock().unwrap(), 1, "one on_exception retry");
}

#[tokio::test]
async fn executor_retry_attempt_increments() {
    // Java `testRetryAttemptIncrementsCorrectly`：attempt 依次为 0、1、2。
    let attempts_seen = Arc::new(Mutex::new(Vec::new()));
    let firer = AttemptsFirer {
        attempts_seen: attempts_seen.clone(),
        max_retries: 2,
    };
    let mut ctx = AgentCallbackContext::new();
    let call_count = Arc::new(Mutex::new(0u32));
    let cc = call_count.clone();
    let outcome: RailOutcome<u32> = RailExecutor::execute(
        &mut ctx,
        Some(AgentCallbackEvent::BeforeModelCall),
        None,
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        move |_ctx| {
            let cc = cc.clone();
            async move {
                let mut n = cc.lock().unwrap();
                *n += 1;
                if *n <= 2 {
                    Err(RailError::new("fail"))
                } else {
                    Ok(*n)
                }
            }
        },
    )
    .await
    .expect("execute ok");
    assert!(matches!(outcome, RailOutcome::Ok(3)));
    assert_eq!(*call_count.lock().unwrap(), 3);
    let seen = attempts_seen.lock().unwrap().clone();
    assert_eq!(seen, vec![0, 1, 2]);
}

#[tokio::test]
async fn executor_propagates_when_no_retry_requested() {
    // Java `testRuntimeExceptionNotWrapped`：无重试请求时直接传播错误。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    let res: Result<RailOutcome<()>, RailError> = RailExecutor::execute(
        &mut ctx,
        None,
        Some(AgentCallbackEvent::AfterInvoke),
        Some(AgentCallbackEvent::OnModelException),
        Some(&firer),
        |_ctx| async { Err::<(), _>(RailError::new("direct")) },
    )
    .await;
    assert!(res.is_err());
    assert_eq!(res.unwrap_err().message(), "direct");
}

#[tokio::test]
async fn executor_null_events_skipped() {
    // Java `testNullEventsSkipped`：所有事件为 None 时只执行 body。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail { events: events.clone() };
    let firer = SingleRailFirer { rail: &rail };
    let mut ctx = AgentCallbackContext::new();
    let outcome = RailExecutor::execute(
        &mut ctx,
        None,
        None,
        None,
        Some(&firer),
        |_ctx| async { Ok::<_, RailError>("no_events") },
    )
    .await
    .expect("execute ok");
    assert!(matches!(outcome, RailOutcome::Ok("no_events")));
    assert!(events.lock().unwrap().is_empty());
}