//! `MemUpdateChecker` — the port of
//! `openjiuwen/core/memory/manage/update/mem_update_checker.py`.
//!
//! Before a batch of fresh fragments is written, the fragment manager asks the
//! model whether each new item is redundant with, conflicting with, or
//! independent of the ones already stored, and turns the answer into the add /
//! delete list it then executes
//! (`manage/index/fragment_memory_manager.py:161-196`). The prompt is Y07's
//! `memory_update_check` template; this file is the call and its parsing.
//!
//! # Divergences (documented)
//!
//! 1. **The dictionary inputs are ordered.** Upstream takes `Dict[str, str]`
//!    and reverses the *new* lines before joining them
//!    ([`format_input`], `:94`), so the order of `new_memories` is observable in
//!    the prompt. A `BTreeMap` would sort the ids and lose it, so the port takes
//!    [`IndexMap`] — the crate's type for an insertion-ordered map
//!    (`graph/graph.rs:167` uses it for the same reason).
//! 2. **`base_chat_model` is an `Option<&Model>`.** Upstream annotates `Model`
//!    and still guards `if not base_chat_model` (`:149`), because its caller
//!    passes the manager's optional `llm` straight through
//!    (`fragment_memory_manager.py:167`). The port's `Option` is that guard's
//!    type.
//! 3. **`retries` is an argument, not a default.** Upstream declares
//!    `retries: int = 3`; Rust has no default arguments, so [`DEFAULT_RETRIES`]
//!    is the constant the caller passes (the fragment manager never overrides
//!    it).
//! 4. **The model call propagates, the parse does not.** Upstream's `try` guards
//!    `(KeyError, ValueError)` only (`:193`), so a model failure is not caught
//!    and escapes `check`. The port's `?` on
//!    [`Model::invoke_default`] is the same escape; the parse step cannot fail
//!    at all (the port's [`JsonOutputParser::parse`] answers `Null` on a parse
//!    failure rather than raising), and a *validation* failure of one item is
//!    the retry trigger, as upstream's pydantic `ValidationError` is a
//!    `ValueError`.
//! 5. **`_format_input` is [`format_input`] and public.** Upstream's private
//!    module-level helper; the port exposes it so the reversed-new-lines rule
//!    (divergence 1) is testable on its own.
//! 6. **The `processed_new_ids` set is not carried.** Upstream fills it
//!    (`:238-242`) and never reads it; the port drops it.
//! 7. **`info`/`debug` tracing is dropped, the two warnings are not.** The
//!    `memory_logger.debug` calls (`:150`, `:164`, `:184`, `:209`, `:246`,
//!    `:270`) and the `info` in the caller carry no behaviour; the
//!    parse-error warning and the after-retries error (`:218`, `:225`) are kept
//!    as `log::warn!` / `log::error!`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::common::exception::BaseError;
use crate::memory::long_term::prompts::prompt_applier::PromptApplier;
use crate::models::json_output_parser::JsonOutputParser;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::output_parser::BaseOutputParser;

// ---- the vocabulary (mem_update_checker.py:22-76) ----

/// Python `CheckResult` (`:22`) — what the model decided about one new memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    /// `redundant` — an old memory already says it; the new one is dropped.
    Redundant,
    /// `conflicting` — the new one replaces the related old ones.
    Conflicting,
    /// `none` — no overlap; the new one is added.
    None,
}

/// Python `MemoryStatus` (`:30`) — what to do with one memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    /// `add`.
    Add,
    /// `delete`.
    Delete,
}

/// Python `MemoryActionItem` (`:37`) — one id with the action to take on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryActionItem {
    /// `id` — the memory's id, new or old.
    pub id: String,
    /// `content` — the memory's text.
    pub content: String,
    /// `status` — [`MemoryStatus::Add`] for a new memory,
    /// [`MemoryStatus::Delete`] for an old one a conflict displaces.
    pub status: MemoryStatus,
}

/// Python `MemCheckItem` (`:56`) — one item of the model's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemCheckItem {
    /// `info_id` — the new memory the model looked at.
    pub info_id: String,
    /// `info_text` — its text, as the model echoed it.
    pub info_text: String,
    /// `result` — redundant / conflicting / none.
    pub result: CheckResult,
    /// `related_infos` — `{id: content}` of the old memories behind a
    /// `conflicting` verdict, empty otherwise (`:75-76`).
    #[serde(default)]
    pub related_infos: IndexMap<String, String>,
}

