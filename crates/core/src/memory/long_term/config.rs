//! The memory engine's configuration types — the port of
//! `openjiuwen/core/memory/config/config.py` (plan §5.1).
//!
//! Upstream defines three pydantic models here. Two are mirrored below;
//! the third, [`AgentMemoryConfig`], already lives in
//! [`crate::memory::long_term_memory_contract`] — it is the per-call switch
//! block the workflow `memory_write_comp` hands to `add_messages` — and is
//! re-exported so this module still mirrors `config/config.py` as a whole.
//!
//! # Divergences (documented)
//!
//! 1. **pydantic's `field_validator` becomes an ordinary
//!    [`MemoryEngineConfig::validate`].** Upstream validates `crypto_key` when
//!    the model is constructed and raises `MEMORY_SET_CONFIG_EXECUTION_ERROR`;
//!    Rust construction cannot run a hook, so the check is an explicit method
//!    the engine calls from `set_config` (Y12), the same shape
//!    [`crate::store::vector::CollectionSchema::validate`]
//!    uses. A value that deserialises without `validate` is not checked — the
//!    one place the port is laxer than pydantic.
//! 2. **`crypto_key`'s `b''` is an empty `Vec<u8>`,** and "empty" is the
//!    encryption-off switch, exactly as upstream (`codec/aes_storage_codec.py`
//!    passes data through untouched for an empty key).
//! 3. **`default_model_cfg` / `model_cfg` are `Option<…>`.** Upstream annotates
//!    them non-optional while defaulting to `None`, which only works because
//!    pydantic does not validate defaults; the port spells the real shape.
//! 4. **`ModelRequestConfig` / `ModelClientConfig` are reused from
//!    [`crate::models::model_request_config`], not re-mirrored.** `models` is
//!    layer 1 and `memory` layer 2, so naming it is a legal downward edge
//!    (assertion 12), and the two structs are the same ones every other
//!    subsystem passes to a model client. (`EmbeddingConfig` could not be
//!    reused this way — its home is `workflow`, layer 3 — hence the mirror in
//!    [`crate::store::embedding`], §3.2 face 4.)
//! 5. **`single_turn_history_summary_max_token`'s pydantic `gt=0` is folded
//!    into the same [`validate`].** Upstream surfaces that constraint as a
//!    pydantic `ValidationError`, a different error family from the
//!    `build_error` the `crypto_key` check raises; the port reports both
//!    through the memory status code, so the engine has one failure channel
//!    for a bad config.

use serde::{Deserialize, Serialize};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::common::security::AES_KEY_LENGTH;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};

pub use crate::memory::long_term_memory_contract::AgentMemoryConfig;
use crate::store::embedding::EmbeddingConfig;

pub use super::fastpath::FastPathConfig;

/// Python `MemoryEngineConfig` (`config/config.py:13`) — the engine-wide config
/// `set_config` installs.
///
/// `Default` is written out rather than derived: pydantic's field defaults are
/// the construction defaults, while the `#[serde(default = …)]` attributes
/// only cover deserialisation (the two must agree).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryEngineConfig {
    /// `default_model_cfg`, default `None` (divergence 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model_cfg: Option<ModelRequestConfig>,
    /// `default_model_client_cfg`, default `None` (divergence 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model_client_cfg: Option<ModelClientConfig>,
    /// `forbidden_variables`, default `""` — a comma-separated list.
    #[serde(default)]
    pub forbidden_variables: String,
    /// `input_msg_max_len`, default `8192`.
    #[serde(default = "default_input_msg_max_len")]
    pub input_msg_max_len: i64,
    /// `crypto_key`, default empty (divergence 2) — empty turns encryption off.
    #[serde(default)]
    pub crypto_key: Vec<u8>,
    /// `single_turn_history_summary_max_token`, default `128`, must be `> 0`.
    #[serde(default = "default_single_turn_history_summary_max_token")]
    pub single_turn_history_summary_max_token: i64,
    /// 规则快链路配置（可选）。未提供或两个开关全关时不装配快链路，
    /// 行为与历史版本一致。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_path: Option<FastPathConfig>,
}

