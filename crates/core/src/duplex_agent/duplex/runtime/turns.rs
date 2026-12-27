//! 文本和语音共用的前台轮次。仅跟踪尚未投递的轮次，终态随事件释放。
use crate::{
    common::exception::{build_error, BaseError, StatusCode},
    controller::schema::controller_output_converter::ControllerOutputConverter,
    duplexagent::DuplexReActAgent,
    session::{create_agent_session, SessionApi},
};
use async_trait::async_trait;
use futures::FutureExt;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    panic::AssertUnwindSafe,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::task::AbortHandle;

/// 宿主提交的前台请求。未指定轮次 ID 时生成进程内唯一的标识。
#[derive(Debug, Clone)]
pub struct DuplexTurnStartRequest {
    /// 同一段对话复用的会话 ID。
    pub session_id: String,
    /// 文本请求含 query 和可选的 merge_window_ms，语音请求关联音频片段。
    pub message: Value,
    /// 留空时由轮次注册表分配 ID。
    pub turn_id: Option<String>,
}

impl DuplexTurnStartRequest {
    /// 用会话标识和消息构造请求，文本消息需含非空 query。
    pub fn new(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            session_id: session_id.into(),
            message,
            turn_id: None,
        }
    }
}

/// 执行器收到的输入，会话标识跨轮次不变。
#[derive(Debug, Clone)]
pub struct DuplexTurnContext {
    /// 当前轮次的唯一标识。
    pub turn_id: String,
    /// 同一段对话复用的会话 ID。
    pub session_id: String,
    /// 文本请求含 query 和可选的 merge_window_ms，语音请求关联音频片段。
    pub message: Value,
    // 只有工具回合产生的回答可以在被接管后补报。该标记不进入模型或对外事件。
    tool_answer: Arc<AtomicBool>,
}

impl DuplexTurnContext {
    /// 创建单轮执行上下文。使用独立的轮次 ID，并在多轮调用中复用会话 ID。
    pub fn new(turn_id: impl Into<String>, session_id: impl Into<String>, message: Value) -> Self {
        Self {
            turn_id: turn_id.into(),
            session_id: session_id.into(),
            message,
            tool_answer: Default::default(),
        }
    }
}

/// 轮次执行器。未来被取消时应停止尚未执行的工作。
#[async_trait]
pub trait DuplexTurnExecutor: Send + Sync {
    /// 执行单轮并返回最终输出。
    /// # Errors
    /// 执行错误通过 TURN_FAILED 事件传给调用方。
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError>;
}

/// 轮次事件接收端，按产生顺序在锁外调用。
#[async_trait]
pub trait DuplexTurnEventSink: Send + Sync {
    /// 处理一条包含 type、sessionId、turnId 和 payload 的事件。
    async fn emit(&self, event: Value);
}

/// 将端侧前台轮次送入同一个双工会话引擎。
pub struct SingleAgentTurnExecutor {
    agent: Arc<DuplexReActAgent>,
}
impl SingleAgentTurnExecutor {
    /// 为指定智能体创建前台执行器。
    pub fn new(agent: Arc<DuplexReActAgent>) -> Self {
        Self { agent }
    }
    pub(crate) async fn invoke_with_inputs(
        &self,
        context: &DuplexTurnContext,
        mut inputs: Value,
    ) -> Result<Value, BaseError> {
        let session = create_agent_session(Some(&context.session_id), Some(self.agent.card().id()));
        session.update_state(&HashMap::from([(
            "team.turnId".to_owned(),
            Value::String(context.turn_id.clone()),
        )]))?;
        for key in ["merge_window_ms", "merge_extend_ms"] {
            if let Some(ms) = context.message[key].as_u64() {
                inputs[key] = json!(ms);
            }
        }
        let output = self
            .agent
            .invoke_turn(inputs, &session, context.tool_answer.clone())
            .await?;
        let answer = ControllerOutputConverter::to_invoke_result(Some(&output));
        if answer["result_type"] == "error" {
            return Err(turn_error(
                "TURN_FAILED",
                answer["output"].as_str().unwrap_or("failed"),
            ));
        }
        Ok(answer)
    }
}

#[async_trait]
impl DuplexTurnExecutor for SingleAgentTurnExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        self.invoke_with_inputs(
            &context,
            json!({"query":context.message["query"],"conversation_id":context.session_id}),
        )
        .await
    }
}

struct Pending {
    id: String,
    abort: AbortHandle,
    result: Option<Result<Value, String>>,
}

