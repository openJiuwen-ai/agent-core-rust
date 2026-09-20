use crate::{
    factory::{CapabilityProvider, ToolCatalog},
    runtime::{
        ContextualTool, ErrorKind, InteractionAction, InteractionDecision, InteractionRequest,
        Result, RuntimeError, ToolDecision, ToolExecutionContext,
    },
};
use async_trait::async_trait;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeSet, sync::Arc};

pub const ASK_USER_TOOL_NAME: &str = "ask_user";

#[derive(Clone, Debug)]
pub struct AskUserLimits {
    pub max_questions: usize,
    pub max_options: usize,
}

impl Default for AskUserLimits {
    fn default() -> Self {
        Self {
            max_questions: 4,
            max_options: 4,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AskUserOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preview: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AskUserQuestion {
    pub id: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub header: String,
    #[serde(default)]
    pub options: Vec<AskUserOption>,
    #[serde(default)]
    pub multi_select: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AskUserPresentation {
    pub query: String,
    pub questions: Vec<AskUserQuestion>,
}

#[derive(Clone, Debug)]
pub struct AskUserSpec {
    limits: AskUserLimits,
    language: String,
}

impl Default for AskUserSpec {
    fn default() -> Self {
        Self::new("en", AskUserLimits::default())
    }
}

impl AskUserSpec {
    pub fn new(language: impl Into<String>, limits: AskUserLimits) -> Self {
        Self {
            limits,
            language: language.into(),
        }
    }

    pub fn tool_info(&self) -> ToolInfo {
        let string = json!({"type":"string"});
        let description = if self.language.eq_ignore_ascii_case("cn") {
            "中断执行并向用户提问。最多一次提出 4 个简洁问题；选择题提供 2-4 个选项，无选项表示自由文本。仅在调查后仍缺少必要信息时使用。"
        } else {
            "Interrupt execution to ask the user up to four concise questions. Provide 2-4 options for a choice or omit options for free text. Use only when necessary information remains missing after investigation."
        };
        ToolInfo::new(
            ASK_USER_TOOL_NAME,
            description,
            json!({
                "type":"object",
                "properties":{
                    "query":string,
                    "question":string,
                    "questions":{
                        "type":"array",
                        "maxItems":self.limits.max_questions,
                        "items":{
                            "type":"object",
                            "properties":{
                                "id":string,
                                "question":string,
                                "header":string,
                                "options":{
                                    "type":"array",
                                    "maxItems":self.limits.max_options,
                                    "items":{
                                        "anyOf":[
                                            {"type":"string"},
                                            {"type":"object","properties":{
                                                "label":string,
                                                "description":string,
                                                "preview":string
                                            },"required":["label"]}
                                        ]
                                    }
                                },
                                "multiple":{"type":"boolean"},
                                "multi_select":{"type":"boolean"},
                                "multiSelect":{"type":"boolean"}
                            },
                            "required":["question"],
                            "additionalProperties":false
                        }
                    }
                },
                "required":["query"],
                "additionalProperties":false
            }),
        )
    }

    pub fn parse_arguments(&self, args: &Value) -> Result<AskUserPresentation> {
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .or_else(|| args.get("question").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_owned();
        let mut questions = Vec::new();
        if let Some(raw_questions) = args.get("questions") {
            let raw_questions = raw_questions
                .as_array()
                .ok_or_else(|| invalid("questions must be an array"))?;
            if raw_questions.is_empty() || raw_questions.len() > self.limits.max_questions {
                return Err(invalid("question count must be 1..4"));
            }
            for raw in raw_questions {
                questions.push(self.parse_question(raw)?);
            }
        } else {
            if query.is_empty() {
                return Err(invalid("question or query required"));
            }
            questions.push(AskUserQuestion {
                id: "question".into(),
                question: query.clone(),
                header: String::new(),
                options: vec![],
                multi_select: false,
            });
        }
        let mut ids = BTreeSet::new();
        if questions.iter().any(|q| !ids.insert(q.id.clone())) {
            return Err(invalid("question ids must be unique"));
        }
        Ok(AskUserPresentation {
            query: if query.is_empty() {
                "Please answer the following questions.".into()
            } else {
                query
            },
            questions,
        })
    }

    fn parse_question(&self, raw: &Value) -> Result<AskUserQuestion> {
        let object = raw
            .as_object()
            .ok_or_else(|| invalid("question must be an object"))?;
        let question = non_empty_string(object.get("question"), "question is required")?;
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&question)
            .to_owned();
        let header = optional_string(object.get("header"), "header must be a string")?;
        let multi_select = ["multiple", "multi_select", "multiSelect"]
            .into_iter()
            .find_map(|key| object.get(key))
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| invalid("multi_select must be boolean"))
            })
            .transpose()?
            .unwrap_or(false);
        let mut options = Vec::new();
        if let Some(raw_options) = object.get("options") {
            let raw_options = raw_options
                .as_array()
                .ok_or_else(|| invalid("options must be an array"))?;
            if !raw_options.is_empty()
                && !(2..=self.limits.max_options).contains(&raw_options.len())
            {
                return Err(invalid("options must contain 2-4 items or be empty"));
            }
            for raw_option in raw_options {
                let option = if let Some(label) = raw_option.as_str() {
                    AskUserOption {
                        label: required_text(label, "option label is required")?,
                        description: String::new(),
                        preview: String::new(),
                    }
                } else {
                    let object = raw_option
                        .as_object()
                        .ok_or_else(|| invalid("option must be a string or object"))?;
                    AskUserOption {
                        label: non_empty_string(object.get("label"), "option label is required")?,
                        description: optional_string(
                            object.get("description"),
                            "description must be a string",
                        )?,
                        preview: optional_string(
                            object.get("preview"),
                            "preview must be a string",
                        )?,
                    }
                };
                options.push(option);
            }
        }
        Ok(AskUserQuestion {
            id,
            question,
            header,
            options,
            multi_select,
        })
    }

    pub fn decision_for_call(&self, call: &ToolCall) -> Result<Option<ToolDecision>> {
        if call.name != ASK_USER_TOOL_NAME {
            return Ok(None);
        }
        let args: Value = serde_json::from_str(&call.arguments)
            .map_err(|_| invalid("invalid ask_user arguments"))?;
        let presentation = self.parse_arguments(&args)?;
        Ok(Some(ToolDecision::RequestInput {
            request: InteractionRequest {
                kind: ASK_USER_TOOL_NAME.into(),
                prompt: presentation.query.clone(),
                input_schema: json!({"type":"object","required":["answers"]}),
                presentation: serde_json::to_value(presentation)
                    .map_err(|_| invalid("invalid ask_user presentation"))?,
                action: InteractionAction::ResolveTool,
            },
        }))
    }

    pub fn resolve_reply(&self, args: &Value, payload: &Value) -> Result<InteractionDecision> {
        let presentation = self.parse_arguments(args)?;
        let raw_answers = if args.get("questions").is_some() {
            structured_answers(payload)?
        } else {
            let answer = payload
                .get("answer")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invalid("answer is required"))?;
            let mut values = Map::new();
            values.insert("question".into(), Value::String(answer.into()));
            values
        };
        let mut normalized = Map::new();
        let mut result = Vec::new();
        for question in &presentation.questions {
            let value = raw_answers
                .get(&question.id)
                .or_else(|| raw_answers.get(&question.question))
                .ok_or_else(|| invalid("answer all questions"))?;
            let normalized_value = if question.multi_select {
                let values = value
                    .as_array()
                    .ok_or_else(|| invalid("multi-select answer must be an array"))?;
                if values.is_empty() {
                    return Err(invalid("answer must not be empty"));
                }
                Value::Array(
                    values
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(|value| required_text(value, "answer must not be empty"))
                                .transpose()
                                .and_then(|value| {
                                    value
                                        .map(Value::String)
                                        .ok_or_else(|| invalid("answer must be a string"))
                                })
                        })
                        .collect::<Result<Vec<_>>>()?,
                )
            } else {
                Value::String(required_text(
                    value
                        .as_str()
                        .ok_or_else(|| invalid("answer must be a string"))?,
                    "answer must not be empty",
                )?)
            };
            if !question.options.is_empty()
                && match &normalized_value {
                    Value::String(value) => value == "Other",
                    Value::Array(values) => values.iter().any(|value| value == "Other"),
                    _ => false,
                }
            {
                return Err(invalid("Other requires a non-empty custom answer"));
            }
            let display = match &normalized_value {
                Value::String(value) => value.clone(),
                Value::Array(values) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => unreachable!(),
            };
            result.push(format!("\"{}\"=\"{}\"", question.question, display));
            normalized.insert(question.id.clone(), normalized_value);
        }
        if normalized.len() != raw_answers.len() {
            return Err(invalid("answers contain unknown question ids"));
        }
        Ok(InteractionDecision::Resolve {
            input: Value::Object(normalized),
            tool_result: Value::String(format!(
                "User has answered your questions: {}. You can now continue with the user's answers in mind.",
                result.join(", ")
            )),
        })
    }
}

