//! `Generator` — the port of
//! `openjiuwen/core/memory/process/extract/generation.py`.
//!
//! The write path's orchestrator: one batch goes in, the units to store come
//! out, grouped by memory type. It runs the two model calls in order
//! ([`MemoryAnalyzer::analyze`](super::memory_analyzer::MemoryAnalyzer::analyze)
//! then
//! [`LongTermMemoryExtractor::extract_long_term_memory`](super::long_term_memory_extractor::LongTermMemoryExtractor::extract_long_term_memory)),
//! turns the first answer's variables into [`VariableUnit`]s and its summary
//! into a [`SummaryUnit`], and turns the second's categories into
//! [`FragmentMemoryUnit`]s — after, for an explicit instruction, searching out
//! the memory it refers to and asking the model whether the two agree
//! (`_semantic_validation`).
//!
//! The result is what
//! [`WriteManager::add_memories`](crate::memory::long_term::manage::index::write_manager::WriteManager::add_memories)
//! consumes (`long_term_memory.py:651-657`).
//!
//! # Divergences (documented)
//!
//! 1. **`gen_all_memory(**kwargs)` is a typed request.** Upstream pulls twelve
//!    optional keys out of `**kwargs` (`:33-44`); [`GenAllMemoryRequest`] names
//!    them, which turns upstream's "absent" into "required". The five the guard
//!    tests (`:45`) are non-optional here, and the guard keeps the three that can
//!    still be empty (`messages`, `user_id`, `scope_id`). `session_id` is not
//!    carried — upstream passes and never reads it. `semantic_store` is dropped
//!    with the rest of that field
//!    ([`ExtractMemoryParams`](super::extract_params::ExtractMemoryParams)
//!    divergence 2).
//! 2. **The three `except` arms of `:118-144` are one `Err`.** All three log and
//!    early-return the same value; the port's
//!    [`categories_to_memory_unit`](Generator::categories_to_memory_unit) answers
//!    `Err` and `gen_all_memory` logs one warning and early-returns the same
//!    way. Upstream's `AttributeError` arm logs at debug (dropped by the batch
//!    convention) where the other two log warnings.
//! 3. **The prompt applier is a constructor argument.** Upstream calls
//!    `PromptApplier()` (`:304`) and gets the process-wide singleton; the port
//!    holds the caller's (D6, §5.2 — the same shape
//!    [`MemUpdateChecker`](crate::memory::long_term::manage::update::mem_update_checker::MemUpdateChecker)
//!    takes). It is also what the two model calls are handed, so their prompts
//!    come from the engine's one applier.
//! 4. **The result is a `BTreeMap`.** Upstream's `dict` is insertion-ordered;
//!    the port's map is keyed by the type's wire name, which is the shape
//!    [`AddMemoriesRequest`](crate::memory::long_term::manage::index::base_memory_manager::AddMemoriesRequest)
//!    takes and what every consumer looks a type up in. The *units* keep their
//!    order — the model's, per category — which is the one that reaches the
//!    store.
//! 5. **A category the vocabulary does not name lands as
//!    [`MemoryType::Unknown`].** Upstream's `category_to_class.get(...)` answers
//!    `None` (`:392`) and the `for unit in merged_units` loop then raises
//!    `AttributeError` on `unit.mem_type.value` (`:146`) — *outside* the guarded
//!    call, so the whole write aborts. Rust has no `None` unit, so the unknown
//!    category is named and the loop runs: it creates an empty `unknown` bucket
//!    and drops the unit (the `fragment_enable` lookup answers no).
//! 6. **The `str(...)` sites render compact JSON.** `str(mem_content)` (`:390`,
//!    `:393`) and `str(mem_dict.get("mem_instruct", "")).lower()` (`:267`) become
//!    [`python_str`], which answers a string as itself and anything else as its
//!    JSON — where Python's `str()` of a container is its `repr` (single quotes)
//!    and of `None` is `"None"`. Neither difference can change which branch is
//!    taken here: `"none"` and `"null"` are both unknown instructions.
//! 7. **Four helpers are synchronous.** Upstream's `_process_summary_data`
//!    (`:209`), `_get_fragment_memory_unit` (`:224`), `_process_proactive_memory_data`
//!    (`:255`) and `_process_extracted_data` (`:197`) await nothing but the id
//!    generator, which the port made synchronous
//!    ([`DataIdManager::generate_next_id`](crate::memory::long_term::manage::mem_model::data_id_manager::DataIdManager::generate_next_id)).
//! 8. **`_process_proactive_memory_data` has no caller.** Nothing in the package
//!    calls it (`:255`); it is mirrored because it is a distinct, self-contained
//!    transformation of the same answer rather than a guarded duplicate of one
//!    that exists.
//! 9. **`info`/`debug` tracing is dropped.**
//! 10. **The field reads are lenient where upstream's would raise.** An
//!     `old_mem` that is not a non-empty string is skipped (`:366-368`, where
//!     upstream's pydantic `SearchParams` would reject it and abort the whole
//!     extraction), a fragment that is neither a string nor an object is
//!     stringified rather than raising on `.get` (`:239-243`), and a search hit
//!     without an `id` or a `mem` answers `""` rather than raising `KeyError`
//!     (`:307`/`:318`). Each keeps the write going where upstream's
//!     `except BaseException` would have discarded the batch for one malformed
//!     entry — the same trade [`SearchManager`](crate::memory::long_term::manage::search::search_manager::SearchManager)
//!     takes for a hit's missing `score`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::common::exception::{BaseError, StatusCode};
use crate::memory::long_term::config::{AgentMemoryConfig, MemoryScopeConfig};
use crate::memory::long_term::fastpath::MemoryWriteFastPath;
use crate::memory::long_term::manage::index::base_memory_manager::{
    manager_error, sort_by_score_desc,
};
use crate::memory::long_term::manage::mem_model::data_id_manager::DataIdManager;
use crate::memory::long_term::manage::mem_model::memory_unit::{
    BaseMemoryUnit, FragmentMemoryUnit, MemoryType, OperationType, SummaryUnit, VariableUnit,
};
use crate::memory::long_term::manage::search::search_manager::{SearchManager, SearchParams};
use crate::memory::long_term::process::extract::extract_params::{
    ExtractMemoryParams, MemoryOperationParams,
};
use crate::memory::long_term::process::extract::long_term_memory_extractor::{
    LongTermMemoryExtractor, DEFAULT_RETRIES,
};
use crate::memory::long_term::process::extract::memory_analyzer::{
    MemoryAnalyzer, VariableResult, DEFAULT_RETRIES as ANALYZE_RETRIES,
};
use crate::memory::long_term::prompts::prompt_applier::PromptApplier;
use crate::models::message::BaseMessage;
use crate::models::model::Model;