#[derive(Default)]
struct State {
    // 语音候选按提交顺序入栈。新候选拒识时，仍能取回决策期间已完成的旧回答。
    sessions: HashMap<String, Vec<Pending>>,
    // 接管只转移答复归属，不能中止已提交的设备动作或丢弃其真实回执。
    detached: HashMap<tokio::task::Id, (String, AbortHandle)>,
    late: HashMap<String, Vec<Value>>,
    events: VecDeque<Value>,
    dispatching: bool,
    sink: Option<Arc<dyn DuplexTurnEventSink>>,
}

impl State {
    fn supersede(&mut self, session: &str, next: &str) {
        if let Some(stack) = self.sessions.remove(session) {
            for old in stack {
                if old.result.is_none() {
                    self.detached
                        .insert(old.abort.id(), (session.to_owned(), old.abort));
                }
                let payload = json!({
                    "supersededBy": next, "kind": "foreground", "reason": "new_user_turn",
                    "silent": true, "mode": "cooperative"
                });
                self.events
                    .push_back(base_event("TURN_SUPERSEDED", &old.id, session, payload));
            }
        }
    }

    fn queue_late(&mut self, session: &str, id: &str, answer: Value) {
        if !answer["output"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return;
        }
        let payload = json!({
            "output": answer, "suppressed": false, "background": true, "workers": []
        });
        let event = base_event("TURN_MERGED", id, session, payload);
        self.late.entry(session.to_owned()).or_default().push(event);
    }

    fn drain_late(&mut self, session: &str) {
        if self.sessions.contains_key(session) {
            return;
        }
        for event in self.late.remove(session).unwrap_or_default() {
            self.events.push_back(event);
        }
    }

    fn finish(&mut self, session: &str) {
        loop {
            let Some(stack) = self.sessions.get_mut(session) else {
                return;
            };
            let Some(result) = stack.last_mut().and_then(|p| p.result.take()) else {
                return;
            };
            let turn = stack.pop().expect("completed turn");
            let restore = stack.last().map(|old| old.id.clone());
            if stack.is_empty() {
                self.sessions.remove(session);
            }
            match result {
                Ok(value) => {
                    let rejected = value["outcome"] == "reject";
                    let mut payload = json!({
                        "suppressed": false, "output": value, "workers": [], "background": false
                    });
                    if rejected {
                        payload["restoredTurnId"] = json!(restore);
                    } else {
                        self.supersede(session, &turn.id);
                    }
                    self.events.push_back(base_event("TURN_MERGED", &turn.id, session, payload));
                    self.events.push_back(base_event(
                        "TURN_COMPLETED", &turn.id, session,
                        json!({"kind": "foreground", "status": "COMPLETED"}),
                    ));
                }
                Err(message) => self.events.push_back(base_event(
                    "TURN_FAILED", &turn.id, session,
                    json!({"kind": "foreground", "error": {"message": message}, "restoredTurnId": restore}),
                )),
            }
        }
    }
}

/// 端侧前台调度。文本轮次立即接管同一会话，语音轮次待模型确认后接管。
#[derive(Default)]
pub struct DuplexTurnRegistry {
    state: Mutex<State>,
    voice: bool,
}

impl DuplexTurnRegistry {
    /// Java 文本轮次共用的进程级事件源。
    pub fn global() -> Arc<Self> {
        static GLOBAL: OnceLock<Arc<DuplexTurnRegistry>> = OnceLock::new();
        GLOBAL.get_or_init(Default::default).clone()
    }

    pub(crate) fn for_voice() -> Arc<Self> {
        Arc::new(Self {
            voice: true,
            ..Default::default()
        })
    }