fn structured_answers(payload: &Value) -> Result<Map<String, Value>> {
    if let Some(answers) = payload.get("answers").and_then(Value::as_object) {
        return Ok(answers.clone());
    }
    if let Some(answer) = payload.get("answer").and_then(Value::as_str) {
        let parsed: Value =
            serde_json::from_str(answer).map_err(|_| invalid("structured answers required"))?;
        if let Some(answers) = parsed.get("answers").and_then(Value::as_object) {
            return Ok(answers.clone());
        }
    }
    Err(invalid("answers object required"))
}

fn required_text(value: &str, message: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        Err(invalid(message))
    } else {
        Ok(value.to_owned())
    }
}

fn non_empty_string(value: Option<&Value>, message: &str) -> Result<String> {
    required_text(
        value
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(message))?,
        message,
    )
}

fn optional_string(value: Option<&Value>, message: &str) -> Result<String> {
    match value {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid(message)),
    }
}

fn invalid(message: impl Into<String>) -> RuntimeError {
    RuntimeError::new(ErrorKind::InvalidInput, message)
}

#[derive(Clone)]
pub struct AskUserCapability {
    spec: AskUserSpec,
}

impl AskUserCapability {
    pub fn new(spec: AskUserSpec) -> Self {
        Self { spec }
    }
}

