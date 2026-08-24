//! Default `IntentDetector` implementation. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.reasoner.DefaultIntentDetector` (a
//! mirror of Python's concrete `IntentDetector` class).
//!
//! Intent detection module for message intent recognition and task generation.
//!
//! Divergences (documented):
//! - `detect`'s `session` parameter is ignored (java's `processMessage` uses
//!   the session captured at construction, not the parameter). Rust marks it
//!   `_session` and uses `self.session`.
//! - `generateDefaultTask` sets `TaskInput.arguments` to the event's query text
//!   (rust `Value::String`). Java sets it to the `EventContent` object; rust
//!   stores the query text since `EventContent` is not serde-serializable and
//!   the downstream only consults the query.
//! - `ContextEngine` is held as `Arc<Mutex<ContextEngine>>` (the sunk
//!   `IntentRecognizer` precedent) so `get_chat_history` can lock briefly.

use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value};
use tokio::sync::Mutex;

use async_trait::async_trait;

use crate::common::constants::TaskType;
use crate::context_engine::engine::ContextEngine;
use crate::controller::legacy::config::{IntentDetectionConfig, ReasonerConfig};
use crate::controller::legacy::constants::IntentDetectionConstants;
use crate::controller::legacy::event::Event;
use crate::controller::legacy::intent_detection_controller::{Intent, IntentType};
use crate::controller::legacy::reasoner::intent_detector::IntentDetector;
use crate::controller::legacy::task::{Task, TaskInput};
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

/// Default intent detector. Mirrors Java `DefaultIntentDetector`.
pub struct DefaultIntentDetector {
    intent_config: IntentDetectionConfig,
    /// Java stores `agentConfig` for downstream subclasses; the default impl
    /// does not read it. Retained for parity.
    #[allow(dead_code)]
    agent_config: Option<Value>,
    context_engine: Arc<Mutex<ContextEngine>>,
    session: Arc<AgentSessionApi>,
}

impl DefaultIntentDetector {
    /// Construct (mirrors Java
    /// `DefaultIntentDetector(intentConfig, agentConfig, contextEngine, session)`).
    pub fn new(
        intent_config: IntentDetectionConfig,
        agent_config: Option<Value>,
        context_engine: Arc<Mutex<ContextEngine>>,
        session: Arc<AgentSessionApi>,
    ) -> Self {
        Self {
            intent_config,
            agent_config,
            context_engine,
            session,
        }
    }

    /// Process an event, detect intent and generate tasks. Mirrors Java
    /// `processMessage`. Returns at most one default task; empty when the
    /// event has no query text.
    pub async fn process_message(&self, event: &Event) -> Vec<Task> {
        // 1. Prepare detection input (built for parity; the default impl does
        //    not actually invoke an LLM here).
        let _input_map = self.prepare_detection_input(event).await;
        let session_id = self.session.session_id();
        log::info!("[{}] <LLM Input>", session_id);

        // 2. Intent detection would call an LLM here. Default: build a task
        //    from the query text.
        let query = event.content.query_text();
        if query.is_empty() {
            return Vec::new();
        }

        // 3. Generate the default task for the input.
        self.generate_default_task(event, session_id)
    }

