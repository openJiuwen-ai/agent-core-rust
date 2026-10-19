//! Face 7 — `foundation.store.base_reranker.Reranker` as the memory subsystem
//! needs it (plan §3.2).
//!
//! **`memory` never calls `rerank`.** The trait exists here because
//! `GraphMemory` *holds* a reranker and forwards it to the graph store, which
//! is where the one call in the tree happens:
//!
//! | step | upstream |
//! |---|---|
//! | accepted / validated | `graph/graph_memory/base.py:95,128,160-168` |
//! | required when a strategy enables rerank | `graph/graph_memory/base.py:645-651` |
//! | forwarded to the store | `graph/graph_memory/base.py:672` |
//! | called on the store's search | `foundation/store/graph/milvus/milvus_support.py:96` |
//!
//! The store-side call is
//! `reranker.rerank(query, [doc["content"] for doc in candidates], language=language, **kwargs)`
//! — plain texts in, a text-keyed score map out.
//!
//! # Divergences (documented)
//!
//! 1. **The reranker is injected** as `Arc<dyn Reranker>`. Upstream's concrete
//!    rerankers live in `retrieval/reranker/` — a subsystem this batch does not
//!    port, except for the one production backend it needs, [`http::HttpReranker`]
//!    (Z05). `memory` still ships no implementation of its own; the other
//!    implementation in the tree is [`super::testing`]'s double.
//! 2. **`attach_reranker`'s `isinstance` check disappears.**
//!    `base.py:162-168` validates that the argument is a `Reranker` and raises
//!    `MEMORY_STORE_VALIDATION_INVALID` otherwise; an `Arc<dyn Reranker>`
//!    cannot hold anything else, so the check has no counterpart. The other
//!    half of that method — the "strategy wants rerank but none is attached"
//!    error at `base.py:645-651` — is a graph-side check and stays there (Y20).
//! 3. **`rerank_sync` is not mirrored.** It is an exact duplicate of the async
//!    method for synchronous callers, and nothing in the ported range calls it.
//! 4. **The `str | Document` union collapses to texts.** Upstream accepts plain
//!    strings or `Document` objects; the one call site passes `doc["content"]`
//!    strings and reads the result back by the same strings
//!    (`milvus_support.py:96-99`), so the mirror takes `&[String]` and keys the
//!    answer by document text.
//! 5. **`dict[str, float]` becomes a `BTreeMap`.** A `BTreeMap` rather than a
//!    `HashMap` so the score map is ordered; the caller sorts candidates by
//!    score anyway, so nothing depends on the order of the map itself.
//! 6. **[`RerankerConfig`] is mirrored in full** (plan §1.2, Z05) — the struct
//!    upstream declares next to the ABC (`base_reranker.py:16`), as
//!    [`super::super::embedding::EmbeddingConfig`] is for the embedding face.
//!    [`http::HttpReranker`] reads `api_key` / `api_base` / `model_name` /
//!    `timeout` / `extra_body`; `temperature` / `top_p` / `yes_no_ids` belong to
//!    `retrieval/reranker/chat_reranker.py`, which this batch does not port.
//!    Until Z05 the config was unmirrored, on the grounds that nothing in the
//!    ported range constructed one.
//! 7. **`**kwargs` is narrowed to `language`.** The one call site's extra
//!    keyword is `language` (`"cn"` / `"en"`), so that is the one extra carried
//!    by [`RerankRequest`]; arbitrary keywords have no Rust spelling. Note that
//!    the ported backend **drops** it, as upstream does — [`http::HttpReranker`]
//!    divergence 4.
//!
//! # Module map
//!
//! - this file — the face: [`Reranker`] plus [`RerankRequest`] /
//!   [`RerankInstruction`] / [`RerankerConfig`];
//! - [`http`] — [`HttpReranker`], the HTTP backend for a vLLM-style `/rerank`
//!   endpoint (Z05).

// 随 `store-net` 刀（§3.2 store 组，P6 落）：HTTP 型后端（走 reqwest）。
// 面（本文件）留在 `store-core`，故不注入后端时仍可用 `Reranker` trait。
#[cfg(feature = "store-net")]
pub mod http;

#[cfg(feature = "store-net")]
pub use http::HttpReranker;

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::exception::BaseError;

// ---- RerankerConfig (base_reranker.py:16-26) ----

/// Python `RerankerConfig` (`foundation/store/base_reranker.py:16`).
///
/// Field for field, as `EmbeddingConfig` is; see divergence 6 for which fields
/// the ported backend reads. `model_name` carries upstream's `alias="model"`
/// on the way in (and is spelled `model_name` on the way out, the port's
/// convention for a plain field).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RerankerConfig {
    /// `api_key`, default `""`.
    #[serde(default)]
    pub api_key: String,
    /// `api_base` — required upstream (`min_length=1`).
    pub api_base: String,
    /// `model_name` (alias `model`), default `""`.
    #[serde(default, alias = "model")]
    pub model_name: String,
    /// `timeout`, default `10`, `> 0` upstream.
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    /// `temperature`, default `0.95` — the chat reranker's.
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    /// `top_p`, default `0.95` — the chat reranker's.
    #[serde(default = "default_top_p")]
    pub top_p: f64,
    /// `yes_no_ids`, default `None` — the chat reranker's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yes_no_ids: Option<(i64, i64)>,
    /// `extra_body`, default `{}` — merged over the fixed request keys.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra_body: Map<String, Value>,
}

