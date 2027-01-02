//! 端侧 Agent 只负责转换模型、工具和语音输入。调度、历史和终态由 SessionEngine 管理。
use super::{
    react::ReactRuntimeConfig,
    session::*,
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
use futures::FutureExt;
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
mod duplex_stream;
mod inference;
mod invocation;
mod local_tools;
mod ports;
mod session_output;
mod tools;

pub use duplex_stream::{DuplexStream, StreamFrame};
pub use invocation::BoundInput;
use invocation::Delivery;
use invocation::{InputPorts, LocalReply};
use ports::Ports;
pub use session_output::{Endpoint, SessionObserver, SessionOutput};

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

/// 面向端侧 Java 和 Rust Runner 的单智能体双工入口。
#[derive(Clone)]
pub struct DuplexReActAgent {
    card: AgentCard,
    ports: Option<Arc<Ports>>,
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
        let (ports, bindings) = Ports::create(card.id().to_owned(), config, client);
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
            race: vec![context::REJECTOR.into()],
        };
        *lock(&ports.initial) = Some(definition.clone());
        Self::assemble(
            card,
            Some(ports),
            definition,
            bindings,
            ReceiptBoundary::AfterFollowUps,
            None,
        )
        .map_err(controller_error)
    }

    /// 宿主自备模型、工具、上下文及输出端口。SA 与 DA 都通过 open_session 使用，
    /// DA 还须提供委派回复端口。单次控制器调用和本地工具注册使用 new 创建的实例。
    ///
    /// # Errors
    /// 定义、工具、匹配器或 DA 回复通道不符合约束时返回错误。
    pub fn for_sessions(definition: Definition, bindings: Bindings) -> PortResult<Arc<Self>> {
        Self::for_sessions_with_options(definition, bindings, ReceiptBoundary::Commit, None)
    }

    /// 与 [Self::for_sessions] 共享同一引擎。按实例绑定回执边界和可选的诊断回调。
    /// 诊断事件可能包含对话内容，回调须快速返回且不可重入会话。
    ///
    /// # Errors
    /// 配置、工具、匹配器或回复通道不满足定义时返回错误。
    pub fn for_sessions_with_options(
        definition: Definition,
        bindings: Bindings,
        boundary: ReceiptBoundary,
        diagnostics: Option<SessionDiagnostics>,
    ) -> PortResult<Arc<Self>> {
        let id = &definition.agent_id;
        let card = AgentCard::new(id, id, "");
        Self::assemble(card, None, definition, bindings, boundary, diagnostics)
    }

    fn assemble(
        card: AgentCard,
        ports: Option<Arc<Ports>>,
        definition: Definition,
        bindings: Bindings,
        boundary: ReceiptBoundary,
        diagnostics: Option<SessionDiagnostics>,
    ) -> PortResult<Arc<Self>> {
        let state = Arc::new(base::AgentState::new(
            card.id(),
            ports.as_ref().map(|p| &p.config),
        ));
        let engine =
            SessionEngine::start_with_options(definition, bindings, boundary, diagnostics)?;
        Ok(Arc::new(Self {
            card,
            ports,
            engine,
            state,
        }))
    }

    /// 为持续会话刷新指定租户的能力快照。失败原因由回执携带。
    pub async fn refresh_capabilities(&self, tenant: &str, source: &str) -> Receipt {
        self.engine.refresh_capabilities(tenant, source).await
    }

    /// 更新外部装配的定义。已有会话沿用打开时的快照，本地实例由装配方法配置。
    pub fn reload_definition(&self, definition: Definition) -> Receipt {
        if self.ports.is_some() {
            return Receipt::new(definition.agent_id, "REJECTED", "local agent", 0);
        }
        self.engine.reload_definition(definition)
    }

    fn local_ports(&self) -> Result<&Arc<Ports>, BaseError> {
        self.ports
            .as_ref()
            .ok_or_else(|| controller_error("use open_session with host bindings"))
    }

    /// 在首次打开本地会话前绑定实例专用的检查点并启用历史恢复。不会改变进程默认存储。
    /// 模型与匹配器读取窗口时，texts 可为用户消息返回迟到的转写。None 或空白沿用原文。
    /// 回调可被并发调用，不应阻塞或重入本会话。检查点始终存储原始用户消息。
    ///
    /// # Errors
    /// 宿主自行装配端口、实例已启动或已停止时返回错误。
    pub fn with_history_store(
        &self,
        store: crate::store::checkpoint::SharedCheckpointer,
        texts: impl Fn(&Scope, &Message) -> PortResult<Option<String>> + Send + Sync + 'static,
    ) -> Result<&Self, BaseError> {
        let ports = self.local_ports()?;
        if ports.stopped.load(Ordering::Acquire) {
            return Err(controller_error("duplex agent stopped"));
        }
        ports.checkpoints.configure(store, Arc::new(texts))?;
        Ok(self)
    }

    /// 在首次打开本地会话前配置合并窗口，单位为毫秒。窗口已固定时返回 false。
    ///
    /// # Errors
    /// 非本地实例、配置无效或引擎已关闭时返回错误。
    pub fn configure_window(&self, wait_ms: u64, extend_ms: u64) -> Result<bool, BaseError> {
        self.configure_window_with_progress(wait_ms, extend_ms, true)
    }

    /// 首次打开本地会话前绑定窗口（毫秒）和超时进度策略。已绑定时返回 false。
    /// 关闭超时进度后，窗口仍按时结算已完成的工具组，未完成的组等真实回执。
    ///
    /// # Errors
    /// 非本地实例、配置无效或引擎已关闭时返回错误。
    pub fn configure_window_with_progress(
        &self,
        wait_ms: u64,
        extend_ms: u64,
        timeout_settle: bool,
    ) -> Result<bool, BaseError> {
        let ports = self.local_ports()?;
        if ports.stopped.load(Ordering::Acquire) {
            return Err(controller_error("duplex agent stopped"));
        }
        let mut initial = lock(&ports.initial);
        let Some(mut next) = initial.clone() else {
            return Ok(false);
        };
        let mut json: Value = serde_json::from_str(&next.config_json).map_err(controller_error)?;
        json["mergeWaitMs"] = json!(wait_ms);
        json["mergeWindowExtendMs"] = json!(extend_ms);
        json["timeoutSettleEnabled"] = json!(timeout_settle);
        next.config_json = json.to_string();
        let receipt = self.engine.reload_definition(next);
        if receipt.status != "APPLIED" {
            return Err(controller_error(receipt.reason));
        }
        *initial = None;
        Ok(true)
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
        lock(&self.local_ports()?.tools).insert(card.name().to_owned(), card);
        Ok(())
    }

    pub(crate) fn scope(&self, id: &str) -> Scope {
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
        let scope = self.scope(host.get_session_id());
        let session = self.open_local(scope, Attributes::new(), host).await?;
        let binding = self.bind_input(
            &session,
            inputs,
            host,
            None,
            hooks,
            stream.then(|| output.clone()),
        )?;
        let owner = Arc::downgrade(&binding.owner);
        let receipt = session.submit(binding.input());
        tokio::spawn(async move {
            let result = binding.finish(receipt).await;
            let payload = match result {
                Ok(answer) => {
                    ControllerOutputPayload::task_completion(vec![DataFrame::json(answer)])
                }
                Err(error) => ControllerOutputPayload::task_failed(error.message()),
            };
            let chunk = ControllerOutputChunk::new(0, payload).with_last_chunk();
            let _ = output.send(StreamFrame::Chunk(chunk)).await;
        });
        Ok(DuplexStream::new(owner, rx))
    }

    /// 打开或复用当前代的持续会话。宿主端口直接调用 Session::submit，
    /// 本地 Android 入口在投递前另绑定本次输入的工具、语音及输出观察者。
    ///
    /// # Errors
    /// 作用域不匹配、目录刷新失败、载入历史失败或实例关闭时返回错误。
    pub async fn open_session(&self, scope: Scope, context: Attributes) -> PortResult<Session> {
        if self.ports.is_none() {
            return self.engine.open_session(scope, context).await;
        }
        if scope != self.scope(&scope.session_id) {
            return Err(PortError::invalid("unexpected local scope"));
        }
        let host =
            crate::session::create_agent_session(Some(&scope.session_id), Some(self.card.id()));
        self.open_local(scope, context, &host)
            .await
            .map_err(|e| PortError::invalid(e.to_string()))
    }

    fn cards(&self, ports: &Ports) -> BTreeMap<String, ToolCard> {
        let mut cards = lock(&ports.tools).clone();
        for card in self.state.abilities.tool_cards() {
            cards.insert(card.name().to_owned(), card.clone());
        }
        cards
    }

    async fn open_local(
        &self,
        scope: Scope,
        context: Attributes,
        host: &HostSession,
    ) -> Result<Session, BaseError> {
        let ports = self.local_ports()?;
        if scope.session_id.trim().is_empty() {
            return Err(controller_error("session ID is required"));
        }
        let mut catalog = ports.catalog.lock().await;
        if ports.stopped.load(Ordering::Acquire) {
            return Err(controller_error("duplex agent stopped"));
        }
        ports.checkpoints.start();
        lock(&ports.initial).take();
        // 工具授权按绑定时的快照隔离。刷新目录时保留仍有在途工作的工具名。
        let mut names: HashSet<_> = self.cards(ports).into_keys().collect();
        ports.include_active_tools(&mut names);
        if catalog.as_ref() != Some(&names) {
            *catalog = None;
            lock(&ports.policy_names).clone_from(&names);
            let receipt = self.engine.refresh_capabilities("local", "local").await;
            if receipt.status != "APPLIED" {
                return Err(controller_error(receipt.reason));
            }
            *catalog = Some(names);
        }
        if ports.checkpoints.enabled(ports.config.session_checkpoint) {
            ports
                .checkpoints
                .bind(&scope, host)
                .map_err(controller_error)?;
        }
        let session = self
            .engine
            .begin_session(scope, context)
            .map_err(controller_error)?;
        drop(catalog);
        session.ready().await.map_err(controller_error)?;
        Ok(session)
    }

    pub(crate) fn bind(
        &self,
        session: &Session,
        inputs: Value,
        host: &HostSession,
        observer: Option<Delivery>,
    ) -> Result<BoundInput, BaseError> {
        if !session.belongs_to(&self.engine, &self.scope(host.get_session_id())) {
            return Err(controller_error("foreign or closed local session"));
        }
        self.bind_input(session, inputs, host, observer, None, None)
    }

    fn bind_input(
        &self,
        session: &Session,
        inputs: Value,
        host: &HostSession,
        observer: Option<Delivery>,
        hooks: Option<Arc<base::Invocation>>,
        output: Option<mpsc::Sender<StreamFrame>>,
    ) -> Result<BoundInput, BaseError> {
        let ports = self.local_ports()?;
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
        let cancelled = CancellationToken::new();
        let reply = Arc::new(LocalReply {
            observer,
            output,
            seq: AtomicU32::new(0),
            answer: Mutex::default(),
            interrupted: AtomicBool::new(false),
            rejected_by: OnceLock::new(),
            cancelled: cancelled.clone(),
        });
        let owner = Arc::new(InputPorts {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: session_id.to_owned(),
            state: self.state.clone(),
            cards: self.cards(ports),
            hooks,
            host_turn_id: turn_id,
            voice,
            voice_plan: Default::default(),
            accepted: Default::default(),
            serial_tools: Default::default(),
            session: session.clone(),
            cancelled,
            endpoint: Arc::new(Endpoint::new(reply.clone())),
            reply,
        });
        ports.attach(owner.clone());
        Ok(BoundInput {
            owner,
            ports: ports.clone(),
            query,
            finished: AtomicBool::new(false),
            claimed: AtomicBool::new(false),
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
        let ports = self.local_ports()?;
        let _guard = ports.catalog.lock().await;
        ports.cancel_session(id);
        let scope = self.scope(id);
        self.engine.release_scope(&scope).await;
        if ports.checkpoints.enabled(ports.config.session_checkpoint) {
            ports.checkpoints.clear(&scope).await?;
        }
        Ok(())
    }

    /// 停止引擎，取消仍在执行的输入，尝试保存已经提交的历史并释放写入权。
    pub async fn stop(&self) {
        self.stop_sessions("CANCEL").await;
    }

    /// 以 CANCEL 或 DRAIN 关闭会话引擎，返回物理收尾回执。未识别的模式不会关闭引擎。
    pub async fn stop_sessions(&self, mode: &str) -> Receipt {
        let Some(ports) = &self.ports else {
            return self.engine.stop(mode).await;
        };
        if !matches!(mode, "CANCEL" | "DRAIN") {
            return self.engine.stop(mode).await;
        }
        let _guard = ports.catalog.lock().await;
        ports.checkpoints.start();
        ports.stopped.store(true, Ordering::Release);
        let receipt = self.engine.stop(mode).await;
        ports.checkpoints.stop().await;
        receipt
    }

    #[cfg(test)]
    pub(crate) async fn voice_messages(&self, id: &str) -> Vec<BaseMessage> {
        let session = self
            .engine
            .open_session(self.scope(id), Attributes::new())
            .await
            .unwrap();
        let rows = session.history().await;
        context::voice_messages(&rows, &rows)
    }
}