    /// Prepare intent detection input. Mirrors Java `_prepare_detection_input`.
    pub async fn prepare_detection_input(&self, event: &Event) -> Map<String, Value> {
        let categories = &self.intent_config.category_list;
        let mut category_list = String::from("分类0：意图不明\n");
        for (i, category) in categories.iter().enumerate() {
            category_list.push_str(&format!("分类{}：{}\n", i + 1, category));
        }

        let mut current_inputs = Map::new();
        current_inputs.insert(
            IntentDetectionConstants::USER_PROMPT.into(),
            Value::String(self.intent_config.user_prompt.clone()),
        );
        current_inputs.insert(
            IntentDetectionConstants::CATEGORY_LIST.into(),
            Value::String(category_list),
        );
        current_inputs.insert(
            IntentDetectionConstants::DEFAULT_CLASS.into(),
            Value::String(self.intent_config.default_class.clone()),
        );
        current_inputs.insert(
            IntentDetectionConstants::ENABLE_HISTORY.into(),
            Value::Bool(self.intent_config.enable_history),
        );
        current_inputs.insert(
            IntentDetectionConstants::ENABLE_INPUT.into(),
            Value::Bool(self.intent_config.enable_input),
        );
        current_inputs.insert(
            IntentDetectionConstants::EXAMPLE_CONTENT.into(),
            Value::String(self.intent_config.example_content.join("\n\n")),
        );
        current_inputs.insert(
            IntentDetectionConstants::CHAT_HISTORY_MAX_TURN.into(),
            Value::from(self.intent_config.chat_history_max_turn),
        );
        current_inputs.insert(
            IntentDetectionConstants::CHAT_HISTORY.into(),
            Value::String(String::new()),
        );

        // Update chat history when enabled.
        if self.intent_config.enable_history {
            let chat_history = self
                .get_chat_history(self.intent_config.chat_history_max_turn as usize)
                .await;
            let role_map = IntentDetectionConstants::role_map();
            let mut chat_history_str = String::new();
            for msg in &chat_history {
                let role_name = role_map.get(msg.role.as_str()).copied().unwrap_or("用户");
                chat_history_str.push_str(role_name);
                chat_history_str.push_str(": ");
                chat_history_str.push_str(&msg.content_str());
                chat_history_str.push('\n');
            }
            current_inputs.insert(
                IntentDetectionConstants::CHAT_HISTORY.into(),
                Value::String(chat_history_str),
            );
        }

        // Process current input when enabled.
        if self.intent_config.enable_input {
            let query_text = event.content.query_text();
            current_inputs.insert(
                IntentDetectionConstants::INPUT.into(),
                Value::String(query_text),
            );
        }

        current_inputs
    }

    /// Parse an intent id from LLM output. Mirrors Java
    /// `_parse_intent_from_output`. Returns the matching category label, or
    /// the `DEFAULT_CLASS` constant (`"default_class"`) on failure - matching
    /// java's fallback (which returns the key constant, not the config value).
    pub fn parse_intent_from_output(&self, llm_output: &str) -> String {
        let json_fence = json_fence_pattern();
        let single_quote_fence = single_quote_fence_pattern();
        let result_pattern = result_pattern();

        let cleaned = json_fence.replace_all(llm_output.trim(), "");
        let cleaned = single_quote_fence.replace_all(&cleaned, "");

        if let Some(caps) = result_pattern.captures(&cleaned) {
            if let Some(m) = caps.get(1) {
                if let Ok(number) = m.as_str().parse::<usize>() {
                    let categories = &self.intent_config.category_list;
                    if number == 0 || number > categories.len() {
                        log::warn!("get unknown class");
                        return IntentDetectionConstants::DEFAULT_CLASS.to_string();
                    }
                    return categories[number - 1].clone();
                }
            }
        }
        log::error!("failed to parse JSON from LLM output");
        IntentDetectionConstants::DEFAULT_CLASS.to_string()
    }

    /// Generate the default task for an event. Mirrors Java
    /// `generateDefaultTask`.
    fn generate_default_task(&self, event: &Event, session_id: &str) -> Vec<Task> {
        let short_uuid = &uuid::Uuid::new_v4().to_string()[..8];
        let task_id = format!("{}_intent_{}", session_id, short_uuid);
        let task_input = TaskInput {
            target_id: String::new(),
            target_name: String::new(),
            arguments: Value::String(event.content.query_text()),
        };
        let task = Task {
            task_id,
            task_type: TaskType::Workflow,
            input: task_input,
            ..Default::default()
        };
        vec![task]
    }

    /// Get chat history limited by max turns. Mirrors Java private
    /// `getChatHistory`.
    async fn get_chat_history(&self, max_turn: usize) -> Vec<BaseMessage> {
        let ce = self.context_engine.lock().await;
        let Some(agent_context) = ce.get_context(self.session.session_id()) else {
            return Vec::new();
        };
        let messages = agent_context.get_messages();
        let limit = 2 * max_turn;
        if messages.len() <= limit {
            return messages.to_vec();
        }
        messages[messages.len() - limit..].to_vec()
    }
}

