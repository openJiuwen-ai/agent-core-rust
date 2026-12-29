//! 端侧 Agent 只负责转换模型、工具和语音输入。调度、历史和终态由 SessionEngine 管理。
use super::{
    react::ReactRuntimeConfig,
    session::*,
    turns::TurnObserver,
    voice::registry::{self as voice, VoiceTurnContext},
};
use crate::{
    agent_base::agent_card::AgentCard,
    common::exception::{build_error, BaseError, StatusCode},
    controller::schema::{
        controller_output::{ControllerOutput, ControllerOutputChunk, ControllerOutputPayload},
        data_frame::DataFrame,
        event::EventType,
    },
    models::{message::BaseMessage, model::Model as Client, tool_call::ToolCall},
    session::{
        session::Session as HostSession,
        stream::{OutputSchema, StreamMode},
    },
    tools::tool_card::ToolCard,
};
use async_trait::async_trait;
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    panic::AssertUnwindSafe,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, Weak,
    },
    time::Duration,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

mod base;
mod checkpoint;
mod context;
mod inference;
mod tools;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
fn controller_error(error: impl ToString) -> BaseError {
    build_error(StatusCode::AgentControllerRuntimeError, error.to_string())
}
fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
pub(super) fn host_call(call: &Call) -> ToolCall {
    ToolCall::new(&call.call_id, &call.name, &call.arguments_json)
}

fn plan(calls: Vec<ToolCall>) -> Vec<Call> {
    calls
        .into_iter()
        .filter(|c| !c.name.trim().is_empty())
        .map(|c| Call {
            call_id: c
                .id
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
            name: c.name,
            arguments_json: c.arguments,
        })
        .collect()
}

struct Turn {
    id: String,
    session_id: String,
    state: Arc<base::AgentState>,
    cards: BTreeMap<String, ToolCard>,
    hooks: Option<Arc<base::Invocation>>,
    query: String,
    host_turn_id: String,
    observer: Option<TurnObserver>,
    wait_ms: Option<u64>,
    extend_ms: Option<u64>,
    output: Option<mpsc::Sender<StreamFrame>>,
    serial_tools: tokio::sync::Mutex<()>,
    voice: Option<Arc<VoiceTurnContext>>,
    voice_plan: OnceLock<Vec<ToolCall>>,
    accepted: OnceLock<Answer>,
    session: Mutex<Option<Session>>,
    cancelled: CancellationToken,
    seq: AtomicU32,
    text: Mutex<String>,
}

impl Turn {
    fn id(&self) -> &str {
        &self.id
    }
    fn cancel(&self, reason: &str) -> bool {
        let binding = lock(&self.session);
        if self.cancelled.is_cancelled() {
            return false;
        }
        self.cancelled.cancel();
        if let Some(session) = binding.as_ref() {
            session.cancel_observed(self.id(), reason);
        }
        true
    }
    fn post(&self, session: &Session) -> BoxFuture<'static, PortResult<Receipt>> {
        let mut binding = lock(&self.session);
        let request = Input {
            input_id: self.id().into(),
            text: self.query.clone(),
            reply_to: None,
            remaining: Duration::from_secs(300),
            attributes: Attributes::new(),
        };
        let submit = || session.submit_observed(request, self.wait_ms, self.extend_ms);
        let pending = match &self.observer {
            _ if self.cancelled.is_cancelled() => None,
            Some(host) => host.submit_if_active(&self.session_id, submit),
            None => Some(submit()),
        };
        let Some(completion) = pending else {
            let receipt = Receipt::new(
                self.id(),
                "CANCELLED",
                "cancelled before submit",
                session.generation(),
            );
            return futures::future::ready(Ok(receipt)).boxed();
        };
        *binding = Some(session.clone());
        completion.boxed()
    }

    // 同一会话只提交通过判定的输入。拒识不参与抢占、工具调度或历史提交。
    async fn review_and_post(self: Arc<Self>, session: Session) -> PortResult<Receipt> {
        let voice = self.voice.as_ref().expect("bound voice input");
        let review = session.evaluate(|history| async move {
            let prior = context::voice_messages(&history, &history);
            voice::review_audio(voice, &prior)
                .await
                .map_err(|e| PortError::invalid(e.to_string()))
        });
        let response = tokio::select! {
            biased;
            _ = self.cancelled.cancelled() => return Ok(Receipt::new(self.id(), "CANCELLED", "cancelled", session.generation())),
            answer = tokio::time::timeout(Duration::from_secs(300), review) =>
                answer.map_err(|_| PortError::invalid("voice decision timeout"))??,
        };
        let text = text(&response.content);
        if text == voice::VOICE_REJECT_SENTINEL {
            *lock(&self.text) = text;
            return Ok(Receipt::new(
                self.id(),
                "COMMITTED",
                "",
                session.generation(),
            ));
        }
        let answer = Answer {
            text,
            calls: plan(response.tool_calls.unwrap_or_default()),
            ..Default::default()
        };
        self.accepted
            .set(answer)
            .map_err(|_| PortError::invalid("duplicate voice decision"))?;
        self.post(&session).await
    }

    fn result(&self, receipt: Receipt) -> Result<Value, String> {
        if self.cancelled.is_cancelled()
            || matches!(receipt.status.as_str(), "CANCELLED" | "INTERRUPTED")
        {
            return Ok(json!({"result_type":"cancelled","output":""}));
        }
        if receipt.status != "COMMITTED" {
            return Err(if receipt.reason.is_empty() {
                receipt.status
            } else {
                receipt.reason
            });
        }
        let mut body = json!({"result_type":"answer"});
        if self.seq.load(Ordering::Acquire) == 0 {
            body["output"] = Value::String(std::mem::take(&mut *lock(&self.text)));
        }
        Ok(body)
    }
}

