//! 统一 Agent 入口只负责单次调用的边界。会话、轮次提交、打断和历史仍由同一个引擎管理。
use super::*;
use crate::agent_base::{
    ability::BaseAbilityManager,
    agent_callback_manager::{AgentCallback, AgentCallbackManager},
    base_agent::{AgentFactory, BaseAgent},
    prompt_builder::{PromptSection, SystemPromptBuilder},
    rail::{
        resources::RailResourceRegistry, AgentCallbackContext, AgentCallbackEvent as Event,
        AgentRail, AgentRef, InvocationContext,
    },
};
use crate::session::session::create_agent_session;
use futures::{Stream, StreamExt};
use std::pin::Pin;

pub(super) struct AgentState {
    pub(super) abilities: BaseAbilityManager,
    pub(super) prompts: SystemPromptBuilder,
    callbacks: AgentCallbackManager,
    resources: RailResourceRegistry,
}

impl AgentState {
    pub(super) fn new(id: &str, config: Option<&ReactRuntimeConfig>) -> Self {
        let mode = config
            .map(|config| config.react.prompt_mode.as_str())
            .unwrap_or_default();
        let mut prompts = SystemPromptBuilder::with_language_mode("", mode);
        if let Some(config) = config.filter(|config| !config.prompt.is_empty()) {
            prompts.add_section(PromptSection::single(
                prompts.language(),
                "identity",
                &config.prompt,
                0,
            ));
        }
        Self {
            abilities: BaseAbilityManager::new(),
            prompts,
            callbacks: AgentCallbackManager::new(id),
            resources: RailResourceRegistry::default(),
        }
    }
}

impl Clone for AgentState {
    fn clone(&self) -> Self {
        Self {
            abilities: self.abilities.clone(),
            prompts: self.prompts.clone(),
            callbacks: self.callbacks.snapshot(),
            resources: self.resources.clone(),
        }
    }
}

impl AgentRef for DuplexReActAgent {
    fn as_base_agent(&self) -> Option<&dyn BaseAgent> {
        Some(self)
    }
}

impl DuplexReActAgent {
    /// 创建可注册到统一资源管理器的工厂。先配置工具、提示词和 Rail，再创建工厂。
    ///
    /// 句柄共享会话引擎及端侧工具。通过 BaseAgent 修改配置时按写时复制隔离，
    /// 不改变已注册工厂和在途轮次。相同会话 ID 复用历史，不同 ID 可并行调用。
    pub fn agent_factory(&self) -> AgentFactory {
        let template = self.clone();
        Arc::new(move || Box::new(template.clone()))
    }

    /// 按注册前取得的 Rail 对象地址卸载，并恢复被覆盖的工具和提示词。
    ///
    /// # Errors
    /// Rail 仍被其他快照使用或排空异步工作失败时，保留原注册并返回错误。
    pub async fn unregister_rail_by_key(&mut self, key: usize) -> Result<(), BaseError> {
        if !self.state.callbacks.drain_rail_by_key(key).await? {
            return Ok(());
        }
        let state = Arc::make_mut(&mut self.state);
        let mut rail = state
            .callbacks
            .unregister_rail_by_key(key)
            .ok_or_else(|| controller_error("rail is still shared by another agent handle"))?;
        rail.uninit(self);
        let state = Arc::make_mut(&mut self.state);
        state
            .resources
            .restore(key, &mut state.abilities, &mut state.prompts);
        Ok(())
    }

    fn frames(
        self,
        inputs: Value,
        session: Option<HostSession>,
        streaming: bool,
    ) -> impl Stream<Item = Result<OutputSchema, BaseError>> + Send {
        async_stream::stream! {
            let session = session.unwrap_or_else(|| {
                let id = inputs.get("conversation_id").and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty());
                create_agent_session(id, Some(self.card.id()))
            });
            let invocation = Arc::new(Invocation::new(self, session, &inputs));
            let mut index = 0;
            let result = match invocation.submit(inputs, streaming).await {
                Err(error) => Err(error),
                Ok(Submission::Finished(result)) => Ok(result),
                Ok(Submission::Running(mut stream)) => loop {
                    match stream.next_frame().await {
                        Ok(Some(StreamFrame::Raw(frame))) => {
                            index = frame.index.saturating_add(1);
                            yield Ok(frame);
                        }
                        Ok(Some(StreamFrame::Chunk(chunk))) => break terminal(chunk),
                        Ok(None) => break Err(controller_error("missing terminal frame")),
                        Err(error) => break Err(error),
                    }
                },
            };
            yield invocation.finish(result).await.map(|payload| {
                let kind = payload.get("result_type").and_then(Value::as_str).unwrap_or("answer").to_owned();
                OutputSchema::new(&kind, index, payload)
            });
        }
    }
}

