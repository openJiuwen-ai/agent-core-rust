//! Intent toolkits for intent recognition.
//!
//! Mirrors `com.openjiuwen.core.controller.modules.IntentToolkits`. Provides
//! OpenAI-compatible tool schemas and intent-creation methods for each
//! supported intent type. The intent recognizer drives an LLM tool-calling
//! loop; each tool call is dispatched here to produce an [`IntentResult`]
//! (an [`Intent`] + a descriptive tool-message).
//!
//! Java models `confidence < threshold` as a fallback to `unknown_task`;
//! rust mirrors that via [`IntentToolkits::low_confidence_intent`].

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::controller::schema::event::Event;
use crate::controller::schema::intent::{Intent, IntentType};

/// Result of intent creation: an intent + a descriptive message (mirrors
/// java `IntentToolkits.IntentResult` record). The message is fed back to
/// the LLM as a `ToolMessage` so the recognizer loop can continue.
#[derive(Debug, Clone)]
pub struct IntentResult {
    pub intent: Intent,
    pub message: String,
}

/// Intent toolkits. Holds the originating `event` (shared by all created
/// intents), the `confidence_threshold`, and the prebuilt OpenAI tool-schema
/// table (name -> schema), preserving insertion order (java `LinkedHashMap`).
pub struct IntentToolkits {
    event: Event,
    confidence_threshold: f64,
    /// (tool_name, schema) pairs in insertion order.
    tool_schema_choices: Vec<(String, Value)>,
}

impl IntentToolkits {
    /// Build toolkits for an event with a confidence threshold (mirrors java
    /// `IntentToolkits(Event, double)`).
    pub fn new(event: Event, confidence_threshold: f64) -> Self {
        Self {
            event,
            confidence_threshold,
            tool_schema_choices: Self::build_tool_schema_choices(),
        }
    }

    /// Confidence threshold (mirrors java field access).
    pub fn confidence_threshold(&self) -> f64 {
        self.confidence_threshold
    }

    /// The originating event (mirrors java field access).
    pub fn event(&self) -> &Event {
        &self.event
    }

    // ==================== Intent creation methods ====================

