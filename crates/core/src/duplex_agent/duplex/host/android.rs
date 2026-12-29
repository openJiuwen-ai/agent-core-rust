//! 文本和语音共用宿主事件协议。每个会话只保留未结束的调用及已封口、待播放的答复。
use crate::{
    common::exception::{build_error, BaseError, StatusCode},
    duplexagent::{agent::Delivery, session::Attributes, DuplexReActAgent},
    session::{create_agent_session, SessionApi},
};
use async_trait::async_trait;
use futures::FutureExt;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

#[path = "output_queue.rs"]
mod output_queue;
use output_queue::OutputQueue;

/// 宿主提交的前台请求。未指定轮次 ID 时生成进程内唯一的标识。
#[derive(Debug, Clone)]
pub struct DuplexTurnStartRequest {
    /// 同一段对话复用的会话 ID。
    pub session_id: String,
    /// 文本请求含 query，语音请求关联音频片段。合并窗口在首次装配时固定。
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
    /// 文本请求含 query，语音请求关联音频片段。合并窗口在首次装配时固定。
    pub message: Value,
    observer: Option<TurnObserver>,
}

impl DuplexTurnContext {
    /// 创建单轮执行上下文。使用独立的轮次 ID，并在多轮调用中复用会话 ID。
    pub fn new(turn_id: impl Into<String>, session_id: impl Into<String>, message: Value) -> Self {
        Self {
            turn_id: turn_id.into(),
            session_id: session_id.into(),
            message,
            observer: None,
        }
    }
}

/// 轮次执行器。未来被取消时应停止尚未执行的工作。
#[async_trait]
pub trait DuplexTurnExecutor: Send + Sync {
    /// 在首次打开会话前绑定窗口。自有执行器默认自行管理配置。
    ///
    /// # Errors
    /// 配置无效或引擎已关闭时返回错误。
    fn configure_window(&self, _wait_ms: u64, _extend_ms: u64) -> Result<(), BaseError> {
        Ok(())
    }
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
    pub(crate) async fn submit_with_inputs(
        &self,
        context: &DuplexTurnContext,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        let sid = &context.session_id;
        let host = create_agent_session(Some(sid), Some(self.agent.card().id()));
        host.update_state(&HashMap::from([(
            "team.turnId".to_owned(),
            Value::String(context.turn_id.clone()),
        )]))?;
        let session = self
            .agent
            .open_session(self.agent.scope(sid), Attributes::new())
            .await
            .map_err(|e| turn_error("SESSION_OPEN", e.to_string()))?;
        let sink: Option<Delivery> = context.observer.clone().map(|observer| {
            let id = context.turn_id.clone();
            Arc::new(
                move |view: &crate::duplexagent::session::View,
                      cursor: u64,
                      reason: &str,
                      text: &str| {
                    // 过滤工具计划前的过渡语。空段和中断段不会送往播报队列。
                    if reason == "COMPLETE"
                        && cursor != 0
                        && view
                            .environment
                            .get("committedToolCount")
                            .is_none_or(|n| n == "0")
                    {
                        observer.on_sealed(&view.scope.session_id, &id, &view.source, text);
                    }
                },
            ) as Delivery
        });
        let mut binding = self.agent.bind(&session, inputs, &host, sink)?;
        let inactive = || turn_error("TURN_INACTIVE", "input cancelled or superseded");
        let cancelled = match &context.observer {
            Some(observer) => observer.before_submit(sid).ok_or_else(inactive)?,
            None => CancellationToken::new(),
        };
        let accepted = tokio::select! {
            biased;
            _ = cancelled.cancelled() => return Err(inactive()),
            accepted = binding.accept() => accepted?,
        };
        if !accepted {
            return Ok(json!({"result_type":"reject", "output":""}));
        }
        let input = binding.input();
        let request = if let Some(observer) = &context.observer {
            let registry = observer.registry.upgrade().ok_or_else(inactive)?;
            let mut state = registry.lock();
            // 同一临界区核验任务身份和入队。等待模型和工具期间不持锁。
            if !state.accept(sid, observer.task, registry.voice) {
                return Err(inactive());
            }
            let request = session.submit(input);
            registry.dispatch(&mut state);
            request
        } else {
            session.submit(input)
        };
        binding.finish(request).await
    }
}

#[async_trait]
impl DuplexTurnExecutor for SingleAgentTurnExecutor {
    fn configure_window(&self, wait_ms: u64, extend_ms: u64) -> Result<(), BaseError> {
        self.agent.configure_window(wait_ms, extend_ms).map(|_| ())
    }

    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        self.submit_with_inputs(
            &context,
            json!({"query":context.message["query"],"conversation_id":context.session_id}),
        )
        .await
    }
}

/// 将宿主请求与所属邮箱绑定，转交 SessionEngine 已封口的答复。
#[derive(Debug, Clone)]
pub(super) struct TurnObserver {
    registry: Weak<DuplexTurnRegistry>,
    task: tokio::task::Id,
}

