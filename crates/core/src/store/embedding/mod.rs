//! Face 4 — `retrieval.embedding.base.Embedding` as the memory subsystem
//! needs it (plan §3.2).
//!
//! Three consumers in the ported range, all of them calling
//! `embed_documents` / `embed_query`:
//!
//! | consumer | upstream |
//! |---|---|
//! | `SemanticStore` | `semantic_store.py:136,231` |
//! | graph memory | `graph/graph_memory/{base,states}.py` |
//! | lite (`embeddings.py`, `manager.py`) | `lite/embeddings.py:100`, `lite/manager.py:1171,1276,1512` |
//!
//! # Divergences (documented)
//!
//! 1. **The model is injected.** Upstream builds an `OpenAIEmbedding` /
//!    `DashscopeEmbedding` / … from [`EmbeddingConfig`]; here the model is a
//!    `Arc<dyn Embedding>` the caller supplies.
//! 2. **[`EmbeddingConfig`] is mirrored here, not reused from
//!    `workflow/components/resource/retrieval_backend.rs`.** The two structs
//!    are field-for-field identical, but `workflow` is layer 3 and `memory` is
//!    layer 2, so naming that path would be an upward edge (assertion 10). The
//!    duplicate is the cheaper of the two errors; if a shared home is wanted it
//!    has to be common — a change to that file's ownership, out of this batch.
//! 3. **`embed_documents`'s `batch_size` is `Option<i64>`** — upstream declares
//!    `batch_size: Optional[int]` with no default, and the two call styles in
//!    this range differ (positional at `semantic_store.py:136`, absent
//!    elsewhere), so the port keeps it explicit.
//! 4. **`dimension` is a method, not a property.** Python's `@property
//!    @abstractmethod` becomes an ordinary `&self` method; the callers already
//!    write it as a call.
//!
//! # Module map
//!
//! - this file — the face: [`Embedding`] plus [`EmbeddingConfig`];
//! - [`openai_compatible`] — [`OpenAiCompatibleEmbedding`], the HTTP backend
//!   for an OpenAI-compatible endpoint (Z04). The double in
//!   `store/testing.rs` stays for the tests that only need the shape.

// 随 `store-net` 刀（§3.2 store 组，P6 落）：HTTP 型后端（走 reqwest）。
// 面（本文件）留在 `store-core`，故不注入后端时仍可用 `Embedding` trait。
#[cfg(feature = "store-net")]
pub mod openai_compatible;

#[cfg(feature = "store-net")]
pub use openai_compatible::OpenAiCompatibleEmbedding;

// 跨 .so 双 tokio 桥：把 embedding 调用钉扎回归属运行时（memory AAR 场景使用）。
pub mod runtime_pinned;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;

// ---- EmbeddingConfig (base_embedding.py:16-21) ----

/// Python `EmbeddingConfig` (`foundation/store/base_embedding.py:16`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingConfig {
    /// `model_name`.
    pub model_name: String,
    /// `base_url`.
    pub base_url: String,
    /// `api_key`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

// ---- the injected model ----

/// The upstream embedding model as `memory` uses it.
#[async_trait]
pub trait Embedding: Send + Sync {
    /// Python `embed_query` (line 30) — one text, one vector.
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError>;

    /// Python `embed_documents` (line 34) — the batch form.
    async fn embed_documents(
        &self,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError>;

    /// Python `dimension` (line 44).
    fn dimension(&self) -> i64;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn embedding_config_omits_an_absent_api_key() {
        // base_embedding.py:16-21 — `api_key` defaults to `None`.
        let config: EmbeddingConfig =
            serde_json::from_value(json!({"model_name": "m", "base_url": "http://x"})).unwrap();
        assert_eq!(config.api_key, None);
        assert_eq!(
            serde_json::to_value(&config).unwrap(),
            json!({"model_name": "m", "base_url": "http://x"})
        );
    }
}