    /// Create a new task (mirrors java `createTask`).
    pub fn create_task(
        &self,
        confidence: f64,
        task_description: &str,
    ) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let target_task_id = uuid_str();
        let intent = Intent::new_full(
            IntentType::CreateTask,
            self.event.clone(),
            Some(target_task_id.clone()),
            Some(task_description.to_string()),
            Some(Vec::new()),
            None,
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!(
                "Task ID: {}, Task Description: {}, Current Status: Created and submitted for execution",
                target_task_id, task_description
            ),
        })
    }

    /// Pause a task (mirrors java `pauseTask`).
    pub fn pause_task(&self, confidence: f64, task_id: &str) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let intent = Intent::new_full(
            IntentType::PauseTask,
            self.event.clone(),
            Some(task_id.to_string()),
            None,
            Some(Vec::new()),
            None,
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!("Task ID: {}, Current Status: Paused", task_id),
        })
    }

    /// Cancel a task (mirrors java `cancelTask`).
    pub fn cancel_task(&self, confidence: f64, task_id: &str) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let intent = Intent::new_full(
            IntentType::CancelTask,
            self.event.clone(),
            Some(task_id.to_string()),
            None,
            Some(Vec::new()),
            None,
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!("Task ID: {}, Current Status: Canceled", task_id),
        })
    }

    /// Resume a task (mirrors java `resumeTask`).
    pub fn resume_task(&self, confidence: f64, task_id: &str) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let intent = Intent::new_full(
            IntentType::ResumeTask,
            self.event.clone(),
            Some(task_id.to_string()),
            None,
            Some(Vec::new()),
            None,
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!("Task ID: {}, Current Status: Resumed", task_id),
        })
    }

    /// Handle an unknown/ambiguous intent (mirrors java `unknownTask`).
    pub fn unknown_task(
        &self,
        confidence: f64,
        question_for_user: &str,
    ) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let intent = Intent::new_full(
            IntentType::UnknownTask,
            self.event.clone(),
            Some(String::new()),
            None,
            Some(Vec::new()),
            None,
            None,
            confidence,
            Some(question_for_user.to_string()),
        )?;
        Ok(IntentResult {
            intent,
            message: "Request sent, waiting for user response.".to_string(),
        })
    }

    /// Create a task that depends on existing tasks (mirrors java
    /// `createDependentTask`). Uses `CONTINUE_TASK` (matches java).
    pub fn create_dependent_task(
        &self,
        confidence: f64,
        task_description: &str,
        dependent_task_ids: Vec<String>,
    ) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let target_task_id = uuid_str();
        let intent = Intent::new_full(
            IntentType::ContinueTask,
            self.event.clone(),
            Some(target_task_id.clone()),
            Some(task_description.to_string()),
            Some(dependent_task_ids),
            None,
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!(
                "Task ID: {}, Task Description: {}, Current Status: Created and submitted for execution",
                target_task_id, task_description
            ),
        })
    }

    /// Modify an existing task by creating a new version (mirrors java
    /// `modifyTask`). `task_id` is the predecessor; a fresh target_task_id
    /// is generated for the new version (matches java).
    pub fn modify_task(
        &self,
        confidence: f64,
        task_id: &str,
        new_task_description: &str,
    ) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let target_task_id = uuid_str();
        let intent = Intent::new_full(
            IntentType::ModifyTask,
            self.event.clone(),
            Some(target_task_id.clone()),
            Some(new_task_description.to_string()),
            Some(vec![task_id.to_string()]),
            None,
            Some(new_task_description.to_string()),
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: format!(
                "Task ID: {}, Task Description: {}, Current Status: Created and submitted for execution",
                target_task_id, new_task_description
            ),
        })
    }

    /// Add supplementary information to a task (mirrors java `supplementTask`).
    pub fn supplement_task(
        &self,
        confidence: f64,
        task_id: &str,
        supplement_info: &str,
    ) -> Result<IntentResult, BaseError> {
        if confidence < self.confidence_threshold {
            return self.low_confidence_intent(confidence);
        }
        let intent = Intent::new_full(
            IntentType::SupplementTask,
            self.event.clone(),
            Some(task_id.to_string()),
            None,
            Some(Vec::new()),
            Some(supplement_info.to_string()),
            None,
            confidence,
            None,
        )?;
        Ok(IntentResult {
            intent,
            message: "Task supplementary information submitted.".to_string(),
        })
    }

    // ==================== Tool schemas ====================

    /// Get OpenAI-compatible tool schemas (mirrors java `getOpenaiToolSchemas`).
    /// `choices = None` or empty returns all schemas; otherwise only the named
    /// tools (in the choices order, skipping unknown names).
    pub fn get_openai_tool_schemas(&self, choices: Option<&[String]>) -> Vec<Value> {
        match choices {
            None | Some([]) => self
                .tool_schema_choices
                .iter()
                .map(|(_, v)| v.clone())
                .collect(),
            Some(names) => names
                .iter()
                .filter_map(|name| self.schema_for(name))
                .collect(),
        }
    }

    fn schema_for(&self, name: &str) -> Option<Value> {
        self.tool_schema_choices
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    }

    /// Dispatch a tool call by name (mirrors java `dispatch`). `args` is the
    /// parsed tool-call arguments object. Unknown tool names fall back to
    /// `low_confidence_intent(0.0)` (matches java `default` arm).
    pub fn dispatch(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<IntentResult, BaseError> {
        let confidence = args
            .get("confidence")
            .and_then(|v| v.as_f64())
            .ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "missing/invalid 'confidence' argument",
                )
            })?;
        match tool_name {
            "create_task" => {
                let desc = get_str(args, "task_description")?;
                self.create_task(confidence, &desc)
            }
            "pause_task" => {
                let id = get_str(args, "task_id")?;
                self.pause_task(confidence, &id)
            }
            "cancel_task" => {
                let id = get_str(args, "task_id")?;
                self.cancel_task(confidence, &id)
            }
            "resume_task" => {
                let id = get_str(args, "task_id")?;
                self.resume_task(confidence, &id)
            }
            "unknown_task" => {
                let q = get_str(args, "question_for_user")?;
                self.unknown_task(confidence, &q)
            }
            "create_dependent_task" => {
                let desc = get_str(args, "task_description")?;
                let ids = get_str_list(args, "dependent_task_ids")?;
                self.create_dependent_task(confidence, &desc, ids)
            }
            "modify_task" => {
                let id = get_str(args, "task_id")?;
                let new_desc = get_str(args, "new_task_description")?;
                self.modify_task(confidence, &id, &new_desc)
            }
            "supplement_task" => {
                let id = get_str(args, "task_id")?;
                let info = get_str(args, "supplement_info")?;
                self.supplement_task(confidence, &id, &info)
            }
            _ => self.low_confidence_intent(0.0),
        }
    }

    // ==================== Internal ====================

    /// Low-confidence fallback: convert to an `unknown_task` intent with a
    /// clarification prompt (mirrors java `lowConfidenceIntent`).
    fn low_confidence_intent(&self, confidence: f64) -> Result<IntentResult, BaseError> {
        let intent = Intent::new_full(
            IntentType::UnknownTask,
            self.event.clone(),
            Some(String::new()),
            None,
            Some(Vec::new()),
            None,
            None,
            confidence,
            Some(
                "Sorry, I couldn't understand your meaning. Please clarify whether \
                 you want to create a new task or modify an existing one."
                    .to_string(),
            ),
        )?;
        Ok(IntentResult {
            intent,
            message: "Automatically converted to unknown_task due to low confidence".to_string(),
        })
    }

    fn build_tool_schema_choices() -> Vec<(String, Value)> {
        let mut choices = Vec::with_capacity(8);

        choices.push((
            "create_task".to_string(),
            build_function_tool(
                "create_task",
                "Create a new task. Use this method when the user wants to start a new task or activity.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_description": prop_string("Detailed description of the task"),
                    "dependent_task_id": prop_string("Optional ID of predecessor task")
                }),
                vec!["confidence", "task_description"],
            ),
        ));

        choices.push((
            "pause_task".to_string(),
            build_function_tool(
                "pause_task",
                "Pause a specific task.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_id": prop_string("Unique identifier of the task to be paused")
                }),
                vec!["confidence", "task_id"],
            ),
        ));

        choices.push((
            "cancel_task".to_string(),
            build_function_tool(
                "cancel_task",
                "Cancel a specific task.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_id": prop_string("Unique identifier of the task to be canceled")
                }),
                vec!["confidence", "task_id"],
            ),
        ));

        choices.push((
            "resume_task".to_string(),
            build_function_tool(
                "resume_task",
                "Resume a previously paused task.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_id": prop_string("Unique identifier of the task to be resumed")
                }),
                vec!["confidence", "task_id"],
            ),
        ));

        choices.push((
            "unknown_task".to_string(),
            build_function_tool(
                "unknown_task",
                "Handle unknown or ambiguous user intents.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "question_for_user": prop_string("Clarification question to ask the user")
                }),
                vec!["confidence", "question_for_user"],
            ),
        ));

        choices.push((
            "create_dependent_task".to_string(),
            build_function_tool(
                "create_dependent_task",
                "Create a new task that depends on existing tasks.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_description": prop_string("Detailed description of the dependent task"),
                    "dependent_task_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "List of task IDs that this task depends on"
                    }
                }),
                vec!["confidence", "task_description", "dependent_task_ids"],
            ),
        ));

        choices.push((
            "modify_task".to_string(),
            build_function_tool(
                "modify_task",
                "Modify an existing task by creating a new version with updated description.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_id": prop_string("Unique identifier of the task to be modified"),
                    "new_task_description": prop_string("Updated description for the task")
                }),
                vec!["confidence", "task_id", "new_task_description"],
            ),
        ));

        choices.push((
            "supplement_task".to_string(),
            build_function_tool(
                "supplement_task",
                "Add supplementary information to an existing task.",
                serde_json::json!({
                    "confidence": prop_number("Your confidence score for this operation (0-1.0)"),
                    "task_id": prop_string("Unique identifier of the task to be supplemented"),
                    "supplement_info": prop_string("Additional information to add to the task")
                }),
                vec!["confidence", "task_id", "supplement_info"],
            ),
        ));

        choices
    }
}