impl TurnObserver {
    pub(super) fn before_submit(&self, session: &str) -> Option<CancellationToken> {
        self.registry
            .upgrade()?
            .lock()
            .sessions
            .get(session)?
            .tasks
            .iter()
            .find(|p| p.abort.id() == self.task)?
            .before_submit
            .clone()
    }

    fn on_sealed(&self, session: &str, id: &str, source: &str, text: &str) {
        let Some(registry) = self.registry.upgrade() else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let answer = if registry.voice {
            if text.contains(crate::duplexagent::voice::registry::VOICE_REJECT_SENTINEL) {
                return;
            }
            crate::duplexagent::voice::VoiceAgentTurnExecutor::spoken_answer(text)
        } else {
            json!({"result_type": "answer", "output": text})
        };
        let mut state = registry.lock();
        let Some(replies) = state.sessions.get_mut(session) else {
            return;
        };
        let current = replies.current().map(|p| p.abort.id());
        let Some(owner) = replies.tasks.iter_mut().find(|p| p.abort.id() == self.task) else {
            return; // 已取消或已关闭的任务不能把结果交给复用同名 ID 的输入。
        };
        // 被接管的直答不再展示。已经执行的工具仍可通过原始端点交付。
        if owner.superseded && source == "U" {
            return;
        }
        let background = current != Some(self.task) || owner.answered;
        owner.answered = true;
        let event = merged_event(id, session, answer, background, None);
        // 已封口的结果只等较新输入的第一句答复，不能再等它的全部慢工具完成。
        if replies.waiting_for_answer() {
            replies.deferred.enqueue(self.task, event);
        } else {
            state.events.push_back(event);
            state.flush(session);
        }
        registry.dispatch(&mut state);
    }
}

struct Pending {
    id: String,
    abort: AbortHandle,
    result: Option<Result<Value, String>>,
    answered: bool,
    before_submit: Option<CancellationToken>,
    superseded: bool,
}

#[derive(Default)]
struct Replies {
    tasks: Vec<Pending>,
    deferred: OutputQueue,
}

impl Replies {
    fn current(&self) -> Option<&Pending> {
        self.tasks.last().filter(|p| !p.superseded)
    }

    fn waiting_for_answer(&self) -> bool {
        self.current().is_some_and(|p| !p.answered)
    }
}

#[derive(Default)]
struct State {
    closed: bool,
    sessions: HashMap<String, Replies>,
    events: VecDeque<Value>,
    dispatching: bool,
    sink: Option<Arc<dyn DuplexTurnEventSink>>,
}

impl State {
    // 只负责宿主显示权。语音预判通过后才接管，拒识时旧输入仍然有效。
    fn accept(&mut self, session: &str, task: tokio::task::Id, voice: bool) -> bool {
        let Some(owner) = self.sessions.get_mut(session).and_then(|r| {
            r.tasks
                .iter_mut()
                .find(|p| p.abort.id() == task && !p.superseded)
        }) else {
            return false;
        };
        if owner.before_submit.take().is_none() {
            return false;
        }
        if voice {
            let id = owner.id.clone();
            self.supersede(session, &id);
        }
        true
    }

    fn supersede(&mut self, session: &str, next: &str) {
        let Some(replies) = self.sessions.get_mut(session) else {
            return;
        };
        // 采用宿主接收输入的顺序。异步判定的完成顺序可能相反，不能撤销排在自己后面的输入。
        let mut before = true;
        replies.tasks.retain_mut(|old| {
            if old.id == next && !old.superseded {
                before = false;
            }
            if !before || old.superseded {
                return true;
            }
            old.superseded = true;
            let payload = json!({
                "supersededBy": next, "kind": "foreground", "reason": "new_user_turn",
                "silent": true, "mode": "cooperative"
            });
            self.events
                .push_back(base_event("TURN_SUPERSEDED", &old.id, session, payload));
            // 只撤销未入队的判定，已入队的输入和设备动作由 SessionEngine 管理。
            if let Some(token) = old.before_submit.take() {
                token.cancel();
            }
            old.result.is_none()
        });
    }

    fn flush(&mut self, session: &str) {
        let Some(replies) = self.sessions.get_mut(session) else {
            return;
        };
        if !replies.waiting_for_answer() {
            replies.deferred.release(&mut self.events);
        }
        if replies.tasks.is_empty() {
            self.sessions.remove(session);
        }
    }