/// `retries: int = 3` (`:131`) — the number of attempts [`MemUpdateChecker::check`]
/// makes before giving up and adding everything (divergence 3).
pub const DEFAULT_RETRIES: usize = 3;

// ---- _format_input (mem_update_checker.py:79) ----

/// `_format_input` (`:79-103`) — the two prompt blocks, `id: content` per line.
///
/// The new lines are reversed (`:94`) and the old ones are not, which is why
/// the inputs are ordered (divergence 1).
pub fn format_input(
    new_memories: &IndexMap<String, String>,
    old_memories: &IndexMap<String, String>,
) -> (String, String) {
    let mut new_lines: Vec<String> = new_memories
        .iter()
        .map(|(mem_id, content)| format!("{mem_id}: {content}"))
        .collect();
    new_lines.reverse();
    let new_info_str = new_lines.join("\n");

    let old_info_str = old_memories
        .iter()
        .map(|(mem_id, content)| format!("{mem_id}: {content}"))
        .collect::<Vec<_>>()
        .join("\n");

    (new_info_str, old_info_str)
}

// ---- MemUpdateChecker (mem_update_checker.py:106) ----

/// Python `MemUpdateChecker` (`:106`).
///
/// Upstream's `__init__` holds `PromptApplier()` — the singleton, so the same
/// applier the engine uses (divergence 1 of
/// [`PromptApplier`](crate::memory::long_term::prompts::prompt_applier::PromptApplier)).
/// The port holds an [`Arc`](std::sync::Arc) instead: [`new`](Self::new) takes
/// the engine's shared handle, and [`Default`] builds one over the shipped
/// templates, which is what upstream's zero-argument construction amounts to.
pub struct MemUpdateChecker {
    /// Upstream's `self._prompt_applier` (`:124`).
    prompt_applier: std::sync::Arc<PromptApplier>,
}

impl Default for MemUpdateChecker {
    fn default() -> Self {
        Self::new(std::sync::Arc::new(PromptApplier::new()))
    }
}

impl MemUpdateChecker {
    /// `MemUpdateChecker()` (`:122-124`) — over the caller's applier (the
    /// engine's, when it has one), rather than the singleton upstream reads.
    pub fn new(prompt_applier: std::sync::Arc<PromptApplier>) -> Self {
        Self { prompt_applier }
    }