/// `category_to_class` (`:18-22`) — the three categories the extraction's answer
/// may name, mapped to their memory type.
///
/// A category the model invents maps to `None`, exactly as upstream's `dict.get`
/// does; the two call sites treat that differently (divergence 5).
fn category_to_class(category: &str) -> Option<MemoryType> {
    match category {
        "user_profile" => Some(MemoryType::UserProfile),
        "semantic_memory" => Some(MemoryType::SemanticMemory),
        "episodic_memory" => Some(MemoryType::EpisodicMemory),
        _ => None,
    }
}

/// `operation_str_to_enum` (`:23`) — `{op.value: op for op in OperationType}`.
const OPERATION_STR_TO_ENUM: [(&str, OperationType); 3] = [
    ("add", OperationType::Add),
    ("update", OperationType::Update),
    ("delete", OperationType::Delete),
];

/// The lookup `operation_str_to_enum` builds (`:23`) — `None` for a name that is
/// not an operation.
fn operation_str_to_enum(name: &str) -> Option<OperationType> {
    OPERATION_STR_TO_ENUM
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, operation)| *operation)
}

/// The `memory_type` the search-manager error of divergence 3 reports under —
/// the same one `SearchManager::list_user_mem` uses for its own
/// (`search_manager.py:109`).
const SEARCH_MEMORY_TYPE: &str = "search_memory";

// ---- Generator (generation.py:26) ----

/// The twelve values `gen_all_memory(**kwargs)` reads (`:31-44`), as a typed
/// request (divergence 1).
pub struct GenAllMemoryRequest<'a> {
    /// `messages` — the batch to extract from.
    pub messages: &'a [BaseMessage],
    /// `config` — the agent's memory switches.
    pub config: &'a AgentMemoryConfig,
    /// `base_chat_model` — the model both calls run against.
    pub base_chat_model: &'a Model,
    /// `user_id` — whose memories these are.
    pub user_id: &'a str,
    /// `scope_id` — which scope they belong to.
    pub scope_id: &'a str,
    /// `history_messages` — the window in front of the batch
    /// (`long_term_memory.py:590-602`).
    pub history_messages: &'a [BaseMessage],
    /// `forbidden_variables` — the variable names the analysis must not record.
    pub forbidden_variables: &'a str,
    /// `message_mem_id` — the message the new units are filed under.
    pub message_mem_id: &'a str,
    /// `timestamp` — the batch's timestamp, copied onto every unit.
    pub timestamp: &'a str,
    /// `summary_max_token` — the analysis prompt's `max_message_token`.
    pub summary_max_token: i64,
    /// `scope_config` — the per-scope memory definitions, when the scope has
    /// any.
    pub scope_config: Option<&'a MemoryScopeConfig>,
}

/// Python `Generator` (`:26`).
pub struct Generator {
    /// `self.data_id_generator` (`:28`).
    data_id_generator: DataIdManager,
    /// `self.search_manager` (`:29`) — `None` is upstream's default argument and
    /// the source of divergence 2's `AttributeError` arm.
    search_manager: Option<Arc<SearchManager>>,
    /// Upstream's `PromptApplier()` singleton (divergence 3).
    prompt_applier: Arc<PromptApplier>,
    /// 写入快链路（规则短路层，引擎构造期按配置装配）。`None` = 未启用，
    /// 行为与上游模型路径一致。
    fast_path: Option<Arc<dyn MemoryWriteFastPath>>,
}

impl Generator {
    /// `Generator(data_id_generator, search_manager=None)` (`:27`) — plus the
    /// applier (divergence 3).快链路默认未装配。
    pub fn new(
        data_id_generator: DataIdManager,
        search_manager: Option<Arc<SearchManager>>,
        prompt_applier: Arc<PromptApplier>,
    ) -> Self {
        Self {
            data_id_generator,
            search_manager,
            prompt_applier,
            fast_path: None,
        }
    }