// ==================== helpers ====================

/// Generate a random UUID string (mirrors java `UUID.randomUUID().toString()`).
fn uuid_str() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Extract a required string argument (mirrors java's unchecked cast; rust
/// returns a typed error instead of `ClassCastException`).
fn get_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<String, BaseError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("missing/invalid string argument '{}'", key),
            )
        })
}

/// Extract a required string-list argument (mirrors java
/// `(List<String>) arguments.get("dependent_task_ids")`).
fn get_str_list(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, BaseError> {
    let arr = args
        .get(key)
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("missing/invalid array argument '{}'", key),
            )
        })?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        out.push(
            v.as_str()
                .ok_or_else(|| {
                    build_error(
                        StatusCode::AgentControllerRuntimeError,
                        format!("non-string element in array argument '{}'", key),
                    )
                })?
                .to_string(),
        );
    }
    Ok(out)
}

fn build_function_tool(
    name: &str,
    description: &str,
    properties: Value,
    required: Vec<&str>,
) -> Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }
        }
    })
}

fn prop_string(description: &str) -> Value {
    serde_json::json!({ "type": "string", "description": description })
}

fn prop_number(description: &str) -> Value {
    serde_json::json!({ "type": "number", "description": description })
}

// Keep an Arc handy for future shared ownership (recognizer stores toolkits
// by value, but the schema vec is cheap to share if needed).
#[allow(dead_code)]
type _SchemaTable = Arc<Vec<(String, Value)>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::{Event, EventType};

    fn ev() -> Event {
        Event::new(EventType::Input)
    }

    #[test]
    fn create_task_high_confidence() {
        let tk = IntentToolkits::new(ev(), 0.7);
        let r = tk.create_task(0.9, "navigate home").unwrap();
        assert_eq!(r.intent.intent_type, IntentType::CreateTask);
        assert!(r.intent.target_task_id.as_deref().unwrap().len() > 8);
        assert_eq!(
            r.intent.target_task_description.as_deref(),
            Some("navigate home")
        );
        assert!(r.message.contains("Created and submitted"));
    }

    #[test]
    fn create_task_low_confidence_falls_back() {
        let tk = IntentToolkits::new(ev(), 0.7);
        let r = tk.create_task(0.3, "x").unwrap();
        assert_eq!(r.intent.intent_type, IntentType::UnknownTask);
        assert!(r.message.contains("low confidence"));
    }

    #[test]
    fn pause_resume_cancel_resume_task() {
        let tk = IntentToolkits::new(ev(), 0.5);
        assert_eq!(
            tk.pause_task(0.9, "t1").unwrap().intent.intent_type,
            IntentType::PauseTask
        );
        assert_eq!(
            tk.cancel_task(0.9, "t1").unwrap().intent.intent_type,
            IntentType::CancelTask
        );
        assert_eq!(
            tk.resume_task(0.9, "t1").unwrap().intent.intent_type,
            IntentType::ResumeTask
        );
    }

    #[test]
    fn unknown_and_supplement_task() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let r = tk.unknown_task(0.9, "what do you want?").unwrap();
        assert_eq!(r.intent.intent_type, IntentType::UnknownTask);
        assert_eq!(
            r.intent.clarification_prompt.as_deref(),
            Some("what do you want?")
        );

        let r = tk.supplement_task(0.9, "t1", "extra info").unwrap();
        assert_eq!(r.intent.intent_type, IntentType::SupplementTask);
        assert_eq!(
            r.intent.supplementary_info.as_deref(),
            Some("extra info")
        );
    }

    #[test]
    fn create_dependent_task_uses_continue_task() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let r = tk
            .create_dependent_task(0.9, "step 2", vec!["t1".into(), "t2".into()])
            .unwrap();
        assert_eq!(r.intent.intent_type, IntentType::ContinueTask);
        assert_eq!(
            r.intent.depend_task_id.as_deref(),
            Some(&["t1".to_string(), "t2".to_string()][..])
        );
    }

    #[test]
    fn modify_task_carries_predecessor_and_new_desc() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let r = tk.modify_task(0.9, "t1", "new desc").unwrap();
        assert_eq!(r.intent.intent_type, IntentType::ModifyTask);
        assert_eq!(
            r.intent.depend_task_id.as_deref(),
            Some(&["t1".to_string()][..])
        );
        assert_eq!(
            r.intent.modification_details.as_deref(),
            Some("new desc")
        );
    }

    #[test]
    fn dispatch_routes_by_name() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let mut args = Map::new();
        args.insert("confidence".into(), 0.9.into());
        args.insert("task_id".into(), "t1".into());

        assert_eq!(
            tk.dispatch("pause_task", &args).unwrap().intent.intent_type,
            IntentType::PauseTask
        );
        assert_eq!(
            tk.dispatch("cancel_task", &args).unwrap().intent.intent_type,
            IntentType::CancelTask
        );
        assert_eq!(
            tk.dispatch("resume_task", &args).unwrap().intent.intent_type,
            IntentType::ResumeTask
        );

        // unknown tool name -> low-confidence fallback
        let r = tk.dispatch("bogus_tool", &args).unwrap();
        assert_eq!(r.intent.intent_type, IntentType::UnknownTask);
    }

    #[test]
    fn dispatch_create_dependent_task_parses_array() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let mut args = Map::new();
        args.insert("confidence".into(), 0.9.into());
        args.insert("task_description".into(), "step 2".into());
        args.insert(
            "dependent_task_ids".into(),
            serde_json::json!(["t1", "t2"]),
        );
        let r = tk.dispatch("create_dependent_task", &args).unwrap();
        assert_eq!(r.intent.intent_type, IntentType::ContinueTask);
        assert_eq!(r.intent.depend_task_id.as_deref().unwrap().len(), 2);
    }

    #[test]
    fn dispatch_missing_confidence_errors() {
        let tk = IntentToolkits::new(ev(), 0.5);
        let args = Map::new();
        assert!(tk.dispatch("create_task", &args).is_err());
    }

    #[test]
    fn get_openai_tool_schemas_all_and_filtered() {
        let tk = IntentToolkits::new(ev(), 0.7);
        let all = tk.get_openai_tool_schemas(None);
        assert_eq!(all.len(), 8);
        assert_eq!(all[0]["function"]["name"], "create_task");

        let filtered = tk.get_openai_tool_schemas(Some(&[
            "pause_task".to_string(),
            "bogus".to_string(),
            "cancel_task".to_string(),
        ]));
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0]["function"]["name"], "pause_task");
        assert_eq!(filtered[1]["function"]["name"], "cancel_task");
    }

    #[test]
    fn tool_schema_structure() {
        let tk = IntentToolkits::new(ev(), 0.7);
        let all = tk.get_openai_tool_schemas(None);
        let create = all
            .iter()
            .find(|v| v["function"]["name"] == "create_task")
            .unwrap();
        assert_eq!(create["type"], "function");
        assert_eq!(create["function"]["parameters"]["type"], "object");
        assert_eq!(
            create["function"]["parameters"]["additionalProperties"],
            false
        );
        assert!(create["function"]["parameters"]["required"].is_array());
    }
}
