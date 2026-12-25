//! 旧控制器协议到会话端口的适配。只保存宿主资源和输出归属，轮次与工具状态由 SessionEngine 持有。
use super::{
    base::{
        duplex_controller_config::DuplexControllerConfig,
        duplex_controller_parallel_support as parallel,
    },
    duplex_react_agent::{DuplexReActAgent, TEAM_TURN_ID_STATE_KEY},
    matcher::{matcher_query_utils::MatcherQueryUtils, MatchContext},
    react::{
        react_loop::ReactLoop,
        react_task_executor::ReActTaskExecutor,
        reactloop::{
            react_context_write_support as history, react_force_finish_support as finish,
            react_gated_tool_support as gate, react_loop_stream_support as stream,
            react_loop_utils as utils, react_model_invoke as model, react_tool_invoke as tools,
        },
    },
    scheduler::duplex_task_executor::DuplexTaskExecutor,
    schema::react_round_context as rrc,
    session::*,
    stream::{
        agent_stream_event_emitter::AgentStreamEventEmitter,
        agent_stream_session_support as support,
    },
    voice::registry::{self as voice, VoiceTurnContext},
};
use crate::{
    agent_base::{
        ability::AbilityManager,
        base_agent::BaseAgent,
        rail::{AgentCallbackContext, AgentRef},
    },
    common::exception::{build_error, BaseError, StatusCode},
    context::{concurrent_context_engine as concurrent, model_context::ModelContext},
    controller::{
        modules::event_handler::EventHandler,
        schema::{
            controller_output::{ControllerOutputChunk, ControllerOutputPayload},
            data_frame::DataFrame,
            event::InputEvent,
        },
        task::{Task, TaskStatus},
    },
    models::{message::BaseMessage, tool_call::ToolCall},
    session::{agent_session::TaskScopedAgentSessionApi, stream::OutputSchema},
};
use async_trait::async_trait;
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    panic::AssertUnwindSafe,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard, Weak,
    },
    time::Duration,
};

mod context;
mod generator;
pub(super) use generator::Delivery;
mod ports;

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
fn host_call(call: &Call) -> ToolCall {
    ToolCall::new(&call.call_id, &call.name, &call.arguments_json)
}
fn plan(mut calls: Vec<ToolCall>) -> Vec<Call> {
    utils::ensure_tool_call_ids(&mut calls);
    calls
        .into_iter()
        .filter(|c| !c.name.trim().is_empty())
        .map(|c| Call {
            call_id: c.id.unwrap_or_default(),
            name: c.name,
            arguments_json: c.arguments,
        })
        .collect()
}

struct Turn {
    task: Task,
    inputs: Value,
    query: String,
    turn_id: String,
    host: Arc<TaskScopedAgentSessionApi>,
    parallel: bool,
    serial_tools: Option<tokio::sync::Mutex<()>>,
    emitter: Option<Arc<AgentStreamEventEmitter>>,
    voice: Option<Arc<VoiceTurnContext>>,
    voice_plan: std::sync::OnceLock<Vec<ToolCall>>,
    candidate: std::sync::OnceLock<Answer>,
    session: Mutex<Option<Session>>,
    cancelled: AtomicBool,
    seq: AtomicU32,
    iteration: AtomicU32,
    outcome: Mutex<Outcome>,
}

#[derive(Default)]
struct Outcome {
    text: String,
    forced: Option<Value>,
}