    fn finish(&mut self, session: &str) {
        loop {
            let Some(replies) = self.sessions.get_mut(session) else {
                return;
            };
            let Some(result) = replies
                .tasks
                .last_mut()
                .filter(|p| !p.superseded)
                .and_then(|p| p.result.take())
            else {
                break;
            };
            let turn = replies.tasks.pop().expect("completed turn");
            let restore = replies.current().map(|old| old.id.clone());
            match result {
                Ok(value) if value["result_type"] == "cancelled" => self.events.push_back(base_event(
                    "TURN_CANCELLED", &turn.id, session, json!({"reason":"cancelled", "kind":"foreground"}),
                )),
                Ok(value) => {
                    if value["outcome"] != "reject" {
                        self.supersede(session, &turn.id);
                    }
                    if !turn.answered {
                        // 已入队的 U/T 只认封口。静默段照常发空事件，兼容未入队的自定义执行器和拒识回执。
                        let output=if turn.before_submit.is_some(){value}
                            else if value["outcome"]=="answer"{json!({"outcome":"answer","text":""})}
                            else{json!({"result_type":"answer","output":""})};
                        self.events.push_back(merged_event(&turn.id, session, output, false, restore));
                    }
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
        self.flush(session);
    }
}

/// 宿主的输入与答复事件适配。工具批次和续推由会话引擎决定。
#[derive(Default)]
pub struct DuplexTurnRegistry {
    state: Mutex<State>,
    voice: bool,
}

impl DuplexTurnRegistry {
    /// 旧静态入口使用的默认注册表。使用 attach 的宿主各自持有独立实例。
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

    /// 关闭该宿主并中止它仍持有的投递，保留其他宿主和智能体本身。
    pub fn close(&self) {
        let sessions = {
            let mut state = self.lock();
            state.closed = true;
            state.sink = None;
            state.events.clear();
            std::mem::take(&mut state.sessions)
        };
        for pending in sessions.into_values().flat_map(|session| session.tasks) {
            pending.abort.abort();
        }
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

    /// 在当前 Tokio 运行时提交输入并立即返回宿主调用 ID。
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
        if state.closed {
            return Err(turn_error("TURN_INACTIVE", "host closed"));
        }
        if state
            .sessions
            .values()
            .flat_map(|r| &r.tasks)
            .any(|p| !p.superseded && p.id == id)
        {
            return Err(turn_error(
                "TURN_ALREADY_EXISTS",
                format!("turn '{id}' already exists"),
            ));
        }
        if !self.voice {
            state.supersede(&session, &id);
        }
        let registry = Arc::downgrade(self);
        let mut context = DuplexTurnContext::new(&id, &session, request.message);
        let task = runtime.spawn(async move {
            let session = context.session_id.clone();
            let observer = TurnObserver {
                registry: registry.clone(),
                task: tokio::task::id(),
            };
            let result = if observer.before_submit(&session).is_none() {
                Err("turn superseded".to_owned())
            } else {
                context.observer = Some(observer);
                AssertUnwindSafe(executor.run_turn(context))
                    .catch_unwind()
                    .await
                    .map_err(|_| "turn executor panicked".to_owned())
                    .and_then(|result| result.map_err(|e| e.message().to_owned()))
            };
            let Some(registry) = registry.upgrade() else {
                return;
            };
            let mut state = registry.lock();
            // 使用任务身份，避免旧轮次取消后迟到的结果覆盖复用同名 ID 的新轮次。
            let Some(replies) = state.sessions.get_mut(&session) else {
                return;
            };
            let Some(index) = replies
                .tasks
                .iter()
                .position(|p| p.abort.id() == tokio::task::id())
            else {
                return;
            };
            if replies.tasks[index].superseded {
                replies.tasks.remove(index);
            } else {
                replies.tasks[index].result = Some(result);
            }
            state.finish(&session);
            registry.dispatch(&mut state);
        });
        state
            .sessions
            .entry(session.clone())
            .or_default()
            .tasks
            .push(Pending {
                id: id.clone(),
                abort: task.abort_handle(),
                result: None,
                answered: false,
                before_submit: Some(CancellationToken::new()),
                superseded: false,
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
        let Some((session, index)) = state.sessions.iter().find_map(|(key, replies)| {
            replies
                .tasks
                .iter()
                .position(|p| !p.superseded && p.id == id)
                .map(|index| (key.clone(), index))
        }) else {
            return false;
        };
        let replies = state.sessions.get_mut(&session).expect("pending turn");
        let task = replies.tasks.remove(index).abort;
        replies.deferred.discard(task.id());
        task.abort();
        state.events.push_back(base_event(
            "TURN_CANCELLED",
            id,
            &session,
            json!({"reason":"explicit","kind":"foreground"}),
        ));
        state.finish(&session);
        self.dispatch(&mut state);
        true
    }

    pub(crate) fn stop_voice_session(&self, session: &str) {
        let mut state = self.lock();
        if let Some(replies) = state.sessions.remove(session) {
            for pending in replies.tasks {
                pending.abort.abort();
            }
        }
        state.events.retain(|event| event["sessionId"] != session);
    }
}

fn merged_event(
    id: &str,
    session: &str,
    answer: Value,
    background: bool,
    restore: Option<String>,
) -> Value {
    let mut payload = json!({
        "suppressed": false, "output": answer, "workers": [], "background": background
    });
    if payload["output"]["outcome"] == "reject" {
        payload["restoredTurnId"] = json!(restore);
    }
    base_event("TURN_MERGED", id, session, payload)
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
#[path = "android/tests.rs"]
mod tests;
