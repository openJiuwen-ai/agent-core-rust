//! `MemoryAnalyzer` — the port of
//! `openjiuwen/core/memory/process/extract/memory_analyzer.py`.
//!
//! The first of the write path's two model calls: it hands the conversation to
//! the `memory_analysis_prompt` template (Y07) and reads back whether there is
//! anything worth keeping, which user variables to record, and a one-paragraph
//! summary. [`Generator::gen_all_memory`](super::generation::Generator::gen_all_memory)
//! takes the first answer's `variables` and `summary` and uses the third to
//! decide whether to run the fragment extraction at all.
//!
//! # Divergences (documented)
//!
//! 1. **The prompt applier is a parameter.** Upstream writes `PromptApplier()`
//!    (`:73`) and gets the process-wide singleton, so its parsed templates are
//!    cached across calls; the port has no singleton (D6, §5.2), so the caller
//!    passes its own — which is what keeps that caching
//!    ([`MemUpdateChecker`](crate::memory::long_term::manage::update::mem_update_checker::MemUpdateChecker)
//!    takes the same shape).
//! 2. **The three keyword-only arguments are typed, not `**kwargs` defaults.**
//!    Upstream declares `scope_config=None`, `forbidden_variables=""` and
//!    `retries=3` after a `*` (`:38-40`); Rust has no default arguments, so the
//!    first stays an `Option`, the second is a `&str` (the engine always passes
//!    a string, `long_term_memory.py:647`) and the third is
//!    [`DEFAULT_RETRIES`].
//! 3. **`model_validate` failure retries; upstream lets it escape.** Upstream's
//!    `try` catches `json.JSONDecodeError` only (`:98`), so a well-formed answer
//!    of the wrong shape (`null`, a list, a field of the wrong type) raises
//!    `ValidationError` out of `analyze` and out of `gen_all_memory`
//!    (`generation.py:63`). The port's
//!    [`JsonOutputParser::parse`](crate::models::json_output_parser::JsonOutputParser::parse)
//!    cannot fail — it answers `Null` — so the two cases are one, and the port
//!    treats both as the retry trigger, the same reading
//!    [`MemUpdateChecker`](crate::memory::long_term::manage::update::mem_update_checker) takes
//!    (its divergence 4). A *model* failure still escapes (`?`), as upstream's
//!    would.
//! 4. **`MemoryAnalyzerResult` is a serde struct.** Upstream's pydantic model
//!    (`:20-23`) has a default for every field and coerces on construction; the
//!    port's derives `Deserialize` with `#[serde(default)]` on each field
//!    (coercion does not exist, divergence 3).
//! 5. **The two variable tables are rendered as Python's `json.dumps` would.**
//!    [`python_json_dumps`] reproduces the default separators (`", "` / `": "`)
//!    and the raw non-ASCII of `ensure_ascii=False`, because the rendering lands
//!    *inside the prompt*. The crate has such a helper
//!    (`workflow/components/llm/llm_comp.rs`), but the memory layer may not name
//!    an upper layer, so this is a private copy.
//! 6. **`info`/`debug` tracing is dropped, the two logged outcomes are not.**
//!    The empty-batch warning (`:43-47`) and the after-retries error (`:101-105`)
//!    are kept as `log::warn!` / `log::error!`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::common::exception::BaseError;
use crate::memory::long_term::config::{AgentMemoryConfig, MemoryScopeConfig};
use crate::memory::long_term::prompts::prompt_applier::PromptApplier;
use crate::models::json_output_parser::JsonOutputParser;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::output_parser::BaseOutputParser;

// ---- the answer's vocabulary (memory_analyzer.py:15-23) ----

/// Python `VariableResult` (`:15`) — one variable the model read out of the
/// conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableResult {
    /// `variable_key`, default `""`.
    #[serde(default)]
    pub variable_key: String,
    /// `variable_value`, default `""`.
    #[serde(default)]
    pub variable_value: String,
}

/// Python `MemoryAnalyzerResult` (`:20`) — the analysis of one batch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryAnalyzerResult {
    /// `has_key_information`, default `false` — whether the fragment
    /// extraction is worth running.
    #[serde(default)]
    pub has_key_information: bool,
    /// `variables`, default `[]` — empty when the batch said nothing new.
    #[serde(default)]
    pub variables: Vec<VariableResult>,
    /// `summary`, default `""` — blanked out unless both long-term memory and
    /// summary memory are on (`:95-96`).
    #[serde(default)]
    pub summary: String,
}

