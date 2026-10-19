//! `LongTermMemoryExtractor` — the port of
//! `openjiuwen/core/memory/process/extract/long_term_memory_extractor.py`.
//!
//! The write path's second model call: it hands the conversation to the
//! `fragment_memory_prompt` template (Y07) and reads back the fragments to
//! store, grouped by category, plus any explicit instruction the user gave
//! ("remember that …", "forget that …"). The answer is the raw `dict` upstream
//! and a JSON object here —
//! [`Generator::get_fragment_memory_unit`](super::generation::Generator) is the
//! one consumer and reads it field by field.
//!
//! # Divergences (documented)
//!
//! 1. **The prompt applier is a parameter.** Upstream writes `PromptApplier()`
//!    (`:38`) and gets the process-wide singleton; the port has no singleton
//!    (D6, §5.2), so the caller passes its own — the same shape
//!    [`MemoryAnalyzer::analyze`](super::memory_analyzer::MemoryAnalyzer::analyze)
//!    takes.
//! 2. **`scope_config` is an `Option` and `retries` an argument.** Upstream's
//!    signature declares `scope_config: MemoryScopeConfig` and still tests
//!    `if not scope_config:` (`:34`), because its caller passes the engine's
//!    possibly-absent scope config (`generation.py:115`); Rust has no default
//!    arguments, so `retries=3` (`:23`) becomes [`DEFAULT_RETRIES`].
//! 3. **The answer is a `Value`, and it is `{}` — not an exception — when the
//!    model never answers in the expected shape.** Upstream returns the parsed
//!    `dict` (`:57`) and `{}` after `retries` (`:66`); the port keeps both
//!    shapes, and reads the `Null` its infallible
//!    [`JsonOutputParser::parse`](crate::models::json_output_parser::JsonOutputParser::parse)
//!    answers for a failed parse as upstream's `JSONDecodeError` channel: only
//!    that value is logged as a format error on the last attempt, while any
//!    other non-object falls through silently, as upstream's non-`dict` case
//!    does. A *model* failure escapes (`?`), as upstream's would.
//! 4. **A message's name/role and content are rendered through the port's
//!    accessors.** `f"{msg.name or msg.role}: {msg.content}\n"` (`:28-32`)
//!    becomes [`BaseMessage::name`] when it is non-empty else `role`, and
//!    [`BaseMessage::content_str`] for the content — a non-text content renders
//!    as JSON rather than Python's `repr` (the crate-wide accessor, the same
//!    approximation `user_mem_store` documents for `json.dumps`).
//! 5. **`info`/`debug` tracing is dropped, the after-retries error is not**
//!    (`:61-65`).
//!
//! [`BaseMessage::name`]: crate::models::message::BaseMessage::name
//! [`BaseMessage::content_str`]: crate::models::message::BaseMessage::content_str

use chrono::Datelike;
use serde_json::{json, Value};

use crate::common::exception::BaseError;
use crate::memory::long_term::config::MemoryScopeConfig;
use crate::memory::long_term::manage::index::base_memory_manager::parse_timestamp_opt;
use crate::memory::long_term::process::extract::extract_params::ExtractMemoryParams;
use crate::memory::long_term::prompts::prompt_applier::PromptApplier;
use crate::models::json_output_parser::JsonOutputParser;
use crate::models::message::BaseMessage;
use crate::models::output_parser::BaseOutputParser;

/// `retries: int = 3` (`:23`) — the number of attempts
/// [`LongTermMemoryExtractor::extract_long_term_memory`] makes before answering
/// `{}` (divergence 2).
pub const DEFAULT_RETRIES: usize = 3;

/// Python `LongTermMemoryExtractor` (`:14`).
///
/// Stateless — upstream's `__init__` is `pass` (`:15-16`) and the one public
/// method is a `@staticmethod`.
pub struct LongTermMemoryExtractor;