    /// 装配写入快链路（`None` = 不启用）。须在引擎构造期调用一次，
    /// 运行期不替换。
    pub fn with_fast_path(mut self, fast_path: Option<Arc<dyn MemoryWriteFastPath>>) -> Self {
        self.fast_path = fast_path;
        self
    }

    /// `gen_all_memory` (`:31-158`) — the units for one batch, grouped by the
    /// type's wire name.
    pub async fn gen_all_memory(
        &self,
        request: GenAllMemoryRequest<'_>,
    ) -> Result<BTreeMap<String, Vec<BaseMemoryUnit>>, BaseError> {
        let GenAllMemoryRequest {
            messages,
            config,
            base_chat_model,
            user_id,
            scope_id,
            history_messages,
            forbidden_variables,
            message_mem_id,
            timestamp,
            summary_max_token,
            scope_config,
        } = request;

        // `if not all([messages, config, user_id, scope_id, model])` (`:45-52`)
        // — `config` and `model` cannot be absent in Rust (divergence 1), so the
        // three that can be empty keep the test.
        if messages.is_empty() || user_id.is_empty() || scope_id.is_empty() {
            log::error!(
                "[memory] Messages, config, user_id, scope_id, model are required parameters, user_id={user_id}, scope_id={scope_id}"
            );
            return Ok(BTreeMap::new());
        }

        // `extract_memory_params = ExtractMemoryParams(…)` (`:54-60`).
        let extract_memory_params = ExtractMemoryParams {
            user_id,
            scope_id,
            messages,
            history_messages,
            base_chat_model,
        };

        // `all_memory_results = {}` (`:62`).
        let mut all_memory_results: BTreeMap<String, Vec<BaseMemoryUnit>> = BTreeMap::new();

        // 快链路（规则短路）：在模型抽取发起之前判定。命中 → 结果直接
        // 替代模型抽取（零模型调用）；判定无关键信息 → 全默认结果；
        // 放行（None）→ 原模型路径。行为矩阵见
        // [`crate::memory::long_term::fastpath::FastPathConfig`]。
        let fast_path_result = self
            .fast_path
            .as_ref()
            .and_then(|fast_path| fast_path.extract(messages));
        let fast_path_hit = fast_path_result.is_some();
        let memory_analyze_res = match fast_path_result {
            Some(result) => result,
            None => {
                // `memory_analyze_res = await MemoryAnalyzer.analyze(…)` (`:63-71`).
                // The `None` answer is the empty batch the guard above already returned
                // for, so it lands as the all-default result (upstream would raise).
                MemoryAnalyzer::analyze(
                    &self.prompt_applier,
                    messages,
                    history_messages,
                    base_chat_model,
                    config,
                    summary_max_token,
                    scope_config,
                    forbidden_variables,
                    ANALYZE_RETRIES,
                )
                .await?
                .unwrap_or_default()
            }
        };

        // `variable_units = self._process_extracted_data(…)` (`:72-79`).
        let variable_units = Self::process_extracted_data(&memory_analyze_res.variables);
        for unit in variable_units {
            push_unit(&mut all_memory_results, unit.into());
        }

        // `if not config.enable_long_term_mem: … return all_memory_results`
        // (`:81-88`) — the info log is dropped (divergence 9).
        if !config.enable_long_term_mem {
            return Ok(all_memory_results);
        }

        // `if config.enable_summary_memory: …` (`:90-100`).
        if config.enable_summary_memory {
            let summary_unit = self.process_summary_data(
                user_id,
                message_mem_id,
                &memory_analyze_res.summary,
                timestamp,
            );
            push_unit(&mut all_memory_results, summary_unit.into());
        }

        // `if not memory_analyze_res.has_key_information: return …` (`:102-103`).
        if !memory_analyze_res.has_key_information {
            return Ok(all_memory_results);
        }

        // 快链路命中时碎片抽取同步短路：K-V 规则域的记忆只有 variables
        //（与 summary），碎片类（画像/语义/情景）不产出——对齐宿主快链路
        //「整轮零模型调用」的行为语义。
        if fast_path_hit {
            return Ok(all_memory_results);
        }

        // `fragment_enable = {…}` (`:104-108`).
        let fragment_enable: [(&str, bool); 3] = [
            (MemoryType::UserProfile.as_str(), config.enable_user_profile),
            (
                MemoryType::SemanticMemory.as_str(),
                config.enable_semantic_memory,
            ),
            (
                MemoryType::EpisodicMemory.as_str(),
                config.enable_episodic_memory,
            ),
        ];

        // `try: merged_units = await self._categories_to_memory_unit(…)` — the
        // three `except` arms early-return the same value (`:110-144`,
        // divergence 2).
        let merged_units = match self
            .categories_to_memory_unit(
                &extract_memory_params,
                message_mem_id,
                timestamp,
                scope_config,
            )
            .await
        {
            Ok(units) => units,
            Err(error) => {
                log::warn!("[memory] Get conflict info has exception: {error}");
                return Ok(all_memory_results);
            }
        };

        // `for unit in merged_units:` (`:145-150`) — the bucket is created even
        // when the unit is not appended, as upstream.
        for unit in merged_units {
            let mem_type = unit.mem_type().as_str();
            let bucket = all_memory_results.entry(mem_type.to_string()).or_default();
            if fragment_enable
                .iter()
                .any(|(name, enabled)| *name == mem_type && *enabled)
            {
                bucket.push(unit);
            }
        }

        Ok(all_memory_results)
    }