fn default_timeout() -> f64 {
    10.0
}

fn default_temperature() -> f64 {
    0.95
}

fn default_top_p() -> f64 {
    0.95
}

impl Default for RerankerConfig {
    /// The pydantic field defaults (`base_reranker.py:19-26`); `api_base` has
    /// none and is left empty.
    fn default() -> Self {
        Self {
            api_key: String::new(),
            api_base: String::new(),
            model_name: String::new(),
            timeout: default_timeout(),
            temperature: default_temperature(),
            top_p: default_top_p(),
            yes_no_ids: None,
            extra_body: Map::new(),
        }
    }
}

// ---- Reranker.rerank's `instruct` (base_reranker.py:41) ----

/// Python `instruct: bool | str = True` — whether to send an instruction to the
/// reranker, or which one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RerankInstruction<'a> {
    /// `True` (the default) — the reranker's built-in instruction.
    #[default]
    Builtin,
    /// `False` — no instruction.
    Omitted,
    /// A custom instruction string.
    Custom(&'a str),
}

// ---- the rerank call (base_reranker.py:41-50) ----

/// The `rerank` call (base_reranker.py:41).
pub struct RerankRequest<'a> {
    /// `query`.
    pub query: &'a str,
    /// `doc` — the documents to score (divergence 4).
    pub documents: &'a [String],
    /// `instruct`, default `True`.
    pub instruction: RerankInstruction<'a>,
    /// The `language` keyword (`"cn"` / `"en"`, `milvus_support.py:96`).
    pub language: Option<&'a str>,
}

// ---- the injected reranker ----

/// The upstream reranker as `memory` uses it — held by `GraphMemory`, called by
/// the graph store.
#[async_trait]
pub trait Reranker: Send + Sync {
    /// Python `rerank` (line 41) — document text to relevance score.
    async fn rerank(&self, request: RerankRequest<'_>) -> Result<BTreeMap<String, f64>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn instruction_defaults_to_the_builtin_one() {
        // base_reranker.py:41 — `instruct: bool | str = True`.
        assert_eq!(RerankInstruction::default(), RerankInstruction::Builtin);
        assert_ne!(RerankInstruction::Omitted, RerankInstruction::Builtin);
    }

    #[test]
    fn a_custom_instruction_carries_its_text() {
        let instruction = RerankInstruction::Custom("rank by relevance");
        match instruction {
            RerankInstruction::Custom(text) => assert_eq!(text, "rank by relevance"),
            other => panic!("expected a custom instruction, got {other:?}"),
        }
    }

    #[test]
    fn reranker_config_defaults_match_the_pydantic_fields() {
        // base_reranker.py:19-26 — every field but `api_base` has one.
        let config = RerankerConfig::default();
        assert_eq!(config.api_key, "");
        assert_eq!(config.api_base, "");
        assert_eq!(config.model_name, "");
        assert_eq!(config.timeout, 10.0);
        assert_eq!(config.temperature, 0.95);
        assert_eq!(config.top_p, 0.95);
        assert_eq!(config.yes_no_ids, None);
        assert!(config.extra_body.is_empty());

        // The serde defaults agree with the struct's, so a partial wire form
        // fills the same values in.
        let parsed: RerankerConfig =
            serde_json::from_value(json!({"api_base": "http://x/rerank"})).unwrap();
        assert_eq!(
            parsed,
            RerankerConfig {
                api_base: "http://x/rerank".to_string(),
                ..RerankerConfig::default()
            }
        );
    }

    #[test]
    fn reranker_config_takes_the_model_alias_and_keeps_the_extras() {
        // base_reranker.py:21,26 — `model` on the way in, `extra_body` a map.
        let config: RerankerConfig = serde_json::from_value(json!({
            "api_base": "http://x/rerank",
            "model": "bge-reranker-v2",
            "extra_body": {"truncate": true},
        }))
        .unwrap();
        assert_eq!(config.model_name, "bge-reranker-v2");
        assert_eq!(config.extra_body.get("truncate"), Some(&json!(true)));
        // The port spells the field `model_name`, as `EmbeddingConfig` does.
        assert_eq!(
            serde_json::to_value(&config).unwrap()["model_name"],
            json!("bge-reranker-v2")
        );

        // An absent `extra_body` is omitted, not spelled as `{}`.
        let bare: RerankerConfig =
            serde_json::from_value(json!({"api_base": "http://x/rerank"})).unwrap();
        assert!(serde_json::to_value(&bare)
            .unwrap()
            .get("extra_body")
            .is_none());
    }
}
