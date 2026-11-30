//! 记忆 provider 的装配参数与逐轮输入。
//!
//! # 为什么单独一个文件
//!
//! [`ProviderCallContext`](super::ProviderCallContext) 是**每次调用**都构造的，
//! 只带 user / scope / session 三个 id。数据目录与模型在进程内不变，属于
//! "装配参数"，由 rail 在注册时经 [`MemoryProvider::configure`](super::MemoryProvider::configure)
//! 交一次；每次调用不重复搬运。
//!
//! # 模型两档
//!
//! | 档 | 字段 | 谁真正调模型 |
//! |---|---|---|
//! | builtin | [`MemoryRuntime::chat`] / [`MemoryRuntime::embed`] | provider 自己（拿端点发 HTTP） |
//! | host | [`MemoryRuntime::host_models`] / [`MemoryRuntime::host_embedding`] | 宿主（provider 回调） |
//!
//! [`MemoryEndpoint`] 与 `plugin::ModelPolicySnapshot` 同形但**不复用**：
//! 后者在 `plugin` 刀下，`memory-external` 不依赖 `plugin`。

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::Model;
use crate::store::Embedding;

/// 一个 OpenAI 兼容端点（builtin 档）。**含凭据**，`Debug` 不打印 `api_key`。
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEndpoint {
    /// 如 `http://host/v1`。
    pub base_url: String,
    /// 端点上的模型名。
    pub model_id: String,
    /// 凭据。服务端不校验时也要给个非空值。
    #[serde(default)]
    pub api_key: String,
}

impl fmt::Debug for MemoryEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryEndpoint")
            .field("base_url", &self.base_url)
            .field("model_id", &self.model_id)
            .field("api_key", &if self.api_key.is_empty() { "" } else { "***" })
            .finish()
    }
}

/// 记忆引擎用模型的用途。宿主可按用途给不同模型（如精排用快模型）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryPurpose {
    /// 抽取。在写线程上，可以等。
    Extract,
    /// 精排。在用户关键路径上。
    Rerank,
    /// 整理 / 遗忘判定。
    Govern,
    /// 润色。
    Polish,
    /// 关系构建 / 语义合并。
    Relation,
}

impl MemoryPurpose {
    /// 线上的字符串形式（与 serde 一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Extract => "extract",
            Self::Rerank => "rerank",
            Self::Govern => "govern",
            Self::Polish => "polish",
            Self::Relation => "relation",
        }
    }
}

/// host 档：按用途给一个模型。`None` = 这个用途没有模型，引擎据此跳过那一步。
pub trait MemoryModelSource: Send + Sync {
    /// 返回模型与调用时用的模型名。
    fn model_for(&self, purpose: MemoryPurpose) -> Option<(Arc<Model>, String)>;
}

/// 所有用途共用同一个模型（最常见：agent 自己的 LLM）。
pub struct SingleModelSource {
    pub model: Arc<Model>,
    pub model_name: String,
}

impl MemoryModelSource for SingleModelSource {
    fn model_for(&self, _purpose: MemoryPurpose) -> Option<(Arc<Model>, String)> {
        Some((Arc::clone(&self.model), self.model_name.clone()))
    }
}

/// 装配参数。rail 注册时经 `configure` 交给 provider 一次。
#[derive(Clone, Default)]
pub struct MemoryRuntime {
    /// 落盘根目录。不同用户给不同目录 ⇒ 天然隔离。
    pub data_root: Option<PathBuf>,
    /// builtin 档：对话端点。
    pub chat: Option<MemoryEndpoint>,
    /// builtin 档：向量端点。
    pub embed: Option<MemoryEndpoint>,
    /// host 档：按用途给模型。
    pub host_models: Option<Arc<dyn MemoryModelSource>>,
    /// host 档：向量化。
    pub host_embedding: Option<Arc<dyn Embedding>>,
    /// 其余 `memory.*` 配置键。
    pub config: BTreeMap<String, Value>,
}

impl fmt::Debug for MemoryRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryRuntime")
            .field("data_root", &self.data_root)
            .field("chat", &self.chat)
            .field("embed", &self.embed)
            .field("host_models", &self.host_models.is_some())
            .field("host_embedding", &self.host_embedding.is_some())
            .field("config", &self.config)
            .finish()
    }
}

/// 一次 invoke 内攒下的内容：每圈助手回复 + 工具结果。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnInput {
    /// 最近一圈助手回复。工具调用轮次可能没有文本。
    #[serde(default)]
    pub assistant_text: Option<String>,
    /// 本次 invoke 内的工具结果（按发生顺序）。
    #[serde(default)]
    pub tool_results: Vec<Value>,
}

impl TurnInput {
    /// 什么都没攒到。
    pub fn is_empty(&self) -> bool {
        self.assistant_text.as_deref().unwrap_or("").trim().is_empty()
            && self.tool_results.is_empty()
    }
}

/// `flush` 回执。**`dropped` 必须如实上报**：丢了多少条要让宿主看见。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlushReport {
    /// 等到落盘的条数。
    #[serde(default)]
    pub flushed: usize,
    /// 超出等待预算仍未落盘的条数。
    #[serde(default)]
    pub dropped: usize,
    /// 耗时（毫秒）。
    #[serde(default)]
    pub elapsed_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_debug_hides_the_key() {
        let endpoint = MemoryEndpoint {
            base_url: "http://x/v1".into(),
            model_id: "m".into(),
            api_key: "sk-secret".into(),
        };
        let text = format!("{endpoint:?}");
        assert!(!text.contains("sk-secret"), "{text}");
        assert!(text.contains("***"), "{text}");
    }

    #[test]
    fn purpose_serializes_as_snake_case() {
        assert_eq!(serde_json::to_string(&MemoryPurpose::Rerank).unwrap(), "\"rerank\"");
        assert_eq!(MemoryPurpose::Relation.as_str(), "relation");
    }

    #[test]
    fn empty_turn_is_empty() {
        assert!(TurnInput::default().is_empty());
        assert!(TurnInput { assistant_text: Some("  ".into()), ..Default::default() }.is_empty());
        assert!(!TurnInput { tool_results: vec![Value::Null], ..Default::default() }.is_empty());
    }
}