/// `retries: int = 3` (`:40`) — the number of attempts [`MemoryAnalyzer::analyze`]
/// makes before answering the all-default result (divergence 2).
pub const DEFAULT_RETRIES: usize = 3;

/// The `""` of `forbidden_variables` (`:39`) is spelled `"None"` in the prompt
/// (`:72`).
const FORBIDDEN_VARIABLES_NONE: &str = "None";

// ---- MemoryAnalyzer (memory_analyzer.py:26) ----

/// Python `MemoryAnalyzer` (`:26`).
///
/// Stateless — upstream's `__init__` is `pass` (`:27-28`) and the one method is
/// a `@staticmethod`, so the port keeps it a bare type with an associated
/// function.
pub struct MemoryAnalyzer;

impl MemoryAnalyzer {
    /// `analyze` (`:30-107`) — the model's reading of one batch.
    ///
    /// `Ok(None)` is upstream's `None` for an empty batch (`:42-48`); the
    /// all-default result is what `retries` exhausted answers (`:107`).
    #[allow(clippy::too_many_arguments)]
    pub async fn analyze(
        prompt_applier: &PromptApplier,
        messages: &[BaseMessage],
        history_messages: &[BaseMessage],
        base_chat_model: &Model,
        memory_config: &AgentMemoryConfig,
        summary_max_token: i64,
        scope_config: Option<&MemoryScopeConfig>,
        forbidden_variables: &str,
        retries: usize,
    ) -> Result<Option<MemoryAnalyzerResult>, BaseError> {
        // `if len(messages) == 0: … return None` (`:42-48`).
        if messages.is_empty() {
            log::warn!(
                "[memory] No messages to analyze, messages_len={}",
                messages.len()
            );
            return Ok(None);
        }

        // `history` / `conversation` — `f"{msg.role}: {msg.content}\n"` per
        // message (`:50-55`).
        let mut history = String::new();
        for message in history_messages {
            history.push_str(&format!("{}: {}\n", message.role, message.content_str()));
        }
        let mut conversation = String::new();
        for message in messages {
            conversation.push_str(&format!("{}: {}\n", message.role, message.content_str()));
        }

        // `variables_description` / `variables_output_format` (`:57-68`).
        let mut variables_description = Vec::new();
        let mut variables_output_format = Vec::new();
        for param in &memory_config.mem_variables {
            variables_description.push(json!({
                "variable_key": param.name,
                "variable_value": param.description,
            }));
            variables_output_format.push(json!({
                "variable_key": param.name,
                "variable_value": "",
            }));
        }
        let variables_description_json = python_json_dumps(&Value::Array(variables_description));
        let variables_output_format_json =
            python_json_dumps(&Value::Array(variables_output_format));
        let has_variable = !memory_config.mem_variables.is_empty();
        let forbidden_variables = if forbidden_variables.is_empty() {
            FORBIDDEN_VARIABLES_NONE
        } else {
            forbidden_variables
        };

        // `PromptApplier().apply("memory_analysis_prompt", {…})` (`:73-87`).
        let prompt_content = prompt_applier.apply(
            "memory_analysis_prompt",
            &json!({
                "history": history,
                "conversation": conversation,
                "has_variable": has_variable,
                "variables_define_template": variables_description_json,
                "variables_output_template": variables_output_format_json,
                "forbidden_variables": forbidden_variables,
                "max_message_token": summary_max_token,
                "user_profile_definition": scope_definition(scope_config, |c| {
                    &c.user_profile_definition
                }),
                "semantic_memory_definition": scope_definition(scope_config, |c| {
                    &c.semantic_memory_definition
                }),
                "episodic_memory_definition": scope_definition(scope_config, |c| {
                    &c.episodic_memory_definition
                }),
            }),
        )?;

        // `model_input = [{"role": "user", "content": prompt_content}]` (`:88`).
        let model_input = vec![BaseMessage {
            role: "user".to_string(),
            content: Value::String(prompt_content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];

        // `parser = JsonOutputParser()` (`:89`).
        let parser = JsonOutputParser::default();

        // `for attempt in range(retries)` (`:90`).
        for attempt in 0..retries {
            // `await base_chat_model.invoke(messages=model_input)` (`:92`) — a
            // model failure is not a JSON decode error upstream either, so it
            // escapes (divergence 3).
            let response = base_chat_model.invoke_default(&model_input, None).await?;
            // `await parser.parse(response.content)` (`:93`).
            let parsed = parser.parse(&Value::String(response.content_str()))?;

            // `MemoryAnalyzerResult.model_validate(res)` (`:94`) — every field
            // has a default, so only a shape that is not an object (or a field
            // of the wrong type) fails.
            match serde_json::from_value::<MemoryAnalyzerResult>(parsed) {
                Ok(mut analyze_result) => {
                    // `if not enable_long_term_mem or not enable_summary_memory:
                    // analyze_result.summary = ""` (`:95-96`).
                    if !memory_config.enable_long_term_mem || !memory_config.enable_summary_memory {
                        analyze_result.summary = String::new();
                    }
                    return Ok(Some(analyze_result));
                }
                Err(error) => {
                    // `if attempt < retries - 1: continue` (`:99-100`).
                    if attempt + 1 < retries {
                        continue;
                    }
                    log::error!("[memory] Categories model output format error: {error}");
                }
            }
        }

        // `return MemoryAnalyzerResult()` (`:107`) — every field defaulted.
        Ok(Some(MemoryAnalyzerResult::default()))
    }
}

/// `scope_config.user_profile_definition or "" if scope_config else ""`
/// (`:83-85`) — the definition of one memory type, or `""`.
fn scope_definition(
    scope_config: Option<&MemoryScopeConfig>,
    field: fn(&MemoryScopeConfig) -> &str,
) -> String {
    scope_config
        .map(|config| field(config).to_string())
        .unwrap_or_default()
}

/// Python `json.dumps(value, ensure_ascii=False)` (divergence 5) — the default
/// separators and no ASCII escaping, so a rendered variable table matches the
/// one upstream puts into the prompt.
fn python_json_dumps(value: &Value) -> String {
    let mut buffer = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, PythonJsonFormatter);
    value
        .serialize(&mut serializer)
        .expect("serialising a Value into a Vec cannot fail");
    String::from_utf8(buffer).expect("serde_json emits UTF-8")
}

/// Python's default `json.dumps` separators: `", "` between items and `": "`
/// after a key (`ensure_ascii=False` comes free — serde_json never escapes
/// non-ASCII).
struct PythonJsonFormatter;

impl serde_json::ser::Formatter for PythonJsonFormatter {
    fn begin_array_value<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if !first {
            writer.write_all(b", ")?;
        }
        Ok(())
    }

