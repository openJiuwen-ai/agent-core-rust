//! Hybrid-search result ranking — the port of
//! `openjiuwen/core/foundation/store/graph/result_ranking.py` (plan §7.2).
//!
//! `memory/config/graph.py` stores a rank config in every retrieval strategy
//! and hands it to the graph store's `search`; the store turns it into a
//! backend ranker. That backend is not ported (§1.4.1), so this module mirrors
//! the **configuration** — the two shipped configs and the fields a ranker
//! reads — and drops the parts that only exist to *build* a backend ranker.
//!
//! # Divergences (documented)
//!
//! 1. **The two configs are variants of one enum.** Upstream models a base
//!    class `BaseRankConfig` with a `name` discriminator and two subclasses;
//!    the strategy fields are annotated with the base class and hold either
//!    subclass. Rust has no field-level polymorphism, so [`RankConfig`] is an
//!    enum of the two — the same treatment `memory_unit.rs` gives
//!    `BaseMemoryUnit`.
//! 2. **`args` and `is_active` are not mirrored.** Both exist to *construct*
//!    or drive a backend ranker: `milvus_support.py:96` reads `args` to build
//!    the ranker and `is_active` to decide which channels to fuse. The store
//!    is injected here, so its implementation derives them from the fields —
//!    dropping them loses nothing the fields do not carry.
//! 3. **The registry is not mirrored.** `register_result_ranker_cls` /
//!    `get_ranker_cls` map a backend name to Python callables
//!    (`result_ranking.py:14-26,49-58`); there are no Python callables here and
//!    no backend to register.
//! 4. **The pydantic bounds (`ge=0.0`, `le=1.0`, `ge=0`) are gone.** Like the
//!    other config mirrors in this batch, the fields are plain data with no
//!    constructor validation.

// ---- BaseRankConfig (result_ranking.py:29) ----

/// The channels a ranker fuses: name embedding, content embedding, content
/// BM25 (`result_ranking.py:32-34`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RankChannel {
    /// `name_dense` — the name embedding.
    #[default]
    NameDense,
    /// `content_dense` — the content embedding.
    ContentDense,
    /// `content_sparse` — the content BM25 index.
    ContentSparse,
}

/// Python `WeightedRankConfig` (`result_ranking.py:61`) — a normalized weighted
/// combination of the three channels; a zero weight excludes its channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightedRankConfig {
    /// `name_dense` (`:71`).
    pub name_dense: f64,
    /// `content_dense` (`:72`).
    pub content_dense: f64,
    /// `content_sparse` (`:73`).
    pub content_sparse: f64,
}

impl Default for WeightedRankConfig {
    /// Upstream's field defaults `0.15 / 0.6 / 0.25` (`:71-73`).
    fn default() -> Self {
        Self {
            name_dense: 0.15,
            content_dense: 0.6,
            content_sparse: 0.25,
        }
    }
}

/// Python `RRFRankConfig` (`result_ranking.py:85`) — reciprocal rank fusion of
/// the channels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RrfRankConfig {
    /// `k` (`:94`).
    pub k: i64,
    /// `name_dense` — include the name channel (`:95`).
    pub name_dense: bool,
    /// `content_dense` — include the content-embedding channel (`:96`).
    pub content_dense: bool,
    /// `content_sparse` — include the BM25 channel (`:97`).
    pub content_sparse: bool,
}

impl Default for RrfRankConfig {
    /// Upstream's field defaults `k=40`, all three channels on (`:94-97`).
    fn default() -> Self {
        Self {
            k: 40,
            name_dense: true,
            content_dense: true,
            content_sparse: true,
        }
    }
}

/// Python `BaseRankConfig` as a strategy field holds it — one of the two
/// shipped configs (divergence 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RankConfig {
    /// `WeightedRankConfig` (`:61`).
    Weighted(WeightedRankConfig),
    /// `RRFRankConfig` (`:85`).
    Rrf(RrfRankConfig),
}

impl Default for RankConfig {
    /// `BaseStrategy.rank_config`'s default is `RRFRankConfig()` (`:31`).
    fn default() -> Self {
        Self::Rrf(RrfRankConfig::default())
    }
}

impl RankConfig {
    /// Upstream's `name` discriminator — `"weighted"` (`:70`) / `"rrf"`
    /// (`:92`); the key `get_ranker_cls` looks up (divergence 3).
    pub fn name(&self) -> &'static str {
        match self {
            RankConfig::Weighted(_) => "weighted",
            RankConfig::Rrf(_) => "rrf",
        }
    }

    /// Upstream's `higher_is_better` (`:37`, `:93`) — `true` for RRF, `false`
    /// for the weighted sum.
    pub fn higher_is_better(&self) -> bool {
        match self {
            RankConfig::Weighted(_) => false,
            RankConfig::Rrf(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_strategy_ranker_is_rrf() {
        // config/graph.py:31 — `rank_config: BaseRankConfig = Field(default_factory=RRFRankConfig)`.
        assert_eq!(
            RankConfig::default(),
            RankConfig::Rrf(RrfRankConfig::default())
        );
        assert_eq!(RankConfig::default().name(), "rrf");
        assert!(RankConfig::default().higher_is_better());
    }

    #[test]
    fn the_weighted_config_keeps_upstreams_default_weights() {
        // result_ranking.py:71-73.
        let config = WeightedRankConfig::default();
        assert_eq!(config.name_dense, 0.15);
        assert_eq!(config.content_dense, 0.6);
        assert_eq!(config.content_sparse, 0.25);

        let config = RankConfig::Weighted(config);
        assert_eq!(config.name(), "weighted");
        assert!(
            !config.higher_is_better(),
            "a weighted sum is not higher-is-better"
        );
    }

    #[test]
    fn the_rrf_config_keeps_upstreams_defaults() {
        // result_ranking.py:94-97.
        let config = RrfRankConfig::default();
        assert_eq!(config.k, 40);
        assert!(config.name_dense && config.content_dense && config.content_sparse);
    }

    #[test]
    fn the_channel_names_are_the_upstream_field_names() {
        // result_ranking.py:32-34 lists the channels in this order.
        assert_eq!(
            [
                RankChannel::NameDense,
                RankChannel::ContentDense,
                RankChannel::ContentSparse
            ],
            [
                RankChannel::default(),
                RankChannel::ContentDense,
                RankChannel::ContentSparse
            ]
        );
    }
}
