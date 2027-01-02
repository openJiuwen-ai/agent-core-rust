//! 单次业务请求的发送证据、终态、远程停止和物理资源生命周期。
use super::{
    rpc_frames::RpcFrames,
    rpc_transport::{set_header, RpcFailure, RpcRequest, RpcResult, RpcTransport},
};
use crate::duplexagent::session::{
    BoundCall, Execution, Handle, Receipt, Report, ReportKind, SendEvidence,
};
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use std::{
    future::Future,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{task::JoinHandle, time::Instant};

pub(super) type RpcObserver = Arc<dyn Fn(&str, &Value) + Send + Sync>;

type Control = Box<dyn FnOnce(Arc<ProtocolAttempt>) -> BoxFuture<'static, RpcResult<()>> + Send>;

#[derive(Default)]
struct State {
    sent: bool,
    terminal: bool,
    task_bound: bool,
    working: bool,
    delivery_failed: bool,
    sequence: i64,
    cancelled: bool,
    finished: bool,
    stop: Option<Control>,
    control: Option<JoinHandle<()>>,
    outcome: String,
    cleanup: Option<Box<dyn FnOnce() + Send>>,
}

/// 普通远程调用没有工具轮次。只提取本次传输和追踪需要的字段，不构造虚拟 Execution。
pub(super) struct AttemptInfo {
    pub(super) operation_key: String,
    remaining: Duration,
    tool: Option<ToolTrace>,
    all_progress: bool,
}

struct ToolTrace {
    session: String,
    group: String,
    call: String,
    name: String,
    attempt: u32,
}

impl AttemptInfo {
    pub(super) fn tool(call: &Execution) -> Self {
        Self {
            operation_key: call.operation_key.clone(),
            remaining: call.remaining,
            tool: Some(ToolTrace {
                session: call.scope.session_id.clone(),
                group: call.group_id.clone(),
                call: call.call.call_id.clone(),
                name: call.call.name.clone(),
                attempt: call.attempt,
            }),
            all_progress: false,
        }
    }

    #[cfg(feature = "a2a_remote")]
    pub(super) fn remote(key: &str, remaining: Duration, all_progress: bool) -> Self {
        Self {
            operation_key: key.to_owned(),
            remaining,
            tool: None,
            all_progress,
        }
    }
}

pub(super) struct ProtocolAttempt {
    pub(super) request: AttemptInfo,
    pub(super) transport: Arc<dyn RpcTransport>,
    until: Instant,
    channel: BoundCall,
    observer: Option<RpcObserver>,
    state: Mutex<State>,
}

impl ProtocolAttempt {
    pub(super) fn start<F: Future<Output = RpcResult<()>> + Send + 'static>(
        request: AttemptInfo,
        channel: BoundCall,
        transport: Arc<dyn RpcTransport>,
        observer: Option<RpcObserver>,
        op: impl FnOnce(Arc<Self>) -> F + Send + 'static,
    ) -> Handle {
        let until = Instant::now()
            .checked_add(request.remaining)
            .unwrap_or_else(Instant::now);
        let attempt = Arc::new(Self {
            request,
            transport,
            channel,
            observer,
            until,
            state: Mutex::default(),
        });
        let run = attempt.clone();
        let task = tokio::spawn(async move {
            let result = AssertUnwindSafe(async { op(run.clone()).await })
                .catch_unwind()
                .await;
            if !run.terminal() {
                let evidence = if run.lock().sent {
                    SendEvidence::Unknown
                } else {
                    SendEvidence::NotSent
                };
                let failure = match result {
                    Ok(Ok(())) => RpcFailure::new(
                        "STREAM_ENDED_WITHOUT_TERMINAL",
                        SendEvidence::Unknown,
                        true,
                    ),
                    Ok(Err(error)) => error,
                    Err(_) => RpcFailure::classified(super::RpcFailureKind::Unknown, evidence),
                };
                let payload = failure
                    .payload
                    .unwrap_or_else(|| json!({"error":failure.message}));
                run.emit(
                    ReportKind::AttemptFailed,
                    payload,
                    None,
                    failure.evidence,
                    failure.retryable,
                    false,
                );
            }
            let control = {
                let mut state = run.lock();
                state.finished = true;
                state.stop.take();
                state.control.take()
            };
            if let Some(control) = control {
                let _ = control.await;
            }
            let cleanup = run.lock().cleanup.take();
            if let Some(cleanup) = cleanup {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(cleanup));
            }
            let reason = run.lock().outcome.clone();
            Receipt::new(&run.request.operation_key, "STOPPED", reason, 0)
        });
        Handle::new(move |_| attempt.cancel(), async move {
            task.await
                .unwrap_or_else(|_| Receipt::new("protocol", "UNKNOWN", "worker interrupted", 0))
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn remaining(&self) -> RpcResult<Duration> {
        self.until
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
            .ok_or_else(|| {
                RpcFailure::timeout(if self.lock().sent {
                    SendEvidence::Unknown
                } else {
                    SendEvidence::NotSent
                })
            })
    }

    pub(super) fn after_io(&self, cleanup: impl FnOnce() + Send + 'static) {
        self.lock().cleanup = Some(Box::new(cleanup));
    }
    pub(super) fn cancelled(&self) -> bool {
        self.lock().cancelled
    }
    pub(super) fn terminal(&self) -> bool {
        self.lock().terminal
    }
    pub(super) fn control_outcome(&self, outcome: &str) {
        self.lock().outcome = outcome.to_owned();
    }
    fn cancel(self: &Arc<Self>) {
        self.lock().cancelled = true;
        self.cancel_if_ready();
    }

    pub(super) fn bind_stop<F: Future<Output = RpcResult<()>> + Send + 'static>(
        self: &Arc<Self>,
        control: impl FnOnce(Arc<Self>) -> F + Send + 'static,
    ) {
        let mut state = self.lock();
        if state.stop.is_some() || state.control.is_some() || state.finished {
            return;
        }
        state.stop = Some(Box::new(move |attempt| Box::pin(control(attempt))));
        drop(state);
        self.cancel_if_ready();
    }

    pub(super) fn bind_task(
        self: &Arc<Self>,
        wire: Arc<dyn RpcTransport>,
        mut cancel: RpcRequest,
        ack: impl FnOnce(&Arc<Self>, Value) + Send + 'static,
    ) {
        self.lock().task_bound = true;
        self.bind_stop(move |attempt| async move {
            cancel.remaining = Duration::from_secs(3);
            let mut values = Vec::new();
            let result = attempt
                .control(&wire, cancel, |v| {
                    values.push(v);
                    Ok(false)
                })
                .await;
            let response = if result.is_ok() && values.len() == 1 {
                values.remove(0)
            } else {
                json!({})
            };
            ack(&attempt, response);
            result.map(|_| ())
        });
    }

    fn cancel_if_ready(self: &Arc<Self>) {
        let mut state = self.lock();
        if !state.sent
            || !state.cancelled
            || state.terminal
            || state.finished
            || state.control.is_some()
        {
            return;
        }
        let Some(control) = state.stop.take() else {
            return;
        };
        state.outcome = "CANCEL_UNKNOWN".into();
        let attempt = self.clone();
        state.control = Some(tokio::spawn(async move {
            let _ = control(attempt).await;
        }));
    }

    fn started(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.sent || state.terminal {
            return;
        }
        state.sent = true;
        drop(state);
        self.emit(
            ReportKind::Started,
            json!({}),
            None,
            SendEvidence::Sent,
            false,
            false,
        );
        self.cancel_if_ready();
    }

    pub(super) fn report(
        self: &Arc<Self>,
        kind: ReportKind,
        body: Value,
        prepared: Option<String>,
        answerable: bool,
    ) {
        self.started();
        self.emit(kind, body, prepared, SendEvidence::Sent, false, answerable);
    }

    fn emit(
        &self,
        kind: ReportKind,
        body: Value,
        prepared_text: Option<String>,
        evidence: SendEvidence,
        retry: bool,
        answerable: bool,
    ) {
        let mut state = self.lock();
        if state.terminal
            || (kind == ReportKind::Working && state.working && !self.request.all_progress)
        {
            return;
        }
        state.working |= kind == ReportKind::Working;
        state.terminal = !matches!(
            kind,
            ReportKind::Control
                | ReportKind::Started
                | ReportKind::Working
                | ReportKind::CancelRequested
        );
        state.sequence += 1;
        let version = state.sequence;
        let retryable = retry && !state.task_bound && !state.cancelled;
        let delivery_id = format!(
            "{}/{}/{}",
            self.request.operation_key,
            kind_name(kind),
            version
        );
        let report = Report {
            kind,
            delivery_id,
            version,
            payload_json: body.to_string(),
            prepared_text,
            receipt_id: None,
            finish_scope: None,
            evidence,
            answerable,
            retryable,
        };
        drop(state);
        let delivered = std::panic::catch_unwind(AssertUnwindSafe(|| self.channel.report(report)));
        if !delivered.is_ok_and(|receipt| receipt.status != "DELIVERY_FAILED") {
            self.lock().delivery_failed = true;
        }
    }

    pub(super) async fn rpc(
        self: &Arc<Self>,
        mut request: RpcRequest,
        business: bool,
        consume: impl FnMut(Value) -> RpcResult<bool> + Send,
    ) -> RpcResult<Option<String>> {
        request.remaining = self.remaining()?.min(request.remaining);
        if business && self.cancelled() {
            self.emit(
                ReportKind::Cancelled,
                json!({}),
                None,
                SendEvidence::NotSent,
                false,
                false,
            );
            return Err(RpcFailure::invalid_input("cancelled before send"));
        }
        if business {
            set_header(
                &mut request.headers,
                "Idempotency-Key",
                &self.request.operation_key,
            );
        }
        self.exchange(&self.transport, request, business, consume)
            .await
    }

    pub(super) async fn control(
        self: &Arc<Self>,
        wire: &Arc<dyn RpcTransport>,
        request: RpcRequest,
        consume: impl FnMut(Value) -> RpcResult<bool> + Send,
    ) -> RpcResult<Option<String>> {
        self.exchange(wire, request, false, consume).await
    }

    async fn exchange(
        self: &Arc<Self>,
        wire: &Arc<dyn RpcTransport>,
        request: RpcRequest,
        business: bool,
        mut consume: impl FnMut(Value) -> RpcResult<bool> + Send,
    ) -> RpcResult<Option<String>> {
        let budget = request.remaining;
        let logging = log::log_enabled!(target: "openjiuwen.session.rpc",log::Level::Trace);
        let trace =
            (logging || self.observer.is_some()).then(|| observation(&self.request, &request));
        let observe = |stage: &str| {
            let Some(fields) = trace.as_ref() else { return };
            if logging {
                log::trace!(target:"openjiuwen.session.rpc","{} {}", stage, fields);
            }
            if let Some(sink) = self.observer.as_ref() {
                // 时间取自发送、收取动作本身，避免 JNI 编解码及日志开销改变跨端口的因果顺序。
                let mut event = fields.clone();
                let at = crate::duplexagent::session::TRACE_ORIGIN
                    .elapsed()
                    .as_nanos();
                event["at"] = json!(at.min(u64::MAX as u128) as u64);
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| sink(stage, &event)));
            }
        };
        observe("request");
        let mut sent = || {
            observe("sent");
            if business {
                self.started();
            }
        };
        let mut accept = |frame: Value| {
            observe("received");
            if business && self.terminal() {
                return Ok(true);
            }
            if !frame.is_object() {
                return Err(RpcFailure::invalid("invalid RPC result"));
            }
            let complete = consume(frame)?;
            if business && self.lock().delivery_failed {
                return Err(RpcFailure::classified(
                    super::RpcFailureKind::DeliveryFailed,
                    SendEvidence::Sent,
                ));
            }
            Ok(complete)
        };
        let mut frames = RpcFrames::new(&mut sent, &mut accept);
        let exchange = wire.exchange(request, &mut frames);
        let result = if wire.requires_physical_completion() {
            exchange.await
        } else {
            tokio::time::timeout(budget, exchange)
                .await
                .unwrap_or_else(|_| Err(RpcFailure::timeout(SendEvidence::Unknown)))
        };
        result.map_err(|mut error| {
            if !business {
                // 查询或控制请求的拒绝不能作为原业务未执行的证据。
                if error.kind == super::RpcFailureKind::PeerRejection {
                    error.payload = None;
                    error.http_status = 0;
                }
                error.evidence = if self.lock().sent {
                    SendEvidence::Unknown
                } else {
                    SendEvidence::NotSent
                };
            }
            error
        })
    }
}