// 持有一次输入的端口绑定。宿主丢弃任务时只撤销本输入，不关闭共享会话。
struct RunningInput {
    turn: Arc<Turn>,
    ports: Arc<Ports>,
    completion: BoxFuture<'static, PortResult<Receipt>>,
    finished: bool,
}

impl RunningInput {
    async fn finish(mut self) -> Result<Value, String> {
        let result = AssertUnwindSafe(&mut self.completion)
            .catch_unwind()
            .await
            .map_err(|_| "input completion panicked".to_owned())?;
        self.finished = true;
        self.turn.result(result.map_err(|error| error.to_string())?)
    }
}

impl Drop for RunningInput {
    fn drop(&mut self) {
        if !self.finished {
            self.turn.cancel("input dropped");
        }
        self.ports.remove(self.turn.id());
    }
}

#[derive(Default)]
struct Active {
    inputs: HashMap<String, Arc<Turn>>,
    groups: HashMap<String, Weak<Turn>>,
}

struct Ports {
    agent_id: String,
    config: ReactRuntimeConfig,
    client: Arc<Client>,
    tools: Mutex<BTreeMap<String, ToolCard>>,
    policy_names: Mutex<HashSet<String>>,
    catalog: tokio::sync::Mutex<Option<HashSet<String>>>,
    active: Mutex<Active>,
    stopped: AtomicBool,
    checkpoints: checkpoint::Checkpoints,
}

impl Ports {
    fn turn(&self, view: &View) -> PortResult<Arc<Turn>> {
        let key = view.environment.get("inputId").unwrap_or(&view.origin_id);
        lock(&self.active)
            .inputs
            .get(key)
            .cloned()
            .ok_or_else(|| PortError::invalid("turn released"))
    }
    fn remove(&self, id: &str) {
        let mut active = lock(&self.active);
        active.inputs.remove(id);
        active
            .groups
            .retain(|_, turn| turn.upgrade().is_some_and(|t| t.id() != id));
    }
}

/// 端侧智能体的文本增量或最终控制器分片。
#[derive(Debug, Clone, PartialEq)]
pub enum StreamFrame {
    /// 控制器终态。每个回合至多返回一次。
    Chunk(ControllerOutputChunk),
    /// 模型输出的文本增量。
    Raw(OutputSchema),
}

/// 持有单个输入的输出读端。提前释放只取消该次输入。
pub struct DuplexStream {
    turn: Arc<Turn>,
    rx: mpsc::Receiver<StreamFrame>,
    done: bool,
}