impl Turn {
    fn id(&self) -> &str {
        &self.task.task_id
    }
    fn cancel(&self, reason: &str) -> bool {
        if self.cancelled.swap(true, Ordering::AcqRel) {
            return false;
        }
        if let Some(session) = lock(&self.session).as_ref() {
            session.cancel_turn(self.id(), reason);
        }
        true
    }
    fn post(&self, session: &Session) -> BoxFuture<'static, PortResult<Receipt>> {
        let mut binding = lock(&self.session);
        if self.cancelled.load(Ordering::Acquire) {
            let receipt = Receipt::new(self.id(), "CANCELLED", "cancelled before submit", 0);
            return futures::future::ready(Ok(receipt)).boxed();
        }
        *binding = Some(session.clone());
        let request = Input {
            input_id: self.id().into(),
            text: self.query.clone(),
            reply_to: None,
            remaining: Duration::from_secs(300),
            attributes: Attributes::new(),
        };
        let (submitted, done) = session.submit_controller(request);
        async move {
            let receipt = submitted.completed().await;
            if receipt.status == "COMMITTED" {
                done.await
                    .map_err(|_| PortError::invalid("session closed before final output"))??;
            }
            Ok(receipt)
        }
        .boxed()
    }

    // 语音重叠时在只读快照上判断新输入，仍与正式会话共享匹配器、护栏和模型并发额度。
    async fn decide_interruption(
        self: Arc<Self>,
        agent: Agent,
        session: Session,
        scope: Scope,
        previous: Vec<Weak<Turn>>,
    ) -> PortResult<Receipt> {
        session.ready().await?;
        let scope = context::candidate_scope(scope, self.id());
        let review = agent.begin_session(scope, Attributes::new())?;
        let result = self.post(&review).await;
        review.release("voice decision").await;
        let receipt = result?;
        if receipt.status != "COMMITTED" || self.cancelled.load(Ordering::Acquire) {
            return Ok(receipt);
        }
        let answer = self
            .candidate
            .get()
            .ok_or_else(|| PortError::invalid("missing voice decision"))?;
        if answer.text == voice::VOICE_REJECT_SENTINEL {
            lock(&self.outcome).text.clone_from(&answer.text);
            return Ok(receipt);
        }
        // 只有 FC 或匹配器接受后才能打断旧推理。已经提交的工具仍由原轮次处理。
        for old in previous.iter().filter_map(Weak::upgrade) {
            if old.voice_plan.get().is_none() {
                old.cancel("accepted voice interruption");
            } else if let Some(voice) = &old.voice {
                voice.hand_off_answer();
            }
        }
        self.post(&session).await
    }

    async fn scoped<T>(&self, work: impl Future<Output = T>) -> T {
        rrc::bind_task_scope(Some(self.task.task_id.clone()), async {
            rrc::set_task_scoped_session(self.host.clone());
            if let Some(emitter) = &self.emitter {
                rrc::set_stream_event_emitter(emitter.clone());
            }
            work.await
        })
        .await
    }
    fn context<'a>(
        &'a self,
        owner: &'a DuplexReActAgent,
        ctx: &'a ModelContext,
    ) -> AgentCallbackContext<'a> {
        let mut callback = utils::build_callback_context(
            Some(owner as &dyn AgentRef),
            owner.runtime_config().react_config(),
            self.host.get_inner(),
            ctx,
        );
        callback
            .extra
            .insert(rrc::CONTEXT_ENGINE_EXTRA_KEY.into(), Value::Null);
        gate::copy_gate_meta_from_inputs(&mut callback, &self.inputs);
        callback
    }
    async fn write(&self, frame: OutputSchema) -> Result<(), BaseError> {
        self.host
            .write_stream_for_task(self.parallel.then_some(self.id()), frame)
            .await
    }
    async fn finish(&self, owner: &DuplexReActAgent, receipt: Receipt) {
        let outcome = std::mem::take(&mut *lock(&self.outcome));
        let cancelled = self.cancelled.load(Ordering::Acquire) || receipt.status == "CANCELLED";
        let mut failure = (!cancelled && receipt.status != "COMMITTED").then(|| {
            if receipt.reason.is_empty() {
                receipt.status.clone()
            } else {
                receipt.reason.clone()
            }
        });
        let mut result = if let Some(reason) = failure.as_ref() {
            json!({"error":true,"message":reason,"result_type":"error","output":""})
        } else if cancelled {
            json!({"result_type":"cancelled","output":""})
        } else {
            outcome
                .forced
                .unwrap_or_else(|| utils::build_result("answer", &outcome.text))
        };
        if let Some(ctx) =
            concurrent::get_context(&owner.context_engine(), &self.task.session_id).await
        {
            let mut callback = self.context(owner, &ctx);
            callback.inputs = json!({"query":self.query,"conversation_id":self.task.session_id});
            let after = ReactLoop::fire_after_invoke(Some(owner), &mut callback, Some(&result));
            match AssertUnwindSafe(after).catch_unwind().await {
                Ok(Some(updated)) => result = updated,
                Ok(None) => {}
                Err(_) => {
                    let message = "after_invoke callback failed";
                    failure.get_or_insert_with(|| message.into());
                    result =
                        json!({"error":true,"message":message,"result_type":"error","output":""});
                }
            }
            stream::emit_terminal_outcome(&callback, self.emitter.as_deref(), result.clone());
        }
        let status = if cancelled {
            TaskStatus::Canceled
        } else if failure.is_some() {
            TaskStatus::Failed
        } else {
            TaskStatus::Completed
        };
        owner
            .controller()
            .task_manager()
            .update_task_status(self.id(), status, failure.as_deref())
            .await;
        let streamed = self.seq.load(Ordering::Acquire) > 0;
        let body = super::react::react_task_executor::streaming_completion_payload(
            &result,
            support::has_output_stream(self.host.get_inner()),
            streamed,
        );
        let payload = if let Some(reason) = failure {
            ControllerOutputPayload::task_failed(&reason)
        } else {
            ControllerOutputPayload::task_completion(vec![DataFrame::json(body)])
        };
        let mut chunk = ControllerOutputChunk::new(0, payload).with_last_chunk();
        parallel::stamp_task_id(&mut chunk, self.id());
        let _ = self.write(chunk.to_output_schema()).await;
        if !self.parallel {
            let end =
                ControllerOutputChunk::new(1, ControllerOutputPayload::all_tasks_processed(""))
                    .with_last_chunk();
            let _ = self.write(end.to_output_schema()).await;
        }
    }
}

