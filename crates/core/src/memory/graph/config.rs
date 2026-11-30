//! Graph-memory configuration — the port of
//! `openjiuwen/core/memory/config/graph.py`.
//!
//! The file physically sits under `config/` upstream, but every type in it
//! describes the knowledge graph and its only importers are the four graph
//! modules (§4.2 ①: `graph_memory/{base,states,validate_input}.py` and
//! `extraction/extraction_prompts.py`). The port honours that: it is the
//! graph engine's `config.rs`, not the engine's.
//!
//! # Divergences (documented)
//!
//! 1. **No struct inheritance.** Upstream's `RetrievalStrategy` extends
//!    `BaseStrategy`, which extends pydantic's `BaseModel`; the port flattens
//!    each level into one struct with every inherited field. Field order is
//!    upstream's, base first.
//! 2. **The rank config is [`RankConfig`]**, the enum
//!    `result_ranking.rs` defines (divergence 1 there).
//! 3. **`filter_expr` is the mirrored expression tree**, not a name resolved
//!    in a backend registry (`query_expr.rs` divergence 1).
//! 4. **`language` is a `String`, not a two-value literal.** Upstream types it
//!    `Literal["cn", "en"]` (`:91`) and validates it separately, at the point
//!    of use, through `ensure_valid_language`
//!    (`prompts/entity_extraction/base.py:118`) — a registry the port keeps,
//!    so the field stays an open string here too.
//! 5. **The pydantic constraints are gone** (`ge=1`, `ge=0`, `le=2000`,
//!    `ge=0.0`, `le=1.0`), as in every other config mirror of this batch:
//!    plain data, no constructor validation.
//! 6. **`DEFAULT_STRATEGY` is a function.** Upstream is a module-level
//!    instance built at import (`:94`); its identity is never observed — it is
//!    only read as a default — so [`default_strategy`] builds a fresh one.

use crate::memory::graph::query_expr::QueryExpr;
use crate::memory::graph::result_ranking::{RankConfig, WeightedRankConfig};

// ---- EpisodeType (config/graph.py:18) ----

/// Python `EpisodeType` (`:18`) — what an episode came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EpisodeType {
    /// `CONVERSATION = 0`.
    #[default]
    Conversation,
    /// `DOCUMENT = 1`.
    Document,
    /// `JSON = 2`.
    Json,
}

impl EpisodeType {
    /// The lower-cased member name — Python `src_type.name.casefold()`
    /// (`extraction_prompts.py:50`), the middle segment of every extraction
    /// template name.
    pub fn as_str(self) -> &'static str {
        match self {
            EpisodeType::Conversation => "conversation",
            EpisodeType::Document => "document",
            EpisodeType::Json => "json",
        }
    }

    /// The member name as Python's `Enum.name` spells it (`:18-23`) — upper
    /// case, and the `obj_type` a created episode is stored with
    /// (`graph_memory/postprocess_graph_objects.py:85`).
    pub fn name(self) -> &'static str {
        match self {
            EpisodeType::Conversation => "CONVERSATION",
            EpisodeType::Document => "DOCUMENT",
            EpisodeType::Json => "JSON",
        }
    }

    /// The member's integer value (`:21-23`).
    pub fn value(self) -> i32 {
        match self {
            EpisodeType::Conversation => 0,
            EpisodeType::Document => 1,
            EpisodeType::Json => 2,
        }
    }
}

// ---- BaseStrategy (config/graph.py:26) ----

/// Python `BaseStrategy` (`:26`) — the shared retrieval knobs.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseStrategy {
    /// `top_k` (`:29`), default 3.
    pub top_k: i64,
    /// `min_score` (`:30`), default 0.3.
    pub min_score: f64,
    /// `rank_config` (`:31`), default RRF.
    pub rank_config: RankConfig,
}

impl Default for BaseStrategy {
    /// Upstream's field defaults (`:29-31`).
    fn default() -> Self {
        Self {
            top_k: 3,
            min_score: 0.3,
            rank_config: RankConfig::default(),
        }
    }
}

// ---- RetrievalStrategy (config/graph.py:34) ----

/// Python `RetrievalStrategy` (`:34`) — `BaseStrategy` plus `same_kind`
/// (divergence 1).
#[derive(Clone, Debug, PartialEq)]
pub struct RetrievalStrategy {
    /// `top_k` (`:29`).
    pub top_k: i64,
    /// `min_score` (`:30`).
    pub min_score: f64,
    /// `rank_config` (`:31`).
    pub rank_config: RankConfig,
    /// `same_kind` (`:37`), default false.
    pub same_kind: bool,
}