impl DuplexStream {
    /// 顺序读取文本增量及最终分片。终态后返回空，底层异常关闭时返回错误。
    /// # Errors
    /// 若发送端在交付终态之前关闭，返回控制器错误。
    pub async fn next_frame(&mut self) -> Result<Option<StreamFrame>, BaseError> {
        if self.done {
            return Ok(None);
        }
        let frame = self
            .rx
            .recv()
            .await
            .ok_or_else(|| controller_error("turn ended without completion"))?;
        self.done = matches!(frame, StreamFrame::Chunk(_));
        Ok(Some(frame))
    }
}

impl Drop for DuplexStream {
    fn drop(&mut self) {
        if !self.done {
            self.turn.cancel("stream dropped");
        }
    }
}

/// 面向端侧 Java 和 Rust Runner 的单智能体双工入口。
#[derive(Clone)]
pub struct DuplexReActAgent {
    card: AgentCard,
    ports: Arc<Ports>,
    engine: Agent,
    state: Arc<base::AgentState>,
}

impl DuplexReActAgent {
    /// 使用设备的模型配置启动会话引擎。
    /// # Errors
    /// 缺少模型客户端配置、模型初始化失败或会话定义无效时返回错误。
    pub async fn new(card: AgentCard, config: ReactRuntimeConfig) -> Result<Arc<Self>, BaseError> {
        let params = config
            .react
            .model_client_config
            .clone()
            .ok_or_else(|| controller_error("model_client_config is required"))?;
        let client =
            Client::new(params, config.react.model_config_obj.clone()).map_err(controller_error)?;
        let state = Arc::new(base::AgentState::new(card.id(), &config));
        let ports = Arc::new(Ports {
            agent_id: card.id().to_string(),
            config,
            client: Arc::new(client),
            tools: Default::default(),
            policy_names: Default::default(),
            catalog: Default::default(),
            active: Default::default(),
            stopped: AtomicBool::new(false),
            checkpoints: Default::default(),
        });
        let mut bindings = Bindings::new(ports.clone(), ports.clone());
        bindings.executors.insert("local".into(), ports.clone());
        bindings.matchers.insert("voice".into(), ports.clone());
        bindings.hooks = ports.clone();
        let history = ports.clone();
        bindings.context_factory =
            Arc::new(move |scope, _| Arc::new(context::History::new(scope, history.clone())));
        let definition = Definition {
            agent_id: card.id().to_owned(),
            role: "SA".into(),
            config_json: json!({
                "maxIterations":ports.config.react.max_iterations.max(1),
                "modelRetries":0,
                "mergeJudgmentEnabled":true,
                // 合并答复只交给本批最后一次参与的输入。
                "mergeBindLatestInput":true,
                "mergeWaitMs":2000,
                "mergeWindowExtendMs":0,
                "interruptPrefix":"[INTERRUPT]",
                "stopOnError":["voice"]
            })
            .to_string(),
            pre: vec!["voice".into()],
            race: Vec::new(),
        };
        let engine = SessionEngine::start(definition, bindings).map_err(controller_error)?;
        Ok(Arc::new(Self {
            card,
            ports,
            engine,
            state,
        }))
    }

    /// 返回当前实例注册的卡片。
    pub fn card(&self) -> &AgentCard {
        &self.card
    }

    /// 声明由 Runner 按智能体标签注册的本地工具。新工具将在下一次提交时生效。
    /// # Errors
    /// 工具名为空时返回错误。
    pub async fn add_tool_shared(&self, card: ToolCard) -> Result<(), BaseError> {
        if card.name().trim().is_empty() {
            return Err(controller_error("tool name is required"));
        }
        lock(&self.ports.tools).insert(card.name().to_owned(), card);
        Ok(())
    }

    fn scope(&self, id: &str) -> Scope {
        Scope {
            tenant_id: "local".into(),
            device_id: "local".into(),
            agent_id: self.card.id().to_owned(),
            session_id: id.to_owned(),
        }
    }