#[derive(Default)]
struct Active {
    inputs: HashMap<String, Arc<Turn>>,
    groups: HashMap<String, Weak<Turn>>,
}
struct Ports {
    owner: Weak<DuplexReActAgent>,
    active: Mutex<Active>,
}
impl Ports {
    fn owner(&self) -> PortResult<Arc<DuplexReActAgent>> {
        self.owner
            .upgrade()
            .ok_or_else(|| PortError::invalid("agent released"))
    }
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

#[derive(Default)]
struct Runtime {
    engine: Option<Agent>,
    tool_names: Option<HashSet<String>>,
}

pub(super) struct SessionBridge {
    ports: Arc<Ports>,
    executor: Weak<dyn DuplexTaskExecutor>,
    router: Weak<dyn EventHandler>,
    runtime: tokio::sync::Mutex<Runtime>,
}
impl SessionBridge {
    pub(super) fn new(
        owner: Weak<DuplexReActAgent>,
        executor: Weak<dyn DuplexTaskExecutor>,
        router: Weak<dyn EventHandler>,
    ) -> Self {
        Self {
            ports: Arc::new(Ports {
                owner,
                active: Mutex::default(),
            }),
            executor,
            router,
            runtime: Default::default(),
        }
    }
    // 宿主显式替换的事件处理器或任务执行器必须继续得到原始控制器事件。
    pub(super) async fn native(&self, owner: &DuplexReActAgent) -> bool {
        let ctrl = owner.controller();
        let default_type = ctrl.config().default_task_type().to_owned();
        if default_type != ReActTaskExecutor::TASK_TYPE {
            let fallback = DuplexControllerConfig::fallback_default_task_type();
            if default_type != fallback
                || ctrl
                    .task_scheduler()
                    .executor_registry()
                    .get_executor(&default_type)
                    .await
                    .is_some()
            {
                return false;
            }
        }
        let executor = ctrl
            .task_scheduler()
            .executor_registry()
            .get_executor(ReActTaskExecutor::TASK_TYPE)
            .await;
        if !executor.is_some_and(|e| self.executor.ptr_eq(&Arc::downgrade(&e))) {
            return false;
        }
        let handler = ctrl.event_handler().lock().await.clone();
        handler.is_some_and(|h| self.router.ptr_eq(&Arc::downgrade(&h)))
    }

