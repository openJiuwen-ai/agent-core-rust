//! 跨 .so 双 tokio 桥：把 embedding 调用“钉扎”回引擎归属的运行时。
//!
//! 背景与解法同 `crate::models::model_clients::runtime_pinned`：两份 .so 各自
//! 内嵌一份 tokio，thread-local 运行时上下文互不可见；被 core AAR 的 rail
//! poll 时，memory AAR 侧的 HTTP embedding 内部查不到运行时会直接 panic，
//! 且 panic 跨 .so 属 foreign exception 无法捕获。此代理把每次异步调用
//! `Runtime::spawn` 回归属运行时，`JoinHandle` 可在任意上下文安全 await。

use std::sync::Arc;

use async_trait::async_trait;
use tokio::runtime::Handle;

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::Embedding;

/// [`Embedding`] 的归属运行时钉扎代理。
pub struct RuntimePinnedEmbedding {
    /// 真实 embedding 实现。Arc 以便每次调用把引用移入归属运行时的任务。
    inner: Arc<dyn Embedding>,
    /// 归属运行时句柄；`spawn` 基于句柄派发，不依赖当前线程的 tokio 上下文。
    handle: Handle,
}

impl RuntimePinnedEmbedding {
    /// 以当前线程所处的 tokio 运行时为归属运行时包装 `embedding`。
    ///
    /// 必须在归属运行时上下文内调用（引擎创建时的 `block_on` 中），否则
    /// 返回配置错误——宁可显式失败，也不静默钉到空句柄。
    pub fn new(embedding: Arc<dyn Embedding>) -> Result<Self, BaseError> {
        let handle = Handle::try_current().map_err(|_| {
            build_error(
                StatusCode::ConfigError,
                "runtime-pinned embedding must be created inside its home tokio runtime",
            )
        })?;
        Ok(Self { inner: embedding, handle })
    }
}

#[async_trait]
impl Embedding for RuntimePinnedEmbedding {
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let text = text.to_owned();
        handle
            .spawn(async move { inner.embed_query(&text).await })
            .await
            .map_err(|error| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("pinned embedding task failed: {error}"),
                )
            })?
    }

    async fn embed_documents(
        &self,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        let inner = Arc::clone(&self.inner);
        let handle = self.handle.clone();
        let texts = texts.to_vec();
        handle
            .spawn(async move { inner.embed_documents(&texts, batch_size).await })
            .await
            .map_err(|error| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("pinned embedding task failed: {error}"),
                )
            })?
    }

    fn dimension(&self) -> i64 {
        self.inner.dimension()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EchoEmbedding;

    #[async_trait]
    impl Embedding for EchoEmbedding {
        async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(vec![text.len() as f64])
        }

        async fn embed_documents(
            &self,
            texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(texts.iter().map(|t| vec![t.len() as f64]).collect())
        }

        fn dimension(&self) -> i64 {
            1
        }
    }

    #[test]
    fn pinned_embedding_rejects_creation_outside_any_runtime() {
        let error = RuntimePinnedEmbedding::new(Arc::new(EchoEmbedding))
            .err()
            .expect("must refuse to pin without a home runtime");
        assert!(error.message().contains("home tokio runtime"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pinned_embedding_works_from_a_foreign_runtime() {
        let pinned = RuntimePinnedEmbedding::new(Arc::new(EchoEmbedding)).unwrap();
        let result = std::thread::spawn(move || {
            // 异线程 + 另一个 current-thread runtime：上下文不可见，
            // 只有基于句柄的派发才能正确路由。
            let foreign = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            foreign.block_on(async {
                let one = pinned.embed_query("hello").await.unwrap();
                let many = pinned
                    .embed_documents(&["a".to_string(), "ab".to_string()], None)
                    .await
                    .unwrap();
                (one, many)
            })
        })
        .join()
        .expect("foreign thread must not panic");
        assert_eq!(result.0, vec![5.0]);
        assert_eq!(result.1, vec![vec![1.0], vec![2.0]]);
    }
}