    fn begin_object_key<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if !first {
            writer.write_all(b", ")?;
        }
        Ok(())
    }

    fn begin_object_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        writer.write_all(b": ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_json_dumps_matches_pythons_default_separators() {
        // Python: `json.dumps([{"variable_key": "a", "variable_value": "b"}])`.
        assert_eq!(
            python_json_dumps(&json!([{"variable_key": "a", "variable_value": "b"}])),
            r#"[{"variable_key": "a", "variable_value": "b"}]"#
        );
        // `ensure_ascii=False` — non-ASCII is emitted raw.
        assert_eq!(
            python_json_dumps(&json!([{"variable_key": "姓名", "variable_value": ""}])),
            r#"[{"variable_key": "姓名", "variable_value": ""}]"#
        );
        // `json.dumps([])` of an empty variable list.
        assert_eq!(python_json_dumps(&Value::Array(Vec::new())), "[]");
    }

    #[test]
    fn the_result_answers_upstreams_defaults_for_an_empty_object() {
        // `MemoryAnalyzerResult.model_validate({})` — every field defaulted.
        let result: MemoryAnalyzerResult = serde_json::from_value(json!({})).expect("empty");
        assert_eq!(result, MemoryAnalyzerResult::default());
        assert!(!result.has_key_information);
        assert!(result.variables.is_empty());
        assert!(result.summary.is_empty());
    }

    #[test]
    fn a_non_object_answer_does_not_validate() {
        // `null` is a parse failure upstream (divergence 3), so it must not
        // deserialize into the result.
        assert!(serde_json::from_value::<MemoryAnalyzerResult>(Value::Null).is_err());
        assert!(serde_json::from_value::<MemoryAnalyzerResult>(json!([1, 2])).is_err());
        // A field of the wrong type is the `ValidationError` upstream raises.
        assert!(
            serde_json::from_value::<MemoryAnalyzerResult>(json!({"has_key_information": "yes"}))
                .is_err()
        );
    }

    #[test]
    fn scope_definition_is_empty_without_a_scope_config() {
        // `… or "" if scope_config else ""` (`:83-85`).
        assert_eq!(scope_definition(None, |c| &c.user_profile_definition), "");
        let config = MemoryScopeConfig::default();
        assert_eq!(
            scope_definition(Some(&config), |c| &c.user_profile_definition),
            config.user_profile_definition
        );
    }
}