impl CapabilityProvider for AskUserCapability {
    fn contribute(&self, catalog: &mut ToolCatalog) -> Result<()> {
        catalog.register(Arc::new(AskUserTool), self.spec.tool_info())?;
        Ok(())
    }
}

struct AskUserTool;

#[async_trait]
impl ContextualTool for AskUserTool {
    fn name(&self) -> &str {
        ASK_USER_TOOL_NAME
    }

    async fn invoke(&self, _ctx: &ToolExecutionContext, _args: Value) -> Result<Value> {
        Err(RuntimeError::new(
            ErrorKind::Conflict,
            "ask_user must be resolved through an interaction reply",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_python_and_rust_question_shapes() {
        let spec = AskUserSpec::default();
        let parsed = spec
            .parse_arguments(&json!({"query":"Choose", "questions":[
                {"question":"Language?","options":[{"label":"Rust"},{"label":"Python"}]},
                {"id":"checks","question":"Checks?","options":["unit","lint"],"multiple":true}
            ]}))
            .unwrap();
        assert_eq!(parsed.questions[0].id, "Language?");
        assert!(parsed.questions[1].multi_select);
    }

    #[test]
    fn enforces_python_product_limits() {
        let spec = AskUserSpec::default();
        assert!(spec.parse_arguments(&json!({"questions":[]})).is_err());
        assert!(spec
            .parse_arguments(&json!({"questions":[
                {"question":"1"},{"question":"2"},{"question":"3"},{"question":"4"},{"question":"5"}
            ]}))
            .is_err());
        assert!(spec
            .parse_arguments(&json!({"questions":[{"question":"q","options":["one"]}]}))
            .is_err());
    }

    #[test]
    fn resolves_structured_answer_without_invoking_tool() {
        let spec = AskUserSpec::default();
        let decision = spec.resolve_reply(
            &json!({"query":"Choose", "questions":[{"id":"language","question":"Language?","options":["Rust","Python"]}]}),
            &json!({"answers":{"language":"Rust"}}),
        ).unwrap();
        assert!(matches!(decision, InteractionDecision::Resolve { .. }));
    }

    #[test]
    fn rejects_ui_other_without_custom_text() {
        let spec = AskUserSpec::default();
        let args = json!({
            "query":"Choose",
            "questions":[{"id":"q","question":"Choice?","options":["A","B"]}]
        });
        assert!(spec
            .resolve_reply(&args, &json!({"answers":{"q":"Other"}}))
            .is_err());
    }
}