impl Default for RetrievalStrategy {
    fn default() -> Self {
        Self {
            top_k: 3,
            min_score: 0.3,
            rank_config: RankConfig::default(),
            same_kind: false,
        }
    }
}

// ---- EpisodeRetrievalStrategy (config/graph.py:40) ----

/// Python `EpisodeRetrievalStrategy` (`:40`) — `RetrievalStrategy` with its
/// own `min_score` default (divergence 1).
#[derive(Clone, Debug, PartialEq)]
pub struct EpisodeRetrievalStrategy {
    /// `top_k` (`:29`).
    pub top_k: i64,
    /// `min_score` (`:46`) — re-declared, default 0.025.
    pub min_score: f64,
    /// `rank_config` (`:45`) — re-declared, default RRF.
    pub rank_config: RankConfig,
    /// `same_kind` (`:43`), default false.
    pub same_kind: bool,
    /// `exclude_future_results` (`:44`), default true.
    pub exclude_future_results: bool,
}

impl Default for EpisodeRetrievalStrategy {
    fn default() -> Self {
        Self {
            top_k: 3,
            min_score: 0.025,
            rank_config: RankConfig::default(),
            same_kind: false,
            exclude_future_results: true,
        }
    }
}

// ---- AddMemStrategy (config/graph.py:49) ----

/// Python `AddMemStrategy` (`:49`) — how an `add_memory` call extracts and
/// merges.
#[derive(Clone, Debug, PartialEq)]
pub struct AddMemStrategy {
    /// `chinese_entity` (`:52`), default true.
    pub chinese_entity: bool,
    /// `chinese_entity_dedupe` (`:57`), default false.
    pub chinese_entity_dedupe: bool,
    /// `chinese_relation` (`:61`), default false.
    pub chinese_relation: bool,
    /// `skip_uuid_dedupe` (`:66`), default false.
    pub skip_uuid_dedupe: bool,
    /// `recall_episode` (`:67`).
    pub recall_episode: EpisodeRetrievalStrategy,
    /// `recall_entity` (`:68`) — a weighted ranker at `min_score` 0.1.
    pub recall_entity: RetrievalStrategy,
    /// `recall_relation` (`:74`) — RRF at `min_score` 0.02.
    pub recall_relation: RetrievalStrategy,
    /// `summary_target` (`:75`), default 250.
    pub summary_target: i64,
    /// `merge_entities` (`:78`), default true.
    pub merge_entities: bool,
    /// `merge_relations` (`:79`), default true.
    pub merge_relations: bool,
    /// `merge_filter` (`:80`), default true.
    pub merge_filter: bool,
}

impl Default for AddMemStrategy {
    /// Upstream's field defaults, including the two non-default nested
    /// strategies (`:67-74`).
    fn default() -> Self {
        Self {
            chinese_entity: true,
            chinese_entity_dedupe: false,
            chinese_relation: false,
            skip_uuid_dedupe: false,
            recall_episode: EpisodeRetrievalStrategy::default(),
            recall_entity: RetrievalStrategy {
                rank_config: RankConfig::Weighted(WeightedRankConfig {
                    name_dense: 0.7,
                    content_dense: 0.1,
                    content_sparse: 0.2,
                }),
                min_score: 0.1,
                ..RetrievalStrategy::default()
            },
            recall_relation: RetrievalStrategy {
                min_score: 0.02,
                ..RetrievalStrategy::default()
            },
            summary_target: 250,
            merge_entities: true,
            merge_relations: true,
            merge_filter: true,
        }
    }
}

/// Python `DEFAULT_STRATEGY = AddMemStrategy()` (`:94`, divergence 6).
pub fn default_strategy() -> AddMemStrategy {
    AddMemStrategy::default()
}

// ---- SearchConfig (config/graph.py:83) ----

/// Python `SearchConfig` (`:83`) — `BaseStrategy` plus the search-specific
/// knobs (divergence 1).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchConfig {
    /// `top_k` (`:29`).
    pub top_k: i64,
    /// `min_score` (`:30`).
    pub min_score: f64,
    /// `rank_config` (`:31`).
    pub rank_config: RankConfig,
    /// `bfs_k` (`:86`), default 3.
    pub bfs_k: i64,
    /// `bfs_depth` (`:87`), default 0.
    pub bfs_depth: i64,
    /// `filter_expr` (`:88`), default `None` (divergence 3).
    pub filter_expr: Option<QueryExpr>,
    /// `output_fields` (`:89`), default `None`.
    pub output_fields: Option<Vec<String>>,
    /// `rerank` (`:90`), default false.
    pub rerank: bool,
    /// `language` (`:91`), default `"en"` (divergence 4).
    pub language: String,
}

