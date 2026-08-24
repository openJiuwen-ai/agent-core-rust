//! Intent recognizer.
//!
//! Mirrors `com.openjiuwen.core.controller.modules.IntentRecognizer`.
//! Recognizes user intent from input events by driving an LLM tool-calling
//! loop: the LLM is offered the [`IntentToolkits`] function schemas, each tool
//! call is dispatched into an [`Intent`], and the tool result is fed back as a
//! `ToolMessage` until the LLM stops calling tools.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::intent_toolkits::{IntentResult, IntentToolkits};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::InputEvent;
use crate::controller::schema::intent::Intent;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage, SystemMessage, UserMessage};
use crate::foundation::llm::model::Model;
use crate::foundation::tool::tool_info::ToolInfo;

/// Functional interface for obtaining a [`Model`] instance (mirrors java
/// `IntentRecognizer.ModelProvider`). Avoids a direct dependency on the runner.
///
/// `model_id` is the configured intent LLM id (`config.intent_llm_id`); `None`
/// means "use the provider's default model". Java passes the `AgentSessionApi`
/// session; rust passes `session_id` (the handler looks up the session via the
/// scheduler when needed).
#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn get_model(
        &self,
        model_id: Option<&str>,
        session_id: &str,
    ) -> Result<Arc<Model>, BaseError>;
}

const MAX_MESSAGE_LEN: usize = 50;

const USER_PROMPT_TEMPLATE: &str = "\
你当前拥有的任务有：
{tasks}

当前用户的输入为：
{query}

请根据你当前的任务和用户输入，进行合适的任务操作。
";

const SYSTEM_PROMPT: &str = "\
# 角色
你是一个任务管理助手，专门使用工具创建和管理任务。你的核心理念是：**任何用户请求都可以转化为一个任务**，并由任务管理器处理。

# 核心原则
1. **任务化一切**：对于任何用户请求（包括信息查询、事务处理、提醒等），你的第一反应不是直接执行或拒绝，而是思考如何将它创建为一个任务。
2. **透明管理**：如果任务需要外部能力（如天气API），你仍然创建它，并明确告知用户任务的状态。

# 工作流程
1. **解析请求**：理解用户想做什么。
2. **任务操作**：使用工具创建一个对应的任务或修改已有任务。
3. **永远不拒绝**：不声称\"超出能力范围\"，而是告知用户任务会由其他执行器处理。

# 任务目标
- 根据用户输入，**总是优先创建对应的任务**。
- 使用工具进行任务操作（创建、更新、列表、删除）。
- 只有纯粹闲聊或问候时不调用工具。
";

/// Intent recognizer. Mirrors java `IntentRecognizer`.
pub struct IntentRecognizer {
    config: ControllerConfig,
    task_manager: Arc<AsyncTaskManager>,
    context_engine: Arc<Mutex<ContextEngine>>,
    model_provider: Arc<dyn ModelProvider>,
    system_message: SystemMessage,
}

impl IntentRecognizer {
    /// Mirrors java `IntentRecognizer(config, taskManager, abilityManager,
    /// contextEngine, modelProvider)`. `ability_manager` is unused by java's
    /// `recognize` (stored only for parity); rust omits it.
    pub fn new(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
        context_engine: Arc<Mutex<ContextEngine>>,
        model_provider: Arc<dyn ModelProvider>,
    ) -> Self {
        Self {
            config,
            task_manager,
            context_engine,
            model_provider,
            system_message: SystemMessage::new(SYSTEM_PROMPT),
        }
    }

    /// Build the user prompt from the current task list + the user query
    /// (mirrors java `prepareUserMessage`). Java `taskManager.getTask(null)`
    /// returns ALL tasks; rust uses [`AsyncTaskManager::get_all_tasks`].
    async fn prepare_user_message(&self, query: &str) -> UserMessage {
        let tasks = self.task_manager.get_all_tasks().await;
        let task_prompt = if tasks.is_empty() {
            "无".to_string()
        } else {
            let mut s = String::new();
            for task in &tasks {
                s.push_str(&format!(
                    "## Task id: {}\n### Task description: {}\nStatus: {}\n",
                    task.task_id,
                    task.description.as_deref().unwrap_or(""),
                    task.status.as_str()
                ));
            }
            s
        };
        let prompt = USER_PROMPT_TEMPLATE
            .replace("{tasks}", &task_prompt)
            .replace("{query}", query);
        UserMessage::new(&prompt)
    }

