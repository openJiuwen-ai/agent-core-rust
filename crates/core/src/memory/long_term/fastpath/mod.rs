//! 长期记忆的规则快链路——模型调用前的规则短路层。
//!
//! 机制形态对齐 duplexagent 的 Matcher 快路径：trait 定义「快链路插件」
//! 契约，执行点（`Generator::gen_all_memory` 调 `MemoryAnalyzer::analyze`
//! 之前）持有可选的快链路实例，命中即短路（模型调用不发起），未命中
//! 放行模型路径。与 Matcher 的差异：Matcher 与 LLM 猜测性并发、命中后
//! 取消 LLM；记忆抽取的决策点在模型调用发起之前，顺序短路即等价且
//! 更简单。
//!
//! 内置 [`KvRuleFastPath`]（词典驱动的 K-V 规则实现）是默认实现；
//! 未来宿主自定义快链路可按 `JniCallbackMatcher` 的模式经 JNI 桥接入
//!（`Some`=短路 / `None`=放行，跨界失败一律降级放行，不打断主流程）。

mod dictionary;
mod directive;
mod query_fuser;
mod rule_extractor;

pub use dictionary::{FusionTables, KvDictionary, KvEntry};
pub use query_fuser::fuse;
pub use rule_extractor::KvRuleExtractor;

use std::sync::Arc;

use crate::models::message::BaseMessage;

use super::process::extract::memory_analyzer::{MemoryAnalyzerResult, VariableResult};

/// 写入侧快链路插件契约。
///
/// `extract` 在记忆抽取的模型调用**之前**被调用：
/// - 返回 `Some(result)` = 短路完成——该结果直接替代模型抽取结果
///   （命中 → 带 variables 落库；判定无关键信息 → 全默认结果不落库）；
/// - 返回 `None` = 放行，走模型路径。
///
/// 实现方应当保证任意输入不 panic（快链路永不放大故障）；调用方对
/// 返回的错误不重试。
pub trait MemoryWriteFastPath: Send + Sync {
    /// 快链路标识（日志与未来注册表用）。
    fn id(&self) -> &str;

    /// 对当前批消息做规则抽取。
    fn extract(&self, messages: &[BaseMessage]) -> Option<MemoryAnalyzerResult>;
}

/// 快链路配置（引擎配置的 `fast_path` 段）。
///
/// 开关矩阵对齐 BBP 宿主现状（`DIRECTIVE_GATED` / `kvWriteFastPath`）：
///
/// | directive_gated | kv_write_fast_path | 行为 |
/// |---|---|---|
/// | false | false | 不装配快链路（原模型路径） |
/// | true  | false | 仅门控：无指令 → 短路跳过；有指令 → 放行模型（A/B 对照） |
/// | true  | true  | 门控 + 词典规则抽取 |
/// | false | true  | 不看指令，直接规则抽取 |
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FastPathConfig {
    /// 指令门控开关：当前批 user 消息无显式记忆指令时短路为「无关键信息」。
    #[serde(default)]
    pub directive_gated: bool,
    /// 写入快链路开关：开启且指令门控放行时走词典规则抽取（零模型）。
    #[serde(default)]
    pub kv_write_fast_path: bool,
    /// 指令词表覆盖（缺省用 [`directive::DEFAULT_MEMORY_DIRECTIVES`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_directives: Option<Vec<String>>,
    /// K-V 词典（`kv_write_fast_path` 为 true 时必需，缺省报配置错误）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<KvDictionary>,
}

impl FastPathConfig {
    /// 任一开关开启即需要装配快链路。
    pub(crate) fn enabled(&self) -> bool {
        self.directive_gated || self.kv_write_fast_path
    }
}

/// 词典驱动的 K-V 规则快链路（内置默认实现）。
///
/// 指令门控与规则抽取共用同一实现：门控是通用防线（词表判定），
/// 规则抽取依赖词典数据；两者由 [`FastPathConfig`] 的两个开关独立控制。
pub struct KvRuleFastPath {
    directive_gated: bool,
    kv_write_fast_path: bool,
    directives: Vec<String>,
    dictionary: Option<Arc<KvDictionary>>,
}

impl KvRuleFastPath {
    /// 按配置装配。`kv_write_fast_path` 开启但词典缺失时返回配置错误
    ///（fail-fast，对齐词典加载语义）。
    pub(crate) fn from_config(
        config: &FastPathConfig,
    ) -> Result<Self, crate::common::exception::BaseError> {
        let dictionary = match &config.dictionary {
            Some(dictionary) => Some(Arc::new(dictionary.clone())),
            None if config.kv_write_fast_path => {
                return Err(super::config::fast_path_error(
                    "kv_write_fast_path requires a dictionary",
                ));
            }
            None => None,
        };
        Ok(Self {
            directive_gated: config.directive_gated,
            kv_write_fast_path: config.kv_write_fast_path,
            directives: config.memory_directives.clone().unwrap_or_else(|| {
                directive::DEFAULT_MEMORY_DIRECTIVES
                    .iter()
                    .map(|s| s.to_string())
                    .collect()
            }),
            dictionary,
        })
    }
}

impl MemoryWriteFastPath for KvRuleFastPath {
    fn id(&self) -> &str {
        "kv_rule"
    }