enum Submission {
    Finished(Value),
    Running(DuplexStream),
}

fn terminal(chunk: ControllerOutputChunk) -> Result<Value, BaseError> {
    let payload = chunk.controller_payload;
    match (payload.type_.as_str(), payload.data.into_iter().next()) {
        ("task_completion", Some(DataFrame::Json { data })) => Ok(data),
        ("task_failed", Some(DataFrame::Text { text })) => Err(controller_error(text)),
        _ => Err(controller_error("unexpected duplex terminal frame")),
    }
}

/// 每轮独立保存调用元数据，模型与工具回调不持有会话目录锁。
pub(super) struct Invocation {
    agent: DuplexReActAgent,
    session: HostSession,
    state: Mutex<CallbackState>,
}

#[derive(Default)]
struct CallbackState {
    metadata: InvocationContext,
    extra: HashMap<String, Value>,
    invocation_state: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

impl Invocation {
    fn new(agent: DuplexReActAgent, session: HostSession, inputs: &Value) -> Self {
        let mut metadata = InvocationContext::default();
        metadata.query = inputs
            .as_str()
            .or_else(|| inputs.get("query").and_then(Value::as_str))
            .map(str::to_owned);
        metadata.query_payload = Some(inputs.clone());
        metadata.conversation_id = Some(session.get_session_id().to_owned());
        Self {
            agent,
            session,
            state: Mutex::new(CallbackState {
                metadata,
                ..Default::default()
            }),
        }
    }

    pub(super) fn context(&self, inputs: Value) -> AgentCallbackContext<'_> {
        let state = lock(&self.state);
        AgentCallbackContext {
            agent: Some(&self.agent),
            invocation: state.metadata.clone(),
            invocation_state: state.invocation_state.clone(),
            extra: state.extra.clone(),
            config: Some(self.agent.get_config()),
            inputs,
            ..Default::default()
        }
    }

    pub(super) fn observes(&self, events: &[Event]) -> bool {
        events
            .iter()
            .any(|e| self.agent.state.callbacks.has_hooks(*e))
    }

    pub(super) async fn fire(
        &self,
        event: Event,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        let result = ctx
            .fire_checked(event, Some(&self.agent.state.callbacks))
            .await;
        // 模型与工具分别在引擎工作任务上执行，回调扩展只在本轮内传递。
        let mut state = lock(&self.state);
        state.metadata.clone_from(&ctx.invocation);
        state.extra.clone_from(&ctx.extra);
        state.invocation_state.clone_from(&ctx.invocation_state);
        result
    }

    async fn submit(
        self: &Arc<Self>,
        mut inputs: Value,
        streaming: bool,
    ) -> Result<Submission, BaseError> {
        if inputs.is_string() {
            inputs = json!({"query": inputs});
        }
        if self.observes(&[Event::BeforeInvoke]) {
            let mut ctx = self.context(Value::Null);
            ctx.inputs = json!({
                "query": ctx.invocation.query, "query_payload": ctx.invocation.query_payload,
                "conversation_id": ctx.invocation.conversation_id, "result": null,
            });
            self.fire(Event::BeforeInvoke, &mut ctx).await?;
            if let Some(forced) = ctx.consume_force_finish() {
                return Ok(Submission::Finished(forced.result));
            }
            if let Some(query) = ctx.inputs.get("query").and_then(Value::as_str) {
                if inputs.is_object() {
                    inputs["query"] = json!(query);
                }
                lock(&self.state).metadata.query = Some(query.to_owned());
            }
        }
        let stream = self
            .agent
            .start(inputs, &self.session, streaming, Some(self.clone()))
            .await?;
        Ok(Submission::Running(stream))
    }