    /// `_categories_to_memory_unit` (`:160-195`) — the fragments, and the
    /// instruct-driven updates and deletes in front of them.
    ///
    /// `Err` is the port's shape of the three `except` arms around the upstream
    /// call (divergence 2): the caller logs and early-returns.
    async fn categories_to_memory_unit(
        &self,
        extract_memory_paras: &ExtractMemoryParams<'_>,
        message_mem_id: &str,
        timestamp: &str,
        scope_config: Option<&MemoryScopeConfig>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        let mut memory_units: Vec<BaseMemoryUnit> = Vec::new();

        // `memory_dict = await LongTermMemoryExtractor.extract_long_term_memory(…)`
        // (`:169-173`).
        let memory_dict = LongTermMemoryExtractor::extract_long_term_memory(
            &self.prompt_applier,
            extract_memory_paras,
            timestamp,
            scope_config,
            DEFAULT_RETRIES,
        )
        .await?;

        // `if memory_dict.get("has_explict_instruct", False):` (`:174-187`) —
        // the key keeps upstream's spelling.
        if memory_dict
            .get("has_explict_instruct")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let instruct_memories = memory_dict.get("instruct_memories");
            let memory_operation_params = MemoryOperationParams {
                user_id: extract_memory_paras.user_id,
                scope_id: extract_memory_paras.scope_id,
                message_mem_id,
                timestamp,
                base_chat_model: extract_memory_paras.base_chat_model,
            };
            memory_units.extend(
                self.handle_memory_with_instruct(&memory_operation_params, instruct_memories)
                    .await?,
            );
        }

        // `memory_units.extend(await self._get_fragment_memory_unit(…))`
        // (`:189-194`).
        memory_units.extend(self.get_fragment_memory_unit(
            extract_memory_paras.user_id,
            message_mem_id,
            &memory_dict,
            timestamp,
        ));