fn default_input_msg_max_len() -> i64 {
    8192
}

fn default_single_turn_history_summary_max_token() -> i64 {
    128
}

impl Default for MemoryEngineConfig {
    /// `MemoryEngineConfig()`'s product (`config/config.py:14-19`).
    fn default() -> Self {
        Self {
            default_model_cfg: None,
            default_model_client_cfg: None,
            forbidden_variables: String::new(),
            input_msg_max_len: default_input_msg_max_len(),
            crypto_key: Vec::new(),
            single_turn_history_summary_max_token: default_single_turn_history_summary_max_token(),
            fast_path: None,
        }
    }
}

impl MemoryEngineConfig {
    /// The `crypto_key` `field_validator` (`config/config.py:21-34`) plus the
    /// `gt=0` bound on `single_turn_history_summary_max_token`
    /// (`config/config.py:19`), both reported through
    /// `MEMORY_SET_CONFIG_EXECUTION_ERROR` (divergences 1 and 5).
    ///
    /// Called by `set_config` (Y12); see divergence 1 for why it is not
    /// automatic.
    pub fn validate(&self) -> Result<(), BaseError> {
        if !self.crypto_key.is_empty() && self.crypto_key.len() != AES_KEY_LENGTH {
            return Err(config_error(
                "crypto_key",
                format!(
                    "crypto_key must be empty or {AES_KEY_LENGTH} bytes length, got {}",
                    self.crypto_key.len()
                ),
            ));
        }

        if self.single_turn_history_summary_max_token <= 0 {
            return Err(config_error(
                "single_turn_history_summary_max_token",
                format!(
                    "single_turn_history_summary_max_token must be greater than 0, got {}",
                    self.single_turn_history_summary_max_token
                ),
            ));
        }

        Ok(())
    }
}

/// Python `MemoryScopeConfig` (`config/config.py:37`) — per-scope config,
/// stored encrypted and round-tripped through JSON
/// (`long_term_memory.py:438`), hence the serde derives.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryScopeConfig {
    /// `model_cfg`, default `None` (divergence 3).模型名、温度等。要和 model_client_cfg 一起配才生效
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_cfg: Option<ModelRequestConfig>,
    /// `model_client_cfg`, default `None` (divergence 3).抽取模型的供应商、密钥、地址。密钥入库前会加密
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_client_cfg: Option<ModelClientConfig>,
    /// `embedding_cfg`, default `None`.这个 scope 自己的向量模型。密钥同样会加密
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_cfg: Option<EmbeddingConfig>,
    /// `user_profile_definition` — the default is upstream's Chinese text.用户本人的身份、兴趣、人际关系等；告诉抽取模型什么算用户画像
    #[serde(default = "default_user_profile_definition")]
    pub user_profile_definition: String,
    /// `semantic_memory_definition` — the default is upstream's Chinese text.与时间无关的事实，什么算语义记忆
    #[serde(default = "default_semantic_memory_definition")]
    pub semantic_memory_definition: String,
    /// `episodic_memory_definition` — the default is upstream's Chinese text.与时间有关的事实，什么算叙事记忆
    #[serde(default = "default_episodic_memory_definition")]
    pub episodic_memory_definition: String,
}

fn default_user_profile_definition() -> String {
    "用户本人的肯定或否定表述（包含不限于基本身份、兴趣偏好、人际关系、资产状况）".to_string()
}

fn default_semantic_memory_definition() -> String {
    "用户对话中涉及的和时间无明确关系的事实性内容或概念".to_string()
}

fn default_episodic_memory_definition() -> String {
    "用户对话中涉及的和时间有明确关系的事实性内容或概念".to_string()
}

impl Default for MemoryScopeConfig {
    /// `MemoryScopeConfig()`'s product (`config/config.py:38-46`).
    fn default() -> Self {
        Self {
            model_cfg: None,
            model_client_cfg: None,
            embedding_cfg: None,
            user_profile_definition: default_user_profile_definition(),
            semantic_memory_definition: default_semantic_memory_definition(),
            episodic_memory_definition: default_episodic_memory_definition(),
        }
    }
}