impl Default for SearchConfig {
    /// Upstream's field defaults (`:29-31`, `:86-91`).
    fn default() -> Self {
        Self {
            top_k: 3,
            min_score: 0.3,
            rank_config: RankConfig::default(),
            bfs_k: 3,
            bfs_depth: 0,
            filter_expr: None,
            output_fields: None,
            rerank: false,
            language: "en".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::result_ranking::RrfRankConfig;

    #[test]
    fn episode_type_names_are_casefolded_member_names() {
        // extraction_prompts.py:50 — `src_type.name.casefold()`.
        assert_eq!(EpisodeType::Conversation.as_str(), "conversation");
        assert_eq!(EpisodeType::Document.as_str(), "document");
        assert_eq!(EpisodeType::Json.as_str(), "json");
        // config/graph.py:21-23 — the declared integer values.
        assert_eq!(EpisodeType::Conversation.value(), 0);
        assert_eq!(EpisodeType::Document.value(), 1);
        assert_eq!(EpisodeType::Json.value(), 2);
        assert_eq!(EpisodeType::default(), EpisodeType::Conversation);
        // config/graph.py:18-23 — `Enum.name`, upper case (the casefolded
        // form above is what the template names use).
        assert_eq!(EpisodeType::Conversation.name(), "CONVERSATION");
        assert_eq!(EpisodeType::Document.name(), "DOCUMENT");
        assert_eq!(EpisodeType::Json.name(), "JSON");
    }

    #[test]
    fn the_base_strategy_defaults_match_upstream() {
        // config/graph.py:26-31.
        let strategy = BaseStrategy::default();
        assert_eq!(strategy.top_k, 3);
        assert_eq!(strategy.min_score, 0.3);
        assert_eq!(strategy.rank_config, RankConfig::default());
    }

    #[test]
    fn the_episode_strategy_overrides_min_score() {
        // config/graph.py:40-46 — the subclass re-declares `min_score`
        // (0.025) and `rank_config`, and adds `exclude_future_results`.
        let strategy = EpisodeRetrievalStrategy::default();
        assert_eq!(strategy.min_score, 0.025);
        assert!(strategy.exclude_future_results);
        assert!(!strategy.same_kind);
        assert_eq!(strategy.top_k, 3);
        assert_eq!(
            strategy.rank_config,
            RankConfig::Rrf(RrfRankConfig::default())
        );
    }

    #[test]
    fn the_default_add_strategy_keeps_the_two_nested_rankers() {
        // config/graph.py:68-74 — entity recall is weighted, relation recall
        // is RRF.
        let strategy = default_strategy();
        assert!(strategy.chinese_entity);
        assert!(!strategy.chinese_entity_dedupe);
        assert!(!strategy.chinese_relation);
        assert_eq!(strategy.summary_target, 250);
        assert!(strategy.merge_entities && strategy.merge_relations && strategy.merge_filter);

        assert_eq!(strategy.recall_entity.min_score, 0.1);
        assert_eq!(
            strategy.recall_entity.rank_config,
            RankConfig::Weighted(WeightedRankConfig {
                name_dense: 0.7,
                content_dense: 0.1,
                content_sparse: 0.2,
            })
        );
        assert_eq!(strategy.recall_relation.min_score, 0.02);
        assert_eq!(strategy.recall_relation.top_k, 3);
        assert_eq!(strategy.recall_episode, EpisodeRetrievalStrategy::default());
    }

    #[test]
    fn the_search_config_defaults_match_upstream() {
        // config/graph.py:83-91.
        let config = SearchConfig::default();
        assert_eq!(config.bfs_k, 3);
        assert_eq!(config.bfs_depth, 0);
        assert!(config.filter_expr.is_none());
        assert!(config.output_fields.is_none());
        assert!(!config.rerank);
        assert_eq!(config.language, "en");
        assert_eq!(config.min_score, 0.3);
        assert_eq!(config.rank_config, RankConfig::default());
    }

    #[test]
    fn a_search_config_can_carry_a_filter_tree() {
        // base.py (graph_memory):654 builds `config_e.filter_expr & filter_by_user`.
        let mut config = SearchConfig::default();
        config.filter_expr = Some(crate::memory::graph::query_expr::filter_user(
            ["u1"],
            "user_id",
        ));
        assert_eq!(
            config.filter_expr,
            Some(crate::memory::graph::query_expr::eq("user_id", "u1"))
        );
    }
}