    fn create(&self, owner: &DuplexReActAgent) -> PortResult<Agent> {
        let ports = self.ports.clone();
        let mut bindings = Bindings::new(ports.clone(), ports.clone());
        bindings
            .executors
            .insert("controller".into(), ports.clone());
        bindings.hooks = ports.clone();
        bindings.matchers.insert(
            "registered".into(),
            Arc::new(ports::Registered {
                ports: ports.clone(),
                parallel: false,
            }),
        );
        bindings.matchers.insert(
            "parallel".into(),
            Arc::new(ports::Registered {
                ports: ports.clone(),
                parallel: true,
            }),
        );
        bindings.context_factory = Arc::new(move |scope, _| {
            if context::is_candidate(scope) {
                Arc::new(context::Candidate::new(scope, ports.clone()))
            } else {
                Arc::new(context::History::new(scope.clone(), ports.clone()))
            }
        });
        let config = owner.runtime_config().react_config();
        let definition = Definition {
            agent_id: owner.card().id().to_owned(),
            role: "SA".into(),
            config_json: json!({
                "maxIterations": config.max_iterations.max(1),
                "modelRetries": 0
            })
            .to_string(),
            pre: vec!["registered".into()],
            race: vec!["parallel".into()],
        };
        SessionEngine::start(definition, bindings)
    }

    fn scope(owner: &DuplexReActAgent, id: &str) -> Scope {
        Scope {
            tenant_id: "local".into(),
            device_id: "local".into(),
            agent_id: owner.card().id().into(),
            session_id: id.into(),
        }
    }