    /// 安装事件接收端，传入 None 停止后续事件投递。
    pub fn set_event_sink(&self, sink: Option<Arc<dyn DuplexTurnEventSink>>) {
        self.lock().sink = sink;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    // 持锁时只排队。监听器可以同步触发下一次 start 或 cancel。
    fn dispatch(self: &Arc<Self>, state: &mut State) {
        if state.dispatching || state.events.is_empty() {
            return;
        }
        state.dispatching = true;
        let registry = self.clone();
        tokio::spawn(async move {
            loop {
                let (event, sink) = {
                    let mut state = registry.lock();
                    let Some(event) = state.events.pop_front() else {
                        state.dispatching = false;
                        return;
                    };
                    (event, state.sink.clone())
                };
                if let Some(sink) = sink {
                    if AssertUnwindSafe(sink.emit(event))
                        .catch_unwind()
                        .await
                        .is_err()
                    {
                        log::error!("duplex event listener panicked");
                    }
                }
            }
        });
    }

    /// 在当前 Tokio 运行时启动前台轮次并立即返回轮次 ID。
    /// # Errors
    /// 缺少运行时、会话 ID 为空或请求与仍在执行的轮次重名时返回错误。
    pub fn start_turn(
        self: &Arc<Self>,
        executor: Arc<dyn DuplexTurnExecutor>,
        request: DuplexTurnStartRequest,
    ) -> Result<String, BaseError> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| turn_error("TURN_INVALID_REQUEST", "Tokio runtime required"))?;
        let session = request.session_id;
        if session.trim().is_empty() {
            return Err(turn_error("TURN_INVALID_REQUEST", "session_id is required"));
        }
        let id = request
            .turn_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("turn_{}", uuid::Uuid::new_v4().simple()));
        let mut state = self.lock();
        if state.sessions.values().flatten().any(|p| p.id == id) {
            return Err(turn_error(
                "TURN_ALREADY_EXISTS",
                format!("turn '{id}' already exists"),
            ));
        }
        let mut message = request.message;
        if !self.voice && state.sessions.contains_key(&session) {
            annotate_interrupt(&mut message);
            state.supersede(&session, &id);
        }
        let id_for_task = id.clone();
        let registry = Arc::downgrade(self);
        let context = DuplexTurnContext::new(&id, &session, message);
        let task = runtime.spawn(async move {
            let session = context.session_id.clone();
            let tool_answer = context.tool_answer.clone();
            // 同会话中已被接管且尚未获调度的任务不再启动。
            let Some(scope) = registry.upgrade() else {
                return;
            };
            if scope.lock().detached.remove(&tokio::task::id()).is_some() {
                return;
            }
            drop(scope);
            let result = AssertUnwindSafe(executor.run_turn(context))
                .catch_unwind()
                .await
                .map_err(|_| "turn executor panicked".to_owned())
                .and_then(|result| result.map_err(|e| e.message().to_owned()));
            let Some(registry) = registry.upgrade() else {
                return;
            };
            let mut state = registry.lock();
            // 使用任务身份，避免旧轮次取消后迟到的结果覆盖复用同名 ID 的新轮次。
            if let Some(turn) = state
                .sessions
                .get_mut(&session)
                .and_then(|stack| stack.iter_mut().find(|p| p.abort.id() == tokio::task::id()))
            {
                turn.result = Some(result);
                state.finish(&session);
            } else if state.detached.remove(&tokio::task::id()).is_some()
                && !registry.voice
                && tool_answer.load(Ordering::Acquire)
            {
                if let Ok(answer) = result {
                    state.queue_late(&session, &id_for_task, answer);
                }
            }
            state.drain_late(&session);
            registry.dispatch(&mut state);
        });
        state
            .sessions
            .entry(session.clone())
            .or_default()
            .push(Pending {
                id: id.clone(),
                abort: task.abort_handle(),
                result: None,
            });
        state.events.push_back(base_event(
            "TURN_STARTED",
            &id,
            &session,
            json!({"kind":"foreground"}),
        ));
        self.dispatch(&mut state);
        Ok(id)
    }

    /// 取消指定的活动轮次，重复取消或 ID 不存在时返回 false。
    /// # Panics
    /// 绑定须在 Tokio 运行时内调用，以便投递取消事件。
    pub fn cancel_turn(self: &Arc<Self>, id: &str) -> bool {
        let mut state = self.lock();
        let Some((session, index)) = state.sessions.iter().find_map(|(key, stack)| {
            stack
                .iter()
                .position(|p| p.id == id)
                .map(|index| (key.clone(), index))
        }) else {
            return false;
        };
        let stack = state.sessions.get_mut(&session).expect("pending turn");
        stack.remove(index).abort.abort();
        if stack.is_empty() {
            state.sessions.remove(&session);
        }
        state.events.push_back(base_event(
            "TURN_CANCELLED",
            id,
            &session,
            json!({"reason":"explicit","kind":"foreground"}),
        ));
        state.drain_late(&session);
        self.dispatch(&mut state);
        true
    }

    pub(crate) fn stop_voice_session(&self, session: &str) {
        let mut state = self.lock();
        if let Some(stack) = state.sessions.remove(session) {
            for pending in stack {
                pending.abort.abort();
            }
        }
        state.detached.retain(|_, (owner, task)| {
            if owner == session {
                task.abort();
                false
            } else {
                true
            }
        });
        state.events.retain(|event| event["sessionId"] != session);
    }
}

fn annotate_interrupt(message: &mut Value) {
    let Some(Value::String(query)) = message.get_mut("query") else {
        return;
    };
    if !query.starts_with("[INTERRUPT]") && !query.trim().is_empty() {
        query.insert_str(0, "[INTERRUPT]");
    }
}

fn base_event(type_: &str, turn_id: &str, session_id: &str, payload: Value) -> Value {
    json!({
        "apiVersion": 1,
        "type": type_,
        "turnId": turn_id,
        "sessionId": session_id,
        "payload": payload,
        "tsMs": now_ms(),
    })
}
fn turn_error(code: &str, message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, format!("{code}: {}", message.into()))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "turns/tests.rs"]
mod tests;