impl LongTermMemoryExtractor {
    /// `extract_long_term_memory` (`:18-66`) — the model's fragments for one
    /// batch.
    pub async fn extract_long_term_memory(
        prompt_applier: &PromptApplier,
        extract_memory_paras: &ExtractMemoryParams<'_>,
        timestamp: &str,
        scope_config: Option<&MemoryScopeConfig>,
        retries: usize,
    ) -> Result<Value, BaseError> {
        // `reference_str` — every history message, then every batch message
        // (`:25-30`); `input_msg_str` — the batch's user messages only
        // (`:31-32`).
        let mut reference_str = String::new();
        let mut input_msg_str = String::new();
        for message in extract_memory_paras.history_messages {
            reference_str.push_str(&format!(
                "{}: {}\n",
                speaker(message),
                message.content_str()
            ));
        }
        for message in extract_memory_paras.messages {
            reference_str.push_str(&format!(
                "{}: {}\n",
                speaker(message),
                message.content_str()
            ));
            if message.role == "user" {
                input_msg_str.push_str(&format!(
                    "{}: {}\n",
                    speaker(message),
                    message.content_str()
                ));
            }
        }

        // `if not scope_config: scope_config = MemoryScopeConfig()` (`:34-35`).
        let scope_config = scope_config.cloned().unwrap_or_default();

        // `current_week = self._build_time_context(timestamp)` (`:37`).
        let current_week = Self::build_time_context(timestamp);

        // `PromptApplier().apply("fragment_memory_prompt", {…})` (`:38-49`).
        let prompt_content = prompt_applier.apply(
            "fragment_memory_prompt",
            &json!({
                "conversation_time": timestamp,
                "input_messages": input_msg_str,
                "reference_messages": reference_str,
                "user_profile_definition": scope_config.user_profile_definition,
                "semantic_memory_definition": scope_config.semantic_memory_definition,
                "episodic_memory_definition": scope_config.episodic_memory_definition,
                "current_week": current_week,
            }),
        )?;

        // `model_input = [{"role": "user", "content": prompt_content}]` (`:50`).
        let model_input = vec![BaseMessage {
            role: "user".to_string(),
            content: Value::String(prompt_content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];

        // `parser = JsonOutputParser()` (`:51`).
        let parser = JsonOutputParser::default();

        // `for attempt in range(retries)` (`:52`).
        for attempt in 0..retries {
            // `await extract_memory_paras.base_chat_model.invoke(...)` (`:54`).
            let response = extract_memory_paras
                .base_chat_model
                .invoke_default(&model_input, None)
                .await?;
            // `result = await parser.parse(response.content)` (`:55`).
            let result = parser.parse(&Value::String(response.content_str()))?;

            // `if isinstance(result, dict): return result` (`:56-57`).
            if result.is_object() {
                return Ok(result);
            }
            // A parse failure is the port's `Null` (divergence 3); on the last
            // attempt it is the format error upstream logs (`:61-65`).
            if result.is_null() && attempt + 1 == retries {
                log::error!(
                    "[memory] Long term memory extractor model output format error: the model answer is not a JSON object"
                );
            }
        }

        // `return {}` (`:66`).
        Ok(json!({}))
    }

    /// `_build_time_context` (`:68-80`) — the Monday-through-Sunday window the
    /// timestamp falls in, or the timestamp itself when it cannot be read.
    ///
    /// Upstream formats the two dates with `%m.%d` inside a Chinese sentence
    /// (`:74-78`); the port keeps the wording byte for byte.
    pub fn build_time_context(timestamp: &str) -> String {
        // Except `(ValueError, TypeError): return timestamp` (`:79-80`) — the
        // port's parser is the shared, fallible `parse_timestamp_opt`, whose
        // `None` is that arm. (The shared parser converts an offset to UTC
        // before the week is computed where upstream keeps the given offset's
        // wall clock; the engine only ever passes a naive local timestamp,
        // `long_term_memory.py:606`.)
        let Some(datetime) = parse_timestamp_opt(timestamp) else {
            return timestamp.to_string();
        };
        let weekday = datetime.weekday().num_days_from_monday() as i64;
        let monday = datetime - chrono::Duration::days(weekday);
        let sunday = monday + chrono::Duration::days(6);
        format!(
            "{}年{}月{}日(周一)～{}年{}月{}日(周日)（即{}～{}）",
            monday.year(),
            monday.month(),
            monday.day(),
            sunday.year(),
            sunday.month(),
            sunday.day(),
            monday.format("%m.%d"),
            sunday.format("%m.%d"),
        )
    }
}

/// `msg.name or msg.role` (`:28`, `:32`) — Python's `or` over an optional name.
fn speaker(message: &BaseMessage) -> &str {
    match message.name.as_deref() {
        Some(name) if !name.is_empty() => name,
        _ => &message.role,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_time_context_names_the_week_of_the_timestamp() {
        // `_build_time_context("2026-10-05 12:00:00")` — a Monday: the window is
        // that same week, `10.05` through `10.11`.
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("2026-10-05 12:00:00"),
            "2026年10月5日(周一)～2026年10月11日(周日)（即10.05～10.11）"
        );
        // A Sunday belongs to the week that started six days earlier.
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("2026-10-11 23:59:59"),
            "2026年10月5日(周一)～2026年10月11日(周日)（即10.05～10.11）"
        );
        // The month/year roll-over is the caller's, not the splitter's.
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("2026-01-01 00:00:00"),
            "2025年12月29日(周一)～2026年1月4日(周日)（即12.29～01.04）"
        );
    }

    #[test]
    fn build_time_context_answers_an_unreadable_timestamp_unchanged() {
        // `except (ValueError, TypeError): return timestamp` (`:79-80`).
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("not a timestamp"),
            "not a timestamp"
        );
        assert_eq!(LongTermMemoryExtractor::build_time_context(""), "");
    }

    #[test]
    fn the_speaker_prefers_a_non_empty_name() {
        // `msg.name or msg.role` — an empty name is falsy.
        let mut message = BaseMessage {
            role: "user".to_string(),
            content: json!("hi"),
            name: Some("Alice".to_string()),
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        assert_eq!(speaker(&message), "Alice");
        message.name = Some(String::new());
        assert_eq!(speaker(&message), "user");
        message.name = None;
        assert_eq!(speaker(&message), "user");
    }

    #[test]
    fn the_week_is_computed_in_utc_for_an_offset_timestamp() {
        // The documented divergence: an offset is converted first, so the date
        // can move. `2026-10-05T00:30:00+08:00` is 2026-10-04 in UTC — a
        // Sunday, i.e. the week before the one the wall clock names.
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("2026-10-05T00:30:00+08:00"),
            LongTermMemoryExtractor::build_time_context("2026-10-04T16:30:00Z")
        );
        // …and it is the week of the 28th, not of the 5th.
        let context = LongTermMemoryExtractor::build_time_context("2026-10-05T00:30:00+08:00");
        assert!(context.starts_with("2026年9月28日(周一)"), "{context}");
    }

    #[test]
    fn the_monday_of_a_mid_week_day_walks_back() {
        // Wednesday 2026-10-07 → Monday 2026-10-05, whatever the time of day.
        let expected = LongTermMemoryExtractor::build_time_context("2026-10-05 00:00:00");
        assert_eq!(
            LongTermMemoryExtractor::build_time_context("2026-10-07 18:00:00"),
            expected
        );
    }
}