    /// `check` (`:126-276`) — the add / delete list for `new_memories` against
    /// `old_memories`.
    ///
    /// With no model, or after `retries` failed parses, every new memory is
    /// `add` (`:149-159`, `:216-234`); with a model, one substraction of the
    /// `memory_update_check` prompt is parsed into [`MemCheckItem`]s and mapped
    /// (`:236-276`). A model failure escapes (divergence 4).
    pub async fn check(
        &self,
        new_memories: &IndexMap<String, String>,
        old_memories: &IndexMap<String, String>,
        base_chat_model: Option<&Model>,
        retries: usize,
    ) -> Result<Vec<MemoryActionItem>, BaseError> {
        // `if not base_chat_model: … return [ADD …]` (`:149-159`). The debug
        // log and the duplicate-id log next to it are dropped (divergence 7).
        let Some(model) = base_chat_model else {
            return Ok(all_add(new_memories));
        };

        // `new_info_str, old_info_str = _format_input(…)` (`:171`).
        let (new_info_str, old_info_str) = format_input(new_memories, old_memories);

        // `self._prompt_applier.apply("memory_update_check", {…})` (`:174-180`).
        let user_prompt = self.prompt_applier.apply(
            "memory_update_check",
            &json!({
                "new_information": new_info_str,
                "old_information": old_info_str,
            }),
        )?;

        // `messages = [{"role": "user", "content": user_prompt}]` (`:182`).
        let messages = vec![BaseMessage {
            role: "user".to_string(),
            content: Value::String(user_prompt),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];

        // `parser = JsonOutputParser()` (`:190`).
        let parser = JsonOutputParser::default();
        // `check_results = []` (`:191`) — declared outside the attempt loop and
        // **not** reset between attempts, exactly as upstream: a retry that
        // follows a partially parsed answer keeps the items the failed attempt
        // already pushed.
        let mut check_results: Vec<MemCheckItem> = Vec::new();

        // `for attempt in range(retries)` (`:193`).
        for attempt in 0..retries {
            // `await base_chat_model.invoke(messages=messages)` (`:195`) — a
            // model error is not a `KeyError`/`ValueError`, so it escapes
            // (divergence 4).
            let response = model.invoke_default(&messages, None).await?;
            // `parsed_result = await parser.parse(response.content)` (`:196`).
            let parsed = parser.parse(&Value::String(response.content_str()))?;

            // `if isinstance(parsed_result, dict): [parsed_result]`
            // `elif not isinstance(parsed_result, list): continue` (`:198-202`).
            let items = match parsed {
                Value::Object(_) => vec![parsed],
                Value::Array(items) => items,
                // Neither a batch nor a single object (`null` from a parse
                // failure, a bare string, a number): try again.
                _ => continue,
            };

            // `for item in parsed_result: MemCheckItem.model_validate(item)`
            // (`:205-207`) — the first item that does not validate aborts the
            // attempt with the pydantic-equivalent error.
            let mut parse_error: Option<String> = None;
            for item in items {
                match serde_json::from_value::<MemCheckItem>(item) {
                    Ok(check_item) => check_results.push(check_item),
                    Err(err) => {
                        parse_error = Some(err.to_string());
                        break;
                    }
                }
            }

            match parse_error {
                // `break` (`:214`).
                None => break,
                Some(err) => {
                    if attempt + 1 < retries {
                        // `memory_logger.warning(… retrying (n/retries) …)`
                        // (`:218-222`).
                        log::warn!(
                            "[memory] Memory check parse error, retrying ({}/{}): {err}",
                            attempt + 1,
                            retries
                        );
                        continue;
                    }
                    // `memory_logger.error("Memory check failed after retries")`
                    // (`:225-229`), then all-ADD (`:231-234`).
                    log::error!("[memory] Memory check failed after retries: {err}");
                    return Ok(all_add(new_memories));
                }
            }
        }

        // `Map check results to action items` (`:236-276`).
        Ok(action_items(&check_results, new_memories, old_memories))
    }
}

/// The all-`add` fallback (`:156-159`, `:231-234`).
fn all_add(new_memories: &IndexMap<String, String>) -> Vec<MemoryActionItem> {
    new_memories
        .iter()
        .map(|(mem_id, content)| MemoryActionItem {
            id: mem_id.clone(),
            content: content.clone(),
            status: MemoryStatus::Add,
        })
        .collect()
}

/// The check-result → action-item mapping (`:236-276`).
fn action_items(
    check_results: &[MemCheckItem],
    new_memories: &IndexMap<String, String>,
    old_memories: &IndexMap<String, String>,
) -> Vec<MemoryActionItem> {
    let mut action_items = Vec::new();

    for check_item in check_results {
        let new_id = &check_item.info_id;

        match check_item.result {
            // `redundant`: skip, don't add to results (`:244-250`).
            CheckResult::Redundant => continue,
            // `conflicting`: add the new memory, delete the related old ones
            // that are actually stored (`:252-263`).
            CheckResult::Conflicting => {
                let new_content = new_content(new_memories, check_item);
                action_items.push(MemoryActionItem {
                    id: new_id.clone(),
                    content: new_content,
                    status: MemoryStatus::Add,
                });
                for (old_id, old_content) in &check_item.related_infos {
                    if old_memories.contains_key(old_id) {
                        action_items.push(MemoryActionItem {
                            id: old_id.clone(),
                            content: old_content.clone(),
                            status: MemoryStatus::Delete,
                        });
                    }
                }
            }
            // `none`: add the new memory (`:265-268`).
            CheckResult::None => {
                let new_content = new_content(new_memories, check_item);
                action_items.push(MemoryActionItem {
                    id: new_id.clone(),
                    content: new_content,
                    status: MemoryStatus::Add,
                });
            }
        }
    }

    action_items
}

/// `new_memories.get(new_id, check_item.info_text)` (`:255`, `:267`) — the
/// caller's content when it has one, the model's echo otherwise.
fn new_content(new_memories: &IndexMap<String, String>, check_item: &MemCheckItem) -> String {
    new_memories
        .get(&check_item.info_id)
        .cloned()
        .unwrap_or_else(|| check_item.info_text.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::client::BaseModelClient;
    use crate::models::message::AssistantMessage;
    use crate::models::AssistantMessageChunk;
    use crate::models::ModelClientConfig;
    use crate::tools::tool_info::ToolInfo;
    use futures::Stream;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};

    /// A `BaseModelClient` answering one canned text, or a rotating list of
    /// them (the last repeats) — enough to drive `check` without a live HTTP
    /// endpoint (the `StubClient` pattern of `single_agent/react_agent.rs`).
    struct StubClient {
        responses: Vec<String>,
        calls: Arc<Mutex<usize>>,
    }

    #[async_trait::async_trait]
    impl BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let mut calls = self.calls.lock().unwrap();
            let index = (*calls).min(self.responses.len() - 1);
            *calls += 1;
            Ok(AssistantMessage::new(&self.responses[index]))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// A model answering the canned responses in order.
    fn stub_model(responses: &[&str]) -> (Model, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        let model = Model::with_client(
            Box::new(StubClient {
                responses: responses.iter().map(|r| r.to_string()).collect(),
                calls: calls.clone(),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        (model, calls)
    }

    fn maps(
        new: &[(&str, &str)],
        old: &[(&str, &str)],
    ) -> (IndexMap<String, String>, IndexMap<String, String>) {
        let new_memories = new
            .iter()
            .map(|(id, c)| (id.to_string(), c.to_string()))
            .collect();
        let old_memories = old
            .iter()
            .map(|(id, c)| (id.to_string(), c.to_string()))
            .collect();
        (new_memories, old_memories)
    }

    #[test]
    fn format_input_reverses_the_new_lines_and_not_the_old_ones() {
        // `:91-101` — `new_info_lines[::-1]` (`:94`) over insertion order.
        let (new_memories, old_memories) = maps(
            &[("1", "first"), ("2", "second"), ("3", "third")],
            &[("a", "alpha"), ("b", "beta")],
        );
        assert_eq!(
            format_input(&new_memories, &old_memories),
            (
                "3: third\n2: second\n1: first".to_string(),
                "a: alpha\nb: beta".to_string(),
            )
        );
    }

    #[test]
    fn format_input_of_no_memories_is_two_empty_strings() {
        // `"\n".join([])` (`:95`, `:101`).
        let (new_memories, old_memories) = maps(&[], &[]);
        assert_eq!(
            format_input(&new_memories, &old_memories),
            (String::new(), String::new())
        );
    }

    #[tokio::test]
    async fn without_a_model_every_new_memory_is_added() {
        // `:149-159` — the no-LLM fast path.
        let (new_memories, old_memories) =
            maps(&[("1", "likes tea"), ("2", "lives in Berlin")], &[]);
        let checker = MemUpdateChecker::default();

        let items = checker
            .check(&new_memories, &old_memories, None, DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(
            items,
            vec![
                MemoryActionItem {
                    id: "1".to_string(),
                    content: "likes tea".to_string(),
                    status: MemoryStatus::Add,
                },
                MemoryActionItem {
                    id: "2".to_string(),
                    content: "lives in Berlin".to_string(),
                    status: MemoryStatus::Add,
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_redundant_item_is_dropped() {
        // `:244-250`.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, _calls) =
            stub_model(&[r#"[{"info_id": "1", "info_text": "likes tea", "result": "redundant"}]"#]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert!(items.is_empty());
    }

    #[tokio::test]
    async fn a_conflicting_item_adds_the_new_and_deletes_the_stored_old() {
        // `:252-263` — only old ids that are actually stored are deleted.
        let (new_memories, old_memories) = maps(
            &[("1", "lives in Berlin")],
            &[("9", "lives in Munich"), ("8", "gone")],
        );
        let (model, _calls) = stub_model(&[
            r#"[{"info_id": "1", "info_text": "lives in Berlin", "result": "conflicting",
                 "related_infos": {"9": "lives in Munich", "7": "never stored"}}]"#,
        ]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(
            items,
            vec![
                MemoryActionItem {
                    id: "1".to_string(),
                    content: "lives in Berlin".to_string(),
                    status: MemoryStatus::Add,
                },
                MemoryActionItem {
                    id: "9".to_string(),
                    content: "lives in Munich".to_string(),
                    status: MemoryStatus::Delete,
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_none_item_is_added_with_the_callers_content() {
        // `:265-268` — `new_memories.get(id, info_text)` prefers the caller's
        // text over the model's echo.
        let (new_memories, old_memories) =
            maps(&[("1", "the caller's text")], &[("9", "unrelated")]);
        let (model, _calls) = stub_model(&[
            r#"[{"info_id": "1", "info_text": "the model's echo", "result": "none"}]"#,
        ]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].content, "the caller's text");
        assert_eq!(items[0].status, MemoryStatus::Add);
    }

    #[tokio::test]
    async fn a_single_object_answer_is_handled_like_a_batch() {
        // `:198-200` — a dict is wrapped in a list.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, _calls) =
            stub_model(&[r#"{"info_id": "1", "info_text": "likes tea", "result": "none"}"#]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "1");
    }

    #[tokio::test]
    async fn a_fenced_json_answer_is_parsed() {
        // The parser strips a ```json fence before `serde_json`.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, _calls) = stub_model(&[
            "```json\n[{\"info_id\": \"1\", \"info_text\": \"likes tea\", \"result\": \"none\"}]\n```",
        ]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(items.len(), 1);
    }

    #[tokio::test]
    async fn an_unparsable_answer_after_every_retry_adds_everything() {
        // `:216-234` — a validation failure on the last attempt returns all-ADD.
        let (new_memories, old_memories) = maps(
            &[("1", "likes tea"), ("2", "lives in Berlin")],
            &[("9", "enjoys tea")],
        );
        let (model, calls) = stub_model(&[r#"[{"info_id": "1"}]"#]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(*calls.lock().unwrap(), DEFAULT_RETRIES);
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.status == MemoryStatus::Add));
    }

    #[tokio::test]
    async fn a_retry_that_succeeds_answers_the_parsed_batch() {
        // `:216-223` — the parse error `continue`s to the next attempt.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, calls) = stub_model(&[
            "not json at all",
            r#"[{"info_id": "1", "info_text": "likes tea", "result": "none"}]"#,
        ]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        // "not json at all" parses to `Null` → `continue` (`:201-202`), so the
        // second attempt is the one that answers.
        assert_eq!(*calls.lock().unwrap(), 2);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "1");
    }

    #[tokio::test]
    async fn a_null_answer_through_every_retry_answers_no_actions() {
        // `:201-202` — `continue` exhausts the loop without the all-ADD
        // fallback (that is only for a caught exception), so nothing is added.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, calls) = stub_model(&["not json at all"]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), DEFAULT_RETRIES)
            .await
            .expect("check");

        assert_eq!(*calls.lock().unwrap(), DEFAULT_RETRIES);
        assert!(items.is_empty());
    }

    #[tokio::test]
    async fn zero_retries_never_calls_the_model() {
        // `range(0)` (`:193`) — divergence 3 puts the count in the caller's
        // hands.
        let (new_memories, old_memories) = maps(&[("1", "likes tea")], &[("9", "enjoys tea")]);
        let (model, calls) = stub_model(&[r#"[]"#]);

        let items = MemUpdateChecker::default()
            .check(&new_memories, &old_memories, Some(&model), 0)
            .await
            .expect("check");

        assert_eq!(*calls.lock().unwrap(), 0);
        assert!(items.is_empty());
    }

    #[test]
    fn the_wire_vocabulary_matches_upstreams() {
        // `:25-27`, `:33-34`, `:44-46`.
        assert_eq!(
            serde_json::to_value(CheckResult::Redundant).unwrap(),
            json!("redundant")
        );
        assert_eq!(
            serde_json::to_value(CheckResult::Conflicting).unwrap(),
            json!("conflicting")
        );
        assert_eq!(
            serde_json::to_value(CheckResult::None).unwrap(),
            json!("none")
        );
        assert_eq!(
            serde_json::to_value(MemoryStatus::Add).unwrap(),
            json!("add")
        );
        assert_eq!(
            serde_json::to_value(MemoryStatus::Delete).unwrap(),
            json!("delete")
        );
    }

    #[test]
    fn a_check_item_without_related_infos_defaults_them_empty() {
        // `related_infos: Dict[str, str] = Field(default_factory=dict)` (`:75`).
        let item: MemCheckItem = serde_json::from_value(json!({
            "info_id": "1",
            "info_text": "likes tea",
            "result": "none",
        }))
        .unwrap();
        assert!(item.related_infos.is_empty());
    }
}