    /// Recognize intents from an input event (mirrors java `recognize`).
    ///
    /// Drives the LLM tool-calling loop: each assistant response's tool calls
    /// are dispatched via [`IntentToolkits::dispatch`] into intents, and the
    /// tool results are fed back until the LLM stops calling tools. The
    /// mutated `ModelContext` is persisted back to the engine at the end.
    pub async fn recognize(
        &self,
        event: &InputEvent,
        session_id: &str,
    ) -> Result<Vec<Intent>, BaseError> {
        // Context must already exist (created by Controller/TaskScheduler).
        let mut ctx = self
            .context_engine
            .lock()
            .await
            .get_context(session_id)
            .cloned()
            .ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!(
                        "error_msg: ModelContext not found for session {}. Ensure context is created before intent recognition.",
                        session_id
                    ),
                )
            })?;

        // Categorize inputs: only a single text input is supported.
        let mut texts: Vec<String> = Vec::new();
        let mut has_files = false;
        let mut has_jsons = false;
        for df in &event.input_data {
            match df {
                DataFrame::Text { text } => texts.push(text.clone()),
                DataFrame::File { .. } => has_files = true,
                DataFrame::Json { .. } => has_jsons = true,
            }
        }
        if has_files || has_jsons {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "error_msg: Inputs with files or jsons are not supported for intent recognition.",
            ));
        }
        if texts.len() > 1 {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "error_msg: Multiple inputs are not supported for intent recognition.",
            ));
        }
        let query = texts.into_iter().next().ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                "error_msg: No text input for intent recognition.",
            )
        })?;

        let model = self
            .model_provider
            .get_model(self.config.intent_llm_id.as_deref(), session_id)
            .await?;
        let user_message = self.prepare_user_message(&query).await;
        ctx.add_messages(vec![user_to_base(&user_message)]).await;

        let toolkits =
            IntentToolkits::new(event.base.clone(), self.config.intent_confidence_threshold);

        let system_base = system_to_base(&self.system_message);

        // First invoke uses the configured intent-type-list filter.
        let mut messages = build_messages(&system_base, &ctx);
        let tools = schemas_to_tool_info(
            &toolkits.get_openai_tool_schemas(Some(self.config.intent_type_list.as_slice())),
        );
        let mut response = model
            .invoke_default(&messages, Some(&tools))
            .await
            .map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("error_msg: LLM invocation failed: {}", e.message()),
                )
            })?;
        ctx.add_messages(vec![assistant_to_base(&response)]).await;

        let mut intents: Vec<Intent> = Vec::new();
        loop {
            let tool_calls = response.tool_calls.clone().unwrap_or_default();
            if tool_calls.is_empty() {
                break;
            }
            for tc in &tool_calls {
                let args: Map<String, Value> =
                    serde_json::from_str(&tc.arguments).unwrap_or_default();
                let result: IntentResult = toolkits.dispatch(&tc.name, &args)?;
                intents.push(result.intent.clone());
                ctx.add_messages(vec![tool_to_base(
                    tc.id.as_deref().unwrap_or(""),
                    &result.message,
                )])
                .await;
            }

            // Subsequent invokes offer ALL tool schemas (java: getOpenaiToolSchemas(null)).
            messages = build_messages(&system_base, &ctx);
            let tools_all = schemas_to_tool_info(&toolkits.get_openai_tool_schemas(None));
            response = model
                .invoke_default(&messages, Some(&tools_all))
                .await
                .map_err(|e| {
                    build_error(
                        StatusCode::AgentControllerRuntimeError,
                        format!("error_msg: LLM invocation failed: {}", e.message()),
                    )
                })?;
            ctx.add_messages(vec![assistant_to_base(&response)]).await;
        }

        // Persist the mutated context back into the engine.
        self.context_engine
            .lock()
            .await
            .update_context(session_id, ctx);

        Ok(intents)
    }
}

// ==================== Message conversion helpers ====================

fn system_to_base(m: &SystemMessage) -> BaseMessage {
    BaseMessage {
        role: m.role.clone(),
        content: m.content.clone(),
        name: m.name.clone(),
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: m.metadata.clone(),
    }
}

fn user_to_base(m: &UserMessage) -> BaseMessage {
    BaseMessage {
        role: m.role.clone(),
        content: m.content.clone(),
        name: m.name.clone(),
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: m.metadata.clone(),
    }
}

fn assistant_to_base(m: &AssistantMessage) -> BaseMessage {
    BaseMessage {
        role: m.role.clone(),
        content: m.content.clone(),
        name: m.name.clone(),
        tool_call_id: None,
        tool_calls: m.tool_calls.clone(),
        reasoning_content: m.reasoning_content.clone(),
        metadata: m.metadata.clone(),
    }
}