#[async_trait]
impl IntentDetector for DefaultIntentDetector {
    async fn detect(
        &self,
        event: &Event,
        _session: Arc<AgentSessionApi>,
        _config: &ReasonerConfig,
    ) -> Option<Intent> {
        let tasks = self.process_message(event).await;
        if tasks.is_empty() {
            let mut metadata = Map::new();
            metadata.insert(
                "default_response_text".to_string(),
                Value::String(String::new()),
            );
            return Some(Intent {
                intent_type: IntentType::DefaultResponse,
                metadata,
                ..Default::default()
            });
        }
        Some(Intent {
            intent_type: IntentType::ExecNewTask,
            task: Some(tasks[0].clone()),
            ..Default::default()
        })
    }
}

// -- compiled regexes (lazy, compiled once) --

fn json_fence_pattern() -> &'static regex::Regex {
    static PAT: OnceLock<regex::Regex> = OnceLock::new();
    PAT.get_or_init(|| regex::Regex::new(r"(?i)^\s*```json\s*|\s*```\s*$").unwrap())
}

fn single_quote_fence_pattern() -> &'static regex::Regex {
    static PAT: OnceLock<regex::Regex> = OnceLock::new();
    PAT.get_or_init(|| regex::Regex::new(r"^\s*'''json\s*|\s*'''\s*$").unwrap())
}

fn result_pattern() -> &'static regex::Regex {
    static PAT: OnceLock<regex::Regex> = OnceLock::new();
    PAT.get_or_init(|| regex::Regex::new(r#""result"\s*:\s*(\d+)"#).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;

    fn make_detector() -> DefaultIntentDetector {
        let ce = Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let cfg = IntentDetectionConfig {
            category_list: vec!["天气".into(), "音乐".into()],
            enable_history: false,
            enable_input: true,
            ..Default::default()
        };
        DefaultIntentDetector::new(cfg, None, ce, session)
    }

    #[tokio::test]
    async fn detect_empty_query_returns_default_response() {
        let d = make_detector();
        let event = Event::create_user_event(None, "c", None, Map::new());
        let intent = d
            .detect(
                &event,
                Arc::new(AgentSessionApi::with_id(Some("s1"))),
                &ReasonerConfig::default(),
            )
            .await;
        let intent = intent.unwrap();
        assert_eq!(intent.intent_type, IntentType::DefaultResponse);
        assert_eq!(
            intent.metadata.get("default_response_text"),
            Some(&Value::String(String::new()))
        );
    }

    #[tokio::test]
    async fn detect_with_query_returns_exec_new_task() {
        let d = make_detector();
        let event =
            Event::create_user_event(Some(Value::String("hello".into())), "c", None, Map::new());
        let intent = d
            .detect(
                &event,
                Arc::new(AgentSessionApi::with_id(Some("s1"))),
                &ReasonerConfig::default(),
            )
            .await;
        let intent = intent.unwrap();
        assert_eq!(intent.intent_type, IntentType::ExecNewTask);
        let task = intent.task.unwrap();
        assert_eq!(task.task_type, TaskType::Workflow);
        assert!(task.task_id.starts_with("s1_intent_"));
        assert_eq!(task.input.arguments, Value::String("hello".into()));
    }

    #[test]
    fn parse_intent_from_output_extracts_category() {
        let d = make_detector();
        let out = r#"```json
{"result": 2}
```"#;
        assert_eq!(d.parse_intent_from_output(out), "音乐");
    }

    #[test]
    fn parse_intent_from_output_out_of_range_falls_back() {
        let d = make_detector();
        // number 5 > categories.len() (2) -> fallback to DEFAULT_CLASS constant.
        assert_eq!(
            d.parse_intent_from_output(r#"{"result": 5}"#),
            "default_class"
        );
    }

    #[test]
    fn parse_intent_from_output_no_match_falls_back() {
        let d = make_detector();
        assert_eq!(d.parse_intent_from_output("no json here"), "default_class");
    }

    #[tokio::test]
    async fn prepare_detection_input_shape() {
        let d = make_detector();
        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let input = d.prepare_detection_input(&event).await;
        assert!(input
            .get("category_list")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("分类0：意图不明"));
        assert!(input
            .get("category_list")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("分类1：天气"));
        assert_eq!(input.get("input").unwrap(), &Value::String("hi".into()));
        assert_eq!(input.get("enable_input").unwrap(), &Value::Bool(true));
    }
}