    /// 运行一个回合，收集完整回答。输入必须包含 query。
    /// # Errors
    /// 输入无效、会话启动失败或没有终态时返回错误。推理失败通过 task_failed 分片报告。
    pub async fn invoke_controller(
        &self,
        inputs: Value,
        session: &HostSession,
    ) -> Result<ControllerOutput, BaseError> {
        let mut stream = self.start(inputs, session, false, None).await?;
        let Some(StreamFrame::Chunk(chunk)) = stream.next_frame().await? else {
            return Err(controller_error("missing terminal frame"));
        };
        Ok(ControllerOutput::new(
            EventType::TaskCompletion.as_str(),
            vec![chunk],
        ))
    }

    /// 运行一个回合，按顺序返回文本和终态，已推送的文本不会在终态重复返回。
    /// modes 为空或包含 Output 时返回文本增量。提前丢弃流会取消当前输入。
    /// # Errors
    /// 输入无效、工具目录刷新失败或会话启动失败时返回错误。
    pub async fn stream_via_controller(
        &self,
        inputs: Value,
        session: &HostSession,
        modes: Option<Vec<StreamMode>>,
    ) -> Result<DuplexStream, BaseError> {
        self.start(
            inputs,
            session,
            modes
                .as_ref()
                .is_none_or(|m| m.is_empty() || m.contains(&StreamMode::Output)),
            None,
        )
        .await
    }

    async fn start(
        &self,
        inputs: Value,
        host: &HostSession,
        stream: bool,
        hooks: Option<Arc<base::Invocation>>,
    ) -> Result<DuplexStream, BaseError> {
        let (output, rx) = mpsc::channel(if stream { 64 } else { 1 });
        let input = self
            .bind_input(inputs, host, None, hooks, stream.then(|| output.clone()))
            .await?;
        let turn = input.turn.clone();
        tokio::spawn(async move {
            let payload = match input.finish().await {
                Ok(answer) => {
                    ControllerOutputPayload::task_completion(vec![DataFrame::json(answer)])
                }
                Err(error) => ControllerOutputPayload::task_failed(&error),
            };
            let chunk = ControllerOutputChunk::new(0, payload).with_last_chunk();
            let _ = output.send(StreamFrame::Chunk(chunk)).await;
        });
        Ok(DuplexStream {
            turn,
            rx,
            done: false,
        })
    }

    // 持续会话按封口事件交付每一批答复，结束通知只负责返回最终状态和解绑。
    pub(super) async fn listen(
        &self,
        inputs: Value,
        host: &HostSession,
        observer: Option<TurnObserver>,
    ) -> Result<Value, BaseError> {
        self.bind_input(inputs, host, observer, None, None)
            .await?
            .finish()
            .await
            .map_err(controller_error)
    }