// ---- the config error (MEMORY_SET_CONFIG_EXECUTION_ERROR) ----

/// `MEMORY_SET_CONFIG_EXECUTION_ERROR` (158001) with the `{config_type}` /
/// `{error_msg}` params the engine templates carry.
fn config_error(config_type: &str, error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", serde_json::Value::from(config_type))
        .with("error_msg", serde_json::Value::from(error_msg))
        .build(format!("{config_type} invalid"))
}

/// 快链路配置错误（与 [`config_error`] 同通道，供 fastpath 模块使用）。
pub(crate) fn fast_path_error(error_msg: &str) -> BaseError {
    config_error("fast_path", error_msg.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_upstream() {
        // config/config.py:13-19.
        let config = MemoryEngineConfig::default();
        assert!(config.default_model_cfg.is_none());
        assert!(config.default_model_client_cfg.is_none());
        assert_eq!(config.forbidden_variables, "");
        assert_eq!(config.input_msg_max_len, 8192);
        assert!(config.crypto_key.is_empty());
        assert_eq!(config.single_turn_history_summary_max_token, 128);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn an_empty_crypto_key_turns_encryption_off() {
        // config/config.py:24-25 — the empty key is returned as-is.
        let config = MemoryEngineConfig::default();
        assert!(config.crypto_key.is_empty());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn a_thirty_two_byte_crypto_key_is_accepted() {
        // config/config.py:27-28 — AES_KEY_LENGTH is the one legal length.
        let config = MemoryEngineConfig {
            crypto_key: vec![7u8; AES_KEY_LENGTH],
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn any_other_crypto_key_length_is_rejected() {
        // config/config.py:30-34 — MEMORY_SET_CONFIG_EXECUTION_ERROR (158001).
        for len in [1usize, 16, 31, 33, 64] {
            let config = MemoryEngineConfig {
                crypto_key: vec![7u8; len],
                ..Default::default()
            };
            let err = config.validate().expect_err("length must be rejected");
            assert_eq!(err.code(), 158001, "{len} bytes should be rejected");
        }
    }

    #[test]
    fn a_non_positive_summary_token_bound_is_rejected() {
        // config/config.py:19 — `gt=0` (divergence 5).
        for value in [0i64, -1] {
            let config = MemoryEngineConfig {
                single_turn_history_summary_max_token: value,
                ..Default::default()
            };
            let err = config.validate().expect_err("value must be rejected");
            assert_eq!(err.code(), 158001);
        }
    }

    #[test]
    fn scope_config_defaults_are_upstreams_definition_texts() {
        // config/config.py:42-46.
        let config = MemoryScopeConfig::default();
        assert!(config.model_cfg.is_none());
        assert!(config.model_client_cfg.is_none());
        assert!(config.embedding_cfg.is_none());
        assert_eq!(
            config.user_profile_definition,
            "用户本人的肯定或否定表述（包含不限于基本身份、兴趣偏好、人际关系、资产状况）"
        );
        assert_eq!(
            config.semantic_memory_definition,
            "用户对话中涉及的和时间无明确关系的事实性内容或概念"
        );
        assert_eq!(
            config.episodic_memory_definition,
            "用户对话中涉及的和时间有明确关系的事实性内容或概念"
        );
    }

    #[test]
    fn scope_config_round_trips_through_json() {
        // long_term_memory.py:438 — `MemoryScopeConfig.model_validate_json`.
        let config = MemoryScopeConfig::default();
        let json = serde_json::to_string(&config).expect("serialize");
        let back: MemoryScopeConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.user_profile_definition, config.user_profile_definition);
        assert_eq!(
            back.semantic_memory_definition,
            config.semantic_memory_definition
        );
    }

    #[test]
    fn agent_memory_config_is_reachable_from_this_module() {
        // config/config.py:49 — the third type, re-exported from the contract.
        let config = AgentMemoryConfig::default();
        assert!(config.enable_long_term_mem);
    }
}