    async fn open(
        &self,
        state: &mut Runtime,
        owner: &DuplexReActAgent,
        id: &str,
    ) -> PortResult<(Agent, Session)> {
        let scope = Self::scope(owner, id);
        if state.engine.is_none() {
            state.engine = Some(self.create(owner)?);
        }
        let agent = state.engine.as_ref().unwrap();
        let names: HashSet<_> = owner
            .duplex_ability_manager()
            .list_tool_info()
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        if state.tool_names.as_ref() != Some(&names) {
            let refreshed = agent
                .refresh_capabilities(&scope.tenant_id, "controller")
                .await;
            if refreshed.status != "APPLIED" {
                return Err(PortError::invalid(refreshed.reason));
            }
            state.tool_names = Some(names);
        }
        Ok((
            agent.clone(),
            agent.begin_session(scope, Attributes::new())?,
        ))
    }
    pub(super) async fn submit(
        self: &Arc<Self>,
        event: &InputEvent,
        host: Arc<TaskScopedAgentSessionApi>,
        stream_id: Option<&str>,
    ) -> Result<Option<String>, BaseError> {
        let owner = self.ports.owner().map_err(controller_error)?;
        if !self.native(&owner).await {
            return Ok(None);
        }
        let query = MatcherQueryUtils::extract_query(event)?;
        let inputs = event
            .input_data
            .iter()
            .find_map(|v| match v {
                DataFrame::Json { data } => Some(data.clone()),
                _ => None,
            })
            .unwrap_or_else(|| json!({"query":query}));
        let session_id = host.session_id().to_owned();
        let id = stream_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut task = Task::new(&session_id, &id, ReActTaskExecutor::TASK_TYPE)
            .with_inputs(event.input_data.clone());
        task.metadata = event.base.metadata.clone();
        task.status = TaskStatus::Working;
        let inner = host.get_inner();
        let turn_id = inner
            .get_state(TEAM_TURN_ID_STATE_KEY)
            .as_ref()
            .map(text)
            .unwrap_or_default();
        let voice = if inputs["voice"] == true {
            voice::current_turn(&session_id, &turn_id, &text(&inputs["utterance_id"]))
        } else {
            None
        };
        if inputs["voice"] == true && voice.is_none() {
            return Err(controller_error("missing voice turn binding"));
        }
        stream::prepare_llm_streaming_session(
            owner.runtime_config().is_llm_streaming(),
            Some(inner),
        );
        let emitter = AgentStreamEventEmitter::maybe_create(inner).map(Arc::new);
        let turn = Arc::new(Turn {
            task: task.clone(),
            inputs,
            query,
            turn_id,
            host,
            parallel: stream_id.is_some(),
            serial_tools: (!owner.is_parallel_tool_execution_enabled_shared())
                .then(tokio::sync::Mutex::default),
            emitter,
            voice,
            voice_plan: Default::default(),
            candidate: Default::default(),
            session: Mutex::default(),
            cancelled: AtomicBool::new(false),
            seq: AtomicU32::new(0),
            iteration: AtomicU32::new(0),
            outcome: Mutex::default(),
        });
        owner.controller().task_manager().add_task(task).await?;
        // 只在注册会话和写入邮箱时排序，不在持锁期间等待用户模型、工具或存储。
        let posted = {
            let mut runtime = self.runtime.lock().await;
            let previous = {
                let mut active = lock(&self.ports.active);
                let previous = active
                    .inputs
                    .values()
                    .filter(|other| {
                        turn.voice.is_some()
                            && other.voice.is_some()
                            && other.task.session_id == session_id
                            && !other.cancelled.load(Ordering::Acquire)
                    })
                    .map(Arc::downgrade)
                    .collect::<Vec<_>>();
                active.inputs.insert(id.clone(), turn.clone());
                previous
            };
            self.open(&mut runtime, &owner, &session_id)
                .await
                .map(|(agent, session)| {
                    if let Some(emitter) = &turn.emitter {
                        emitter.agent_start();
                    }
                    if previous.is_empty() {
                        // 正常请求先入邮箱再返回控制器，以维持并发提交顺序。
                        turn.post(&session)
                    } else {
                        turn.clone()
                            .decide_interruption(
                                agent,
                                session,
                                Self::scope(&owner, &session_id),
                                previous,
                            )
                            .boxed()
                    }
                })
        };
        let bridge = self.clone();
        let turn_id = id.clone();
        tokio::spawn(async move {
            let result = match posted {
                Ok(completion) => completion.await,
                Err(error) => Err(error),
            };
            let receipt = result.unwrap_or_else(|e| Receipt::new(&id, "FAILED", e.to_string(), 0));
            let finish = turn.scoped(turn.finish(&owner, receipt));
            if AssertUnwindSafe(finish).catch_unwind().await.is_err() {
                log::warn!("控制器完成回调异常，清理本轮资源");
            }
            bridge.ports.remove(&id);
        });
        Ok(Some(turn_id))
    }
    pub(super) fn cancel(&self, id: &str, reason: &str) -> bool {
        let turn = lock(&self.ports.active).inputs.get(id).cloned();
        turn.is_some_and(|t| t.cancel(reason))
    }
    pub(super) fn cancel_host_turn(&self, session: &str, id: &str) -> bool {
        let turns = lock(&self.ports.active)
            .inputs
            .values()
            .filter(|t| t.task.session_id == session && t.turn_id == id)
            .cloned()
            .collect::<Vec<_>>();
        for t in &turns {
            t.cancel("host cancelled");
        }
        !turns.is_empty()
    }
    pub(super) async fn release(&self, id: &str) {
        let state = self.runtime.lock().await;
        let pending: Vec<_> = lock(&self.ports.active)
            .inputs
            .values()
            .filter(|t| t.task.session_id == id && t.voice.is_some())
            .cloned()
            .collect();
        for turn in pending {
            turn.cancel("host released");
        }
        if let Ok(owner) = self.ports.owner() {
            if let Some(agent) = &state.engine {
                agent.release_scope(&Self::scope(&owner, id)).await;
            }
            concurrent::clear_context(&owner.context_engine(), id).await;
            super::ua::session_shared_context_buffer::clear_session(id);
        }
    }
    pub(super) async fn stop(&self) {
        let engine = std::mem::take(&mut *self.runtime.lock().await).engine;
        if let Some(engine) = engine {
            engine.stop("CANCEL").await;
        }
    }
}