// 仅记录受控字段，不得输出地址、鉴权首部、工具参数或会话元数据。
fn observation(call: &AttemptInfo, request: &RpcRequest) -> Value {
    let mut row = json!({
        "method": request.method,
        "remainingMs": request.remaining.as_millis()
    });
    if let Some(tool) = &call.tool {
        row["sessionId"] = json!(tool.session);
        row["groupId"] = json!(tool.group);
        row["callId"] = json!(tool.call);
        row["name"] = json!(tool.name);
        row["attempt"] = json!(tool.attempt);
    }
    if request.method == "tools/call" {
        row["command"] = json!(request.params["name"].as_str().unwrap_or_default());
        row["control"] = json!(request
            .headers
            .get("Idempotency-Key")
            .is_some_and(|k| k == &format!("{}/stop", call.operation_key)));
    }
    row
}

fn kind_name(kind: ReportKind) -> &'static str {
    match kind {
        ReportKind::Started => "STARTED",
        ReportKind::AttemptFailed => "ATTEMPT_FAILED",
        ReportKind::Control => "CONTROL",
        ReportKind::Working => "WORKING",
        ReportKind::Completed => "COMPLETED",
        ReportKind::Failed => "FAILED",
        ReportKind::NeedsInput => "NEEDS_INPUT",
        ReportKind::ReplyAnswer => "REPLY_ANSWER",
        ReportKind::ReplyQuestion => "REPLY_QUESTION",
        ReportKind::Cancelled => "CANCELLED",
        ReportKind::CancelRequested => "CANCEL_REQUESTED",
        ReportKind::HandledExternally => "HANDLED_EXTERNALLY",
        ReportKind::ForceFinish => "FORCE_FINISH",
    }
}