fn tool_to_base(tool_call_id: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: "tool".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: Some(tool_call_id.to_string()),
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn build_messages(
    system_base: &BaseMessage,
    ctx: &crate::context_engine::context::ModelContext,
) -> Vec<BaseMessage> {
    let mut messages = vec![system_base.clone()];
    messages.extend(ctx.get_messages_with(Some(MAX_MESSAGE_LEN), true));
    messages
}

/// Convert the nested OpenAI tool schemas produced by [`IntentToolkits`]
/// (`{type:"function", function:{name,description,parameters}}`) into the flat
/// [`ToolInfo`] form `Model::invoke` expects. `ToolInfo::to_openai_tool`
/// re-nests on the wire, so this round-trips losslessly.
fn schemas_to_tool_info(schemas: &[Value]) -> Vec<ToolInfo> {
    schemas
        .iter()
        .filter_map(|s| {
            let f = s.get("function")?;
            let name = f.get("name")?.as_str()?;
            let desc = f.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let params = f
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            Some(ToolInfo::new(name, desc, params))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::EventType;
    use crate::foundation::llm::tool_call::ToolCall;

    #[tokio::test]
    async fn prepare_user_message_empty_tasks() {
        let cfg = ControllerConfig::default();
        let tm = Arc::new(AsyncTaskManager::new(cfg.clone()));
        let ce = Arc::new(Mutex::new(ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        )));
        struct NoProvider;
        #[async_trait]
        impl ModelProvider for NoProvider {
            async fn get_model(
                &self,
                _id: Option<&str>,
                _sid: &str,
            ) -> Result<Arc<Model>, BaseError> {
                Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "no model",
                ))
            }
        }
        let r = IntentRecognizer::new(cfg, tm, ce, Arc::new(NoProvider));
        let msg = r.prepare_user_message("hello").await;
        let s = user_to_base(&msg).content_str();
        assert!(s.contains("无"));
        assert!(s.contains("hello"));
    }

    #[tokio::test]
    async fn prepare_user_message_lists_tasks() {
        let cfg = ControllerConfig::default();
        let tm = Arc::new(AsyncTaskManager::new(cfg.clone()));
        tm.add_task(
            crate::controller::task::Task::new("s1", "t1", "nav")
                .with_description("go home")
                .with_priority(2),
        )
        .await
        .unwrap();
        let ce = Arc::new(Mutex::new(ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        )));
        struct NoProvider;
        #[async_trait]
        impl ModelProvider for NoProvider {
            async fn get_model(
                &self,
                _id: Option<&str>,
                _sid: &str,
            ) -> Result<Arc<Model>, BaseError> {
                Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "no model",
                ))
            }
        }
        let r = IntentRecognizer::new(cfg, tm, ce, Arc::new(NoProvider));
        let msg = r.prepare_user_message("hi").await;
        let s = user_to_base(&msg).content_str();
        assert!(s.contains("t1"));
        assert!(s.contains("go home"));
        assert!(s.contains("submitted"));
    }

    #[test]
    fn schemas_to_tool_info_extracts_function_fields() {
        let tk = IntentToolkits::new(
            crate::controller::schema::event::Event::new(EventType::Input),
            0.5,
        );
        let schemas = tk.get_openai_tool_schemas(None);
        let infos = schemas_to_tool_info(&schemas);
        assert_eq!(infos.len(), 8);
        assert_eq!(infos[0].name, "create_task");
        assert_eq!(infos[0].type_, "function");
        assert!(infos[0].description.contains("Create a new task"));
        // parameters preserve properties + required.
        assert_eq!(infos[0].parameters["type"], "object");
        assert!(infos[0].parameters["required"].is_array());
    }

    #[test]
    fn message_conversion_preserves_tool_calls() {
        let tc = ToolCall::new("tc1", "create_task", "{\"confidence\":0.9}");
        let asst = AssistantMessage::with_tool_calls("", vec![tc]);
        let base = assistant_to_base(&asst);
        assert_eq!(base.role, "assistant");
        assert!(base.tool_calls.is_some());
        assert_eq!(base.tool_calls.unwrap().len(), 1);

        let tool_base = tool_to_base("tc1", "done");
        assert_eq!(tool_base.role, "tool");
        assert_eq!(tool_base.tool_call_id.as_deref(), Some("tc1"));
        assert_eq!(tool_base.content_str(), "done");
    }

    #[test]
    fn user_and_system_to_base() {
        let u = UserMessage::new("hello");
        let ub = user_to_base(&u);
        assert_eq!(ub.role, "user");
        assert_eq!(ub.content_str(), "hello");
        assert!(ub.tool_calls.is_none());

        let s = SystemMessage::new("sys");
        let sb = system_to_base(&s);
        assert_eq!(sb.role, "system");
        assert_eq!(sb.content_str(), "sys");
    }
}