    fn extract(&self, messages: &[BaseMessage]) -> Option<MemoryAnalyzerResult> {
        let user_text = directive::user_text(messages);
        // ① 指令门控：无显式记忆指令 → 本轮不产生任何写入（短路）
        if self.directive_gated {
            let directives: Vec<&str> = self.directives.iter().map(String::as_str).collect();
            if !directive::has_memory_directive(&user_text, &directives) {
                log::info!(
                    "[memory] fast-path {}: no memory directive in current batch, skip extraction",
                    self.id()
                );
                return Some(MemoryAnalyzerResult::default());
            }
        }
        // ② 快链路关闭（仅门控开启）→ 放行模型路径（A/B 对照保留）
        if !self.kv_write_fast_path {
            return None;
        }
        // ③ 词典规则抽取：命中且值过值域校验 → 合成结果落库（零模型）；
        //    无命中 → 合成「无关键信息」，同样不落库
        let dictionary = self.dictionary.as_ref()?;
        let extracted = rule_extractor::KvRuleExtractor::extract(&user_text, dictionary);
        if extracted.is_empty() {
            log::info!(
                "[memory] fast-path {}: directive present but no dictionary key/value hit, nothing to store",
                self.id()
            );
            return Some(MemoryAnalyzerResult::default());
        }
        log::info!(
            "[memory] fast-path {}: rule extraction hit {} key(s), zero model call",
            self.id(),
            extracted.len()
        );
        Some(analyzer_result_from_extracted(&extracted))
    }
}

/// 规则抽取结果 → 模型抽取结果形状（合成格式对齐宿主 `HostMnnModel`
/// 的快链路合成响应）。
fn analyzer_result_from_extracted(extracted: &[(String, String)]) -> MemoryAnalyzerResult {
    let variables = extracted
        .iter()
        .map(|(key, value)| VariableResult {
            variable_key: key.clone(),
            variable_value: value.clone(),
        })
        .collect();
    let mut summary = String::new();
    for (index, (key, value)) in extracted.iter().enumerate() {
        if index > 0 {
            summary.push('；');
        }
        summary.push_str("用户的");
        summary.push_str(key);
        summary.push_str("偏好为");
        summary.push_str(value);
    }
    MemoryAnalyzerResult {
        has_key_information: true,
        variables,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user_message(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: json!(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn dictionary() -> KvDictionary {
        KvDictionary::parse(
            r#"{"dictionary":[
                {"key":"氛围灯颜色","type":"enum","values":["红","蓝"],
                 "triggers":["氛围灯颜色","红色","蓝色"]}
            ]}"#,
        )
        .expect("parse")
    }

    fn config(directive_gated: bool, kv_write_fast_path: bool) -> FastPathConfig {
        FastPathConfig {
            directive_gated,
            kv_write_fast_path,
            memory_directives: None,
            dictionary: Some(dictionary()),
        }
    }

    #[test]
    fn directive_gate_short_circuits_without_directive() {
        let fast_path = KvRuleFastPath::from_config(&config(true, false)).expect("build");
        // 无指令 → 短路为全默认（模型调用不发起）
        let result = fast_path
            .extract(&[user_message("今天天气怎么样")])
            .expect("gated skip");
        assert!(!result.has_key_information);
        assert!(result.variables.is_empty());
    }

    #[test]
    fn directive_gate_passes_through_with_directive_when_fast_path_off() {
        let fast_path = KvRuleFastPath::from_config(&config(true, false)).expect("build");
        // 有指令但快链路关 → 放行模型路径
        assert!(fast_path
            .extract(&[user_message("请记住：氛围灯红色")])
            .is_none());
    }

    #[test]
    fn rule_extraction_short_circuits_with_variables() {
        let fast_path = KvRuleFastPath::from_config(&config(true, true)).expect("build");
        let result = fast_path
            .extract(&[user_message("请记住：我喜欢的氛围灯是红色")])
            .expect("fast path hit");
        assert!(result.has_key_information);
        assert_eq!(result.variables.len(), 1);
        assert_eq!(result.variables[0].variable_key, "氛围灯颜色");
        assert_eq!(result.variables[0].variable_value, "红");
        assert_eq!(result.summary, "用户的氛围灯颜色偏好为红");
    }

    #[test]
    fn rule_extraction_without_hit_is_default_result() {
        let fast_path = KvRuleFastPath::from_config(&config(true, true)).expect("build");
        let result = fast_path
            .extract(&[user_message("帮我记住特斯拉这个品牌")])
            .expect("short-circuit with empty");
        assert!(!result.has_key_information);
    }

    #[test]
    fn fast_path_without_directive_gate_extracts_directly() {
        let fast_path = KvRuleFastPath::from_config(&config(false, true)).expect("build");
        // 门控关：无指令也直接规则抽取（词典无命中 → 不落库）
        let result = fast_path
            .extract(&[user_message("随便聊聊")])
            .expect("no gate");
        assert!(!result.has_key_information);
        // 命中指令与规则时直接抽取
        let result = fast_path
            .extract(&[user_message("氛围灯我喜欢红色")])
            .expect("hit");
        assert!(result.has_key_information);
    }

    #[test]
    fn fast_path_requires_dictionary_when_write_enabled() {
        let bad = FastPathConfig {
            directive_gated: false,
            kv_write_fast_path: true,
            memory_directives: None,
            dictionary: None,
        };
        assert!(KvRuleFastPath::from_config(&bad).is_err());
    }

    #[test]
    fn custom_directives_override_default_table() {
        let custom = FastPathConfig {
            directive_gated: true,
            kv_write_fast_path: false,
            memory_directives: Some(vec!["钉一下".to_string()]),
            dictionary: None,
        };
        let fast_path = KvRuleFastPath::from_config(&custom).expect("build");
        // 默认词表不含「钉一下」；自定义后命中
        assert!(fast_path
            .extract(&[user_message("帮我把空调温度钉一下")])
            .is_none());
        assert!(fast_path
            .extract(&[user_message("请记住我的偏好")])
            .is_some());
    }
}