    async fn finish(&self, result: Result<Value, BaseError>) -> Result<Value, BaseError> {
        if !self.observes(&[Event::AfterInvoke, Event::InvokeCompleted]) {
            return result;
        }
        let mut ctx = self.context(json!({"result": result.as_ref().ok()}));
        ctx.exception = result.as_ref().err().map(ToString::to_string);
        let after = self.fire(Event::AfterInvoke, &mut ctx).await;
        let result = result.map(|value| {
            ctx.consume_force_finish()
                .map(|f| f.result)
                .or_else(|| ctx.inputs.get("result").cloned())
                .unwrap_or(value)
        });
        ctx.inputs = json!({"result": result.as_ref().ok()});
        let completed = self.fire(Event::InvokeCompleted, &mut ctx).await;
        let value = result?;
        after?;
        completed?;
        Ok(value)
    }
}

#[async_trait]
impl BaseAgent for DuplexReActAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }

    fn ability_manager(&self) -> &BaseAbilityManager {
        &self.state.abilities
    }

    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        &mut Arc::make_mut(&mut self.state).abilities
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.state.prompts
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut Arc::make_mut(&mut self.state).prompts
    }

    fn get_config(&self) -> Value {
        let Some(ports) = &self.ports else {
            return json!({"agent_id": self.card.id(), "sessions": true});
        };
        let config = &ports.config;
        json!({
            "model_name":config.react.model_name,
            "max_iterations":config.react.max_iterations.max(1),
            "streaming":config.streaming,
            "system_prompt":self.state.prompts.get_section("identity")
                .map(|s| s.render(self.state.prompts.language())).unwrap_or_default(),
        })
    }

    async fn configure(&mut self, config: Value) -> Result<(), BaseError> {
        let fields = config
            .as_object()
            .ok_or_else(|| controller_error("expected config object"))?;
        let current = self.get_config();
        for (key, value) in fields {
            if key != "system_prompt" && current.get(key) != Some(value) {
                return Err(controller_error(format!(
                    "cannot change {key} on a running engine"
                )));
            }
        }
        if let Some(prompt) = fields.get("system_prompt") {
            let prompt = prompt
                .as_str()
                .ok_or_else(|| controller_error("system_prompt must be a string"))?;
            let prompts = self.prompt_builder_mut();
            prompts.add_section(PromptSection::single(
                prompts.language(),
                "identity",
                prompt,
                0,
            ));
        }
        Ok(())
    }

    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        &self.state.callbacks
    }

    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        &mut Arc::make_mut(&mut self.state).callbacks
    }

    fn register_callback(&mut self, event: Event, callback: Arc<dyn AgentCallback>, priority: i32) {
        self.agent_callback_manager_mut()
            .register_callback(event, callback, priority);
    }

    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: Event,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.state.callbacks.execute(event, ctx))
    }

    async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        let key = rail.as_ref() as *const dyn AgentRail as *const () as usize;
        rail.init(self);
        let state = Arc::make_mut(&mut self.state);
        state
            .resources
            .register(key, rail.as_ref(), &mut state.abilities, &mut state.prompts);
        state.callbacks.register_rail(rail);
        Ok(())
    }

    async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        self.unregister_rail_by_key(rail as *const dyn AgentRail as *const () as usize)
            .await
    }

    async fn invoke(
        &mut self,
        inputs: Value,
        session: Option<HostSession>,
    ) -> Result<Value, BaseError> {
        let stream = self.clone().frames(inputs, session, false);
        futures::pin_mut!(stream);
        let frame = stream
            .next()
            .await
            .ok_or_else(|| controller_error("missing agent result"))??;
        Ok(frame.payload)
    }

    fn stream(
        self: Box<Self>,
        inputs: Value,
        session: Option<HostSession>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        Box::pin((*self).frames(inputs, session, true).map(|frame| {
            frame.unwrap_or_else(|error| {
                OutputSchema::new(
                    "error",
                    0,
                    json!({"result_type":"error","output":error.message()}),
                )
            })
        }))
    }
}