        Ok(memory_units)
    }

    /// `_process_extracted_data` (`:197-207`) — the variables the model read
    /// out, minus the blank ones.
    pub fn process_extracted_data(variable_results: &[VariableResult]) -> Vec<VariableUnit> {
        let mut variable_units = Vec::new();
        for tmp_data in variable_results {
            // `if not tmp_data.variable_value: continue` (`:201-202`).
            if tmp_data.variable_value.is_empty() {
                continue;
            }
            variable_units.push(VariableUnit::new(
                tmp_data.variable_key.clone(),
                tmp_data.variable_value.clone(),
            ));
        }
        variable_units
    }

    /// `_process_summary_data` (`:209-222`) — a summary unit with a fresh id.
    ///
    /// Synchronous in the port (divergence 7).
    pub fn process_summary_data(
        &self,
        user_id: &str,
        message_mem_id: &str,
        summary: &str,
        timestamp: &str,
    ) -> SummaryUnit {
        let mem_id = self.data_id_generator.generate_next_id(user_id);
        SummaryUnit::new(mem_id, summary, Some(message_mem_id.to_string()), timestamp)
    }

    /// `_get_fragment_memory_unit` (`:224-253`) — the answer's three categories,
    /// one unit per item.
    ///
    /// Synchronous in the port (divergence 7).
    pub fn get_fragment_memory_unit(
        &self,
        user_id: &str,
        message_mem_id: &str,
        memory_dict: &Value,
        timestamp: &str,
    ) -> Vec<BaseMemoryUnit> {
        let mut fragment_mem_units = Vec::new();

        // `for fragment_type, fragment_memories in memory_dict.items():`
        // (`:233`) — the object's order is the model's.
        let Some(categories) = memory_dict.as_object() else {
            return fragment_mem_units;
        };
        for (fragment_type, fragment_memories) in categories {
            // `mem_type = category_to_class.get(fragment_type, None)` (`:234-236`).
            let Some(mem_type) = category_to_class(fragment_type) else {
                continue;
            };
            // `for mem_content in fragment_memories:` (`:237`).
            let Some(items) = fragment_memories.as_array() else {
                continue;
            };
            for mem_content in items {
                let content = memory_content(mem_content);
                let mem_id = self.data_id_generator.generate_next_id(user_id);
                fragment_mem_units.push(
                    FragmentMemoryUnit {
                        mem_type,
                        mem_id,
                        content,
                        message_mem_id: Some(message_mem_id.to_string()),
                        timestamp: timestamp.to_string(),
                        operation_type: Some(OperationType::Add),
                    }
                    .into(),
                );
            }
        }
        fragment_mem_units
    }

    /// `_process_proactive_memory_data` (`:255-293`) — the `ADD` items of a
    /// proactive memory list.
    ///
    /// No caller in the package (divergence 8); synchronous in the port
    /// (divergence 7).
    pub fn process_proactive_memory_data(
        &self,
        user_id: &str,
        message_mem_id: &str,
        memory_list: &Value,
        timestamp: &str,
    ) -> Vec<BaseMemoryUnit> {
        let mut fragment_mem_units = Vec::new();
        let Some(items) = memory_list.as_array() else {
            return fragment_mem_units;
        };
        for mem_dict in items {
            // `if not isinstance(mem_dict, dict): continue` (`:265-266`).
            if !mem_dict.is_object() {
                continue;
            }
            // `operation_type = operation_str_to_enum.get(mem_instruct, None)`;
            // `if operation_type != OperationType.ADD: continue` (`:267-270`).
            if operation_str_to_enum(&mem_instruct(mem_dict)) != Some(OperationType::Add) {
                continue;
            }
            // `fragment_type = mem_dict.get("mem_type")` (`:271-274`) — note
            // upstream does *not* lower-case this one, unlike the instruct.
            let fragment_type = mem_dict.get("mem_type").and_then(Value::as_str);
            let Some(mem_type) = fragment_type.and_then(category_to_class) else {
                continue;
            };
            // `mem_content = mem_dict.get("mem_content")`; `if not mem_content:
            // continue` (`:275-277`).
            let Some(mem_content) = mem_dict.get("mem_content").filter(|value| py_truthy(value))
            else {
                continue;
            };
            // `if not isinstance(mem_content, str): …` (`:278-283`) — the nested
            // key here is `mem_content`, not the `content` `:239` reads.
            let content = match mem_content {
                Value::String(text) => text.clone(),
                other => match other.get("mem_content").filter(|value| py_truthy(value)) {
                    Some(Value::String(text)) => text.clone(),
                    Some(nested) => python_str(nested),
                    None => python_str(other),
                },
            };
            let mem_id = self.data_id_generator.generate_next_id(user_id);
            fragment_mem_units.push(
                FragmentMemoryUnit {
                    mem_type,
                    mem_id,
                    content,
                    message_mem_id: Some(message_mem_id.to_string()),
                    timestamp: timestamp.to_string(),
                    operation_type: Some(OperationType::Add),
                }
                .into(),
            );
        }
        fragment_mem_units
    }

    /// `_handle_memory_with_instruct` (`:326-355`) — the update half of the
    /// instruction, then the delete half.
    async fn handle_memory_with_instruct(
        &self,
        memory_operation_params: &MemoryOperationParams<'_>,
        memory_list: Option<&Value>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        let mut update_memories: Vec<&Value> = Vec::new();
        let mut delete_memories: Vec<&Value> = Vec::new();

        for mem_dict in memory_list
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            // `if not isinstance(mem_dict, dict): continue` (`:334-335`).
            if !mem_dict.is_object() {
                continue;
            }
            // `if operation_str_to_enum.get(mem_instruct) == OperationType.UPDATE: …`
            // `elif … == OperationType.DELETE: …` (`:337-340`).
            match operation_str_to_enum(&mem_instruct(mem_dict)) {
                Some(OperationType::Update) => update_memories.push(mem_dict),
                Some(OperationType::Delete) => delete_memories.push(mem_dict),
                _ => {}
            }
        }

        let mut ret_memories = Vec::new();
        ret_memories.extend(
            self.process_memory_operations(
                memory_operation_params,
                &update_memories,
                OperationType::Update,
            )
            .await?,
        );
        ret_memories.extend(
            self.process_memory_operations(
                memory_operation_params,
                &delete_memories,
                OperationType::Delete,
            )
            .await?,
        );
        Ok(ret_memories)
    }

    /// `_process_memory_operations` (`:357-399`) — one operation's units: for
    /// each instruction, find the memory it names and keep it only if the model
    /// agrees the instruction is about it.
    async fn process_memory_operations(
        &self,
        memory_operation_params: &MemoryOperationParams<'_>,
        memory_dicts: &[&Value],
        operation_type: OperationType,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        let mut ret_memories = Vec::new();

        for mem_dict in memory_dicts {
            // `old_mem = mem_dict.get("old_mem")`; `if not old_mem: continue`
            // (`:366-368`). A non-string is not a query upstream either — its
            // pydantic `SearchParams` would reject it and abort the whole
            // extraction — so the port skips the entry.
            let Some(old_mem) = mem_dict
                .get("old_mem")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            else {
                continue;
            };

            // `params = SearchParams(query=old_mem, scope_id=…, top_k=1, user_id=…)`
            // then `params.search_type = fragment_type` (`:369-377`).
            let mut params = SearchParams::new(
                memory_operation_params.user_id,
                memory_operation_params.scope_id,
                old_mem,
            );
            params.top_k = 1;
            params.search_type = Some(vec![
                MemoryType::UserProfile.as_str().to_string(),
                MemoryType::EpisodicMemory.as_str().to_string(),
                MemoryType::SemanticMemory.as_str().to_string(),
            ]);

            // `self.search_manager.search(params, …)` (`:378-379`) — an absent
            // manager is upstream's `AttributeError` (divergence 2/3).
            let Some(search_manager) = self.search_manager.as_ref() else {
                return Err(manager_error(
                    StatusCode::MemoryGetMemoryExecutionError,
                    SEARCH_MEMORY_TYPE,
                    "search manager not inited",
                ));
            };
            let mut search_data = search_manager.search(&params).await?.unwrap_or_default();

            // `search_data = sorted(search_data, key=…, reverse=True)` (`:380`).
            sort_by_score_desc(&mut search_data);

            // `obtained_mem = [search_data[0]] if search_data else []` (`:381-383`).
            let obtained_mem: Vec<&Value> = search_data.first().into_iter().collect();
            if obtained_mem.is_empty() {
                continue;
            }

            // `mem_ids = await self._semantic_validation(…)` (`:384-388`).
            let mem_ids = self
                .semantic_validation(
                    &obtained_mem,
                    old_mem,
                    memory_operation_params.base_chat_model,
                )
                .await?;

            // `for mem_id in mem_ids:` (`:389-398`).
            for (mem_id, _mem) in mem_ids {
                // `mem_type_str = str(mem_dict.get("mem_type")).lower()` (`:390`).
                let mem_type_str =
                    python_str(mem_dict.get("mem_type").unwrap_or(&Value::Null)).to_lowercase();
                // `mem_type=category_to_class.get(mem_type_str)` (`:392`) — an
                // unnamed category is divergence 5.
                let mem_type = category_to_class(&mem_type_str).unwrap_or(MemoryType::Unknown);
                ret_memories.push(
                    FragmentMemoryUnit {
                        mem_type,
                        mem_id,
                        // `content=str(mem_dict.get("mem_content"))` (`:393`).
                        content: python_str(mem_dict.get("mem_content").unwrap_or(&Value::Null)),
                        message_mem_id: Some(memory_operation_params.message_mem_id.to_string()),
                        timestamp: memory_operation_params.timestamp.to_string(),
                        operation_type: Some(operation_type),
                    }
                    .into(),
                );
            }
        }
        Ok(ret_memories)
    }

    /// `_semantic_validation` (`:295-324`) — the `(id, text)` pairs of the hits
    /// the model agrees the instruction is about.
    ///
    /// Upstream's `debug` logs are dropped (divergence 9).
    async fn semantic_validation(
        &self,
        obtained_mems: &[&Value],
        old_mem: &str,
        base_chat_model: &Model,
    ) -> Result<Vec<(String, String)>, BaseError> {
        let mut ret_ids = Vec::new();
        for obtained_mem in obtained_mems {
            // `obtained_mem.get("mem", "")` (`:307`) then `obtained_mem["id"]`
            // (`:318`) — both read leniently, as the port reads a hit's `score`
            // (`SearchManager` divergence 6): a hit without an `id` or a `mem`
            // answers `""` where upstream raises `KeyError`.
            let mem = obtained_mem
                .get("mem")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mem_id = obtained_mem
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();

            // `prompt_content = PromptApplier().apply("semantic_validation", {…})`
            // (`:304-310`).
            let prompt_content = self.prompt_applier.apply(
                "semantic_validation",
                &json!({
                    "obtained_mem": mem,
                    "old_mem": old_mem,
                }),
            )?;

            // `model_input = [{"role": "user", "content": prompt_content}]` and
            // `response = await base_chat_model.invoke(…)` (`:311-312`).
            let model_input = vec![BaseMessage {
                role: "user".to_string(),
                content: Value::String(prompt_content),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }];
            let response = base_chat_model.invoke_default(&model_input, None).await?;

            // `if "CORRECT" in response.content.upper() and "WRONG" not in
            // response.content.upper()` (`:313`).
            let answer = response.content_str().to_uppercase();
            if answer.contains("CORRECT") && !answer.contains("WRONG") {
                ret_ids.push((mem_id.to_string(), mem.to_string()));
            }
        }
        Ok(ret_ids)
    }
}