    async fn bind_input(
        &self,
        inputs: Value,
        host: &HostSession,
        observer: Option<TurnObserver>,
        hooks: Option<Arc<base::Invocation>>,
        output: Option<mpsc::Sender<StreamFrame>>,
    ) -> Result<RunningInput, BaseError> {
        let session_id = host.get_session_id();
        if session_id.trim().is_empty() {
            return Err(controller_error("session ID is required"));
        }
        let turn_id = host
            .get_state("team.turnId")
            .as_ref()
            .map(text)
            .unwrap_or_default();
        let query = inputs["query"]
            .as_str()
            .ok_or_else(|| controller_error("query is required"))?
            .to_owned();
        let voice = if inputs["voice"] == true {
            Some(
                voice::current_turn(session_id, &turn_id, &text(&inputs["utterance_id"]))
                    .ok_or_else(|| controller_error("missing voice turn binding"))?,
            )
        } else {
            None
        };
        if voice.is_none() && query.trim().is_empty() {
            return Err(controller_error("query is required"));
        }
        let interactive = !turn_id.is_empty();
        let cancelled = match &observer {
            Some(host) => host
                .before_submit(session_id)
                .ok_or_else(|| controller_error("turn superseded"))?,
            None => CancellationToken::new(),
        };
        let mut cards = lock(&self.ports.tools).clone();
        for card in self.state.abilities.tool_cards() {
            cards.insert(card.name().to_owned(), card.clone());
        }
        let turn = Arc::new(Turn {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: session_id.to_owned(),
            state: self.state.clone(),
            cards,
            hooks,
            query,
            host_turn_id: turn_id,
            observer,
            wait_ms: inputs["merge_window_ms"].as_u64().filter(|_| interactive),
            extend_ms: inputs["merge_extend_ms"].as_u64().filter(|_| interactive),
            output,
            voice,
            voice_plan: Default::default(),
            accepted: Default::default(),
            serial_tools: Default::default(),
            session: Default::default(),
            cancelled,
            seq: AtomicU32::new(0),
            text: Default::default(),
        });
        // 同一引擎先刷新工具名再提交。模型和工具本身不占用这个锁。
        let mut catalog = self.ports.catalog.lock().await;
        if self.ports.stopped.load(Ordering::Acquire) {
            return Err(controller_error("duplex agent stopped"));
        }
        // 引擎按设备缓存调度策略。保留在途轮次的策略，工具授权和执行仍按各轮快照隔离。
        let mut names = turn.cards.keys().cloned().collect::<HashSet<_>>();
        for active in lock(&self.ports.active).inputs.values() {
            names.extend(active.cards.keys().cloned());
        }
        if catalog.as_ref() != Some(&names) {
            *catalog = None;
            lock(&self.ports.policy_names).clone_from(&names);
            let receipt = self.engine.refresh_capabilities("local", "local").await;
            if receipt.status != "APPLIED" {
                return Err(controller_error(receipt.reason));
            }
            *catalog = Some(names);
        }
        let scope = self.scope(session_id);
        if self.ports.config.session_checkpoint {
            self.ports
                .checkpoints
                .bind(&scope, host)
                .map_err(controller_error)?;
        }
        let session = self
            .engine
            .begin_session(scope, Attributes::new())
            .map_err(controller_error)?;
        lock(&self.ports.active)
            .inputs
            .insert(turn.id.clone(), turn.clone());
        // 首句也先判定拒识，避免把噪声和内部拒识标记提交到会话历史。
        let completion = if turn.voice.is_none() {
            turn.post(&session)
        } else {
            turn.clone().review_and_post(session).boxed()
        };
        Ok(RunningInput {
            turn,
            ports: self.ports.clone(),
            completion,
            finished: false,
        })
    }

    /// 取消该会话的输入并清除历史，再次使用相同 ID 会创建新一代会话。
    /// 清除检查点失败时记录警告。需要确认清理结果时使用 [Self::try_release_session]。
    pub async fn release_session(&self, id: &str) {
        if let Err(error) = self.try_release_session(id).await {
            log::warn!("duplex session release failed: {}", error.message());
        }
    }

    /// 取消该会话并清除绑定的双工检查点。不会清除普通 Agent 的同名会话。
    ///
    /// # Errors
    /// 会话标识为空、其他实例正在写入或检查点删除失败时返回错误。
    pub async fn try_release_session(&self, id: &str) -> Result<(), BaseError> {
        if id.trim().is_empty() {
            return Err(controller_error("session ID is required"));
        }
        let _guard = self.ports.catalog.lock().await;
        let turns = lock(&self.ports.active)
            .inputs
            .values()
            .filter(|t| t.session_id == id)
            .cloned()
            .collect::<Vec<_>>();
        for t in turns {
            t.cancel("session released");
        }
        let scope = self.scope(id);
        self.engine.release_scope(&scope).await;
        if self.ports.config.session_checkpoint {
            self.ports.checkpoints.clear(&scope).await?;
        }
        Ok(())
    }

    /// 停止引擎，取消仍在执行的输入，尝试保存已经提交的历史并释放写入权。
    pub async fn stop(&self) {
        let _guard = self.ports.catalog.lock().await;
        self.ports.stopped.store(true, Ordering::Release);
        self.engine.stop("CANCEL").await;
        self.ports.checkpoints.stop().await;
    }

    #[cfg(test)]
    pub(crate) async fn voice_messages(&self, id: &str) -> Vec<BaseMessage> {
        let session = self
            .engine
            .open_session(self.scope(id), Attributes::new())
            .await
            .unwrap();
        session
            .evaluate(|rows| async move { Ok(context::voice_messages(&rows, &rows)) })
            .await
            .unwrap()
    }
}