/// The bucket for one unit (`:76-79`, `:146-150`) — the type's wire name.
fn push_unit(results: &mut BTreeMap<String, Vec<BaseMemoryUnit>>, unit: BaseMemoryUnit) {
    results
        .entry(unit.mem_type().as_str().to_string())
        .or_default()
        .push(unit);
}

/// `str(mem_dict.get("mem_instruct", "")).lower()` (`:267`, `:336`) — the
/// instruction, lower-cased. An absent key is upstream's `""` default, not
/// `str(None)`.
fn mem_instruct(mem_dict: &Value) -> String {
    match mem_dict.get("mem_instruct") {
        Some(value) => python_str(value).to_lowercase(),
        None => String::new(),
    }
}

/// `mem_content` as a fragment's `content` (`:237-243`) — the string itself,
/// else the `content` field of an object, else the value as a string
/// (divergence 6).
fn memory_content(value: &Value) -> String {
    if let Value::String(text) = value {
        return text.clone();
    }
    match value.get("content").filter(|content| py_truthy(content)) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => python_str(other),
        None => python_str(value),
    }
}

/// Python `str(value)` (divergence 6) — a string answers itself, anything else
/// its JSON.
fn python_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Python truthiness (`if content:`, `if not mem_content:`) — `false`, `0`,
/// `""`, `[]`, `{}` and `null` are falsy.
fn py_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|value| value != 0.0).unwrap_or(true),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operation_table_matches_the_enums_wire_names() {
        // `operation_str_to_enum` (`:23`) — `{op.value: op}` must be the
        // `snake_case` serde emits, or the two disagree.
        for (name, operation) in OPERATION_STR_TO_ENUM {
            assert_eq!(serde_json::to_value(operation).expect("wire"), json!(name));
            assert_eq!(operation_str_to_enum(name), Some(operation));
        }
        assert_eq!(operation_str_to_enum("ADD"), None);
        assert_eq!(operation_str_to_enum(""), None);
    }

    #[test]
    fn category_to_class_names_the_three_fragment_types() {
        // `:18-22`.
        assert_eq!(
            category_to_class("user_profile"),
            Some(MemoryType::UserProfile)
        );
        assert_eq!(
            category_to_class("semantic_memory"),
            Some(MemoryType::SemanticMemory)
        );
        assert_eq!(
            category_to_class("episodic_memory"),
            Some(MemoryType::EpisodicMemory)
        );
        // No other name maps, `summary` and `variable` included.
        for name in ["summary", "variable", "user_PROFILE", ""] {
            assert_eq!(category_to_class(name), None, "{name}");
        }
    }

    #[test]
    fn process_extracted_data_drops_the_blank_variables() {
        // `:198-207` — `if not tmp_data.variable_value: continue`.
        let results = vec![
            VariableResult {
                variable_key: "姓名".to_string(),
                variable_value: "Tom".to_string(),
            },
            VariableResult {
                variable_key: "空".to_string(),
                variable_value: String::new(),
            },
            VariableResult::default(),
        ];
        let units = Generator::process_extracted_data(&results);
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].variable_name, "姓名");
        assert_eq!(units[0].variable_mem, "Tom");
        assert_eq!(units[0].mem_type, MemoryType::Variable);
    }

    #[test]
    fn python_str_answers_a_string_as_itself() {
        // Divergence 6.
        assert_eq!(python_str(&json!("text")), "text");
        assert_eq!(python_str(&json!(3)), "3");
        // Python would answer "None"; the port answers the JSON null.
        assert_eq!(python_str(&Value::Null), "null");
        // Python's `str()` of a container is its repr; the port's is its JSON.
        assert_eq!(python_str(&json!({"a": 1})), r#"{"a":1}"#);
    }

    #[test]
    fn memory_content_reads_the_three_shapes() {
        // `:237-243` — a string is itself, an object answers its `content`
        // field (when truthy), anything else is stringified.
        assert_eq!(memory_content(&json!("plain")), "plain");
        assert_eq!(memory_content(&json!({"content": "inner"})), "inner");
        // A falsy `content` leaves the object itself.
        assert_eq!(memory_content(&json!({"content": ""})), r#"{"content":""}"#);
        assert_eq!(memory_content(&json!({"other": 1})), r#"{"other":1}"#);
        // Not a dict at all — upstream raises AttributeError here.
        assert_eq!(memory_content(&json!([1, 2])), "[1,2]");
    }

    #[test]
    fn py_truthy_follows_pythons_truthiness() {
        assert!(!py_truthy(&Value::Null));
        assert!(!py_truthy(&json!(false)));
        assert!(!py_truthy(&json!(0)));
        assert!(!py_truthy(&json!("")));
        assert!(!py_truthy(&json!([])));
        assert!(!py_truthy(&json!({})));
        assert!(py_truthy(&json!(0.5)));
        assert!(py_truthy(&json!("0")));
        assert!(py_truthy(&json!([0])));
    }

    #[test]
    fn mem_instruct_defaults_to_the_empty_string() {
        // `mem_dict.get("mem_instruct", "")` (`:267`).
        assert_eq!(mem_instruct(&json!({})), "");
        assert_eq!(mem_instruct(&json!({"mem_instruct": "ADD"})), "add");
        assert_eq!(mem_instruct(&json!({"mem_instruct": "Update"})), "update");
    }

    #[test]
    fn a_category_the_vocabulary_does_not_name_answers_unknown() {
        // Divergence 5 — `category_to_class.get(...)` is `None` upstream.
        assert_eq!(
            category_to_class("nonsense").unwrap_or(MemoryType::Unknown),
            MemoryType::Unknown
        );
    }
}

/// The orchestrator's own tests — a scripted model and the real applier, so the
/// two-call sequence and the buckets it lands in are exercised end to end
/// (`mem_update_checker.rs`'s `StubClient` pattern).
#[cfg(test)]
mod gen_all_memory_tests {
    use super::*;
    use crate::models::client::BaseModelClient;
    use crate::models::message::AssistantMessage;
    use crate::models::{AssistantMessageChunk, ModelClientConfig};
    use crate::tools::tool_info::ToolInfo;
    use futures::Stream;
    use std::pin::Pin;
    use std::sync::Mutex;

    /// A `BaseModelClient` answering one canned text, or a rotating list of
    /// them (the last repeats).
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

    /// A model answering the canned responses in order, and the call counter.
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

    fn user_message(text: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: Value::String(text.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    /// The generator under test — the real applier, and no search manager
    /// (upstream's default argument).
    fn generator() -> Generator {
        Generator::new(DataIdManager::new(), None, Arc::new(PromptApplier::new()))
    }

    fn request<'a>(
        messages: &'a [BaseMessage],
        config: &'a AgentMemoryConfig,
        model: &'a Model,
    ) -> GenAllMemoryRequest<'a> {
        GenAllMemoryRequest {
            messages,
            config,
            base_chat_model: model,
            user_id: "u1",
            scope_id: "s1",
            history_messages: &[],
            forbidden_variables: "",
            message_mem_id: "m1",
            timestamp: "2026-10-05 12:00:00",
            summary_max_token: 100,
            scope_config: None,
        }
    }

    fn calls(counter: &Arc<Mutex<usize>>) -> usize {
        *counter.lock().unwrap()
    }

    #[tokio::test]
    async fn a_batch_without_a_user_is_refused_before_the_model_runs() {
        // `if not all([messages, config, user_id, scope_id, model])` (`:45`).
        let (model, counter) = stub_model(&["{}"]);
        let messages = [user_message("hi")];
        let config = AgentMemoryConfig::default();
        let mut request = request(&messages, &config, &model);
        request.user_id = "";

        let result = generator().gen_all_memory(request).await.expect("guard");
        assert!(result.is_empty());
        assert_eq!(calls(&counter), 0);
    }

    #[tokio::test]
    async fn the_variables_and_the_summary_land_in_their_buckets() {
        // `_process_extracted_data` (`:72`) then `_process_summary_data`
        // (`:90-100`); `has_key_information` is false, so the extractor never
        // runs.
        let (model, counter) = stub_model(&[r#"{"has_key_information": false,
                "variables": [
                    {"variable_key": "city", "variable_value": "Beijing"},
                    {"variable_key": "blank", "variable_value": ""}
                ],
                "summary": "a summary"}"#]);
        let messages = [user_message("hi")];
        let config = AgentMemoryConfig::default();

        let result = generator()
            .gen_all_memory(request(&messages, &config, &model))
            .await
            .expect("gen");

        assert_eq!(calls(&counter), 1);
        assert_eq!(result.len(), 2);
        let variables = &result["variable"];
        assert_eq!(variables.len(), 1, "the blank variable is dropped");
        let variable = variables[0].as_variable().expect("variable unit");
        assert_eq!(variable.variable_name, "city");
        assert_eq!(variable.variable_mem, "Beijing");

        let summary = &result["summary"];
        assert_eq!(summary.len(), 1);
        let summary = summary[0].as_summary().expect("summary unit");
        assert_eq!(summary.summary, "a summary");
        assert_eq!(summary.message_mem_id.as_deref(), Some("m1"));
        assert_eq!(summary.timestamp, "2026-10-05 12:00:00");
        assert!(!summary.mem_id.is_empty(), "the id is generated");
    }

    #[tokio::test]
    async fn the_fragment_types_the_agent_switched_off_are_dropped() {
        // `for unit in merged_units:` (`:145-150`) — the bucket is created even
        // when the unit is not kept.
        let (model, counter) = stub_model(&[
            r#"{"has_key_information": true, "variables": [], "summary": ""}"#,
            r#"{"user_profile": [{"content": "a"}],
                "episodic_memory": ["b"],
                "semantic_memory": [{"content": "c"}]}"#,
        ]);
        let messages = [user_message("hi")];
        let mut config = AgentMemoryConfig::default();
        config.enable_episodic_memory = false;
        config.enable_summary_memory = false;

        let result = generator()
            .gen_all_memory(request(&messages, &config, &model))
            .await
            .expect("gen");

        assert_eq!(calls(&counter), 2, "the analyzer then the extractor");
        assert_eq!(result["user_profile"].len(), 1);
        let profile = result["user_profile"][0].as_fragment().expect("fragment");
        assert_eq!(profile.content, "a");
        assert_eq!(profile.operation_type, Some(OperationType::Add));
        assert_eq!(result["semantic_memory"].len(), 1);
        assert_eq!(
            result["semantic_memory"][0].as_fragment().unwrap().content,
            "c"
        );
        // Switched off: the key is present, the list is empty.
        assert!(result.contains_key("episodic_memory"));
        assert!(result["episodic_memory"].is_empty());
    }

    #[tokio::test]
    async fn a_long_term_off_write_keeps_only_the_variables() {
        // `if not config.enable_long_term_mem: … return all_memory_results`
        // (`:81-88`) — before the summary is built and before the extractor.
        let (model, counter) = stub_model(&[r#"{"has_key_information": true, "variables":
                [{"variable_key": "city", "variable_value": "Beijing"}],
                "summary": "a summary"}"#]);
        let messages = [user_message("hi")];
        let mut config = AgentMemoryConfig::default();
        config.enable_long_term_mem = false;

        let result = generator()
            .gen_all_memory(request(&messages, &config, &model))
            .await
            .expect("gen");

        assert_eq!(calls(&counter), 1);
        assert_eq!(result.len(), 1);
        assert_eq!(result["variable"].len(), 1);
    }

    #[tokio::test]
    async fn an_instruct_without_a_search_manager_abandons_the_batch() {
        // The absent `self.search_manager` is upstream's `AttributeError`
        // (`:118-133`): the caller logs and returns what it has, so the
        // fragments the same answer carried are dropped with it.
        let (model, counter) = stub_model(&[
            r#"{"has_key_information": true, "variables": [], "summary": ""}"#,
            r#"{"has_explict_instruct": true,
                "instruct_memories": [{
                    "mem_instruct": "update",
                    "old_mem": "the old one",
                    "mem_type": "user_profile",
                    "mem_content": "the new one"
                }],
                "user_profile": ["z"]}"#,
        ]);
        let messages = [user_message("hi")];
        let mut config = AgentMemoryConfig::default();
        config.enable_summary_memory = false;

        let result = generator()
            .gen_all_memory(request(&messages, &config, &model))
            .await
            .expect("gen");

        // Two calls: the analysis and the extraction — the search would have
        // needed a third, and it is not reached.
        assert_eq!(calls(&counter), 2);
        assert!(result.is_empty(), "the fragment was dropped: {result:?}");
    }
}
