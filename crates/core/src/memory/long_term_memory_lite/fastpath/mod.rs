//! K-V 规则快链路——lite 引擎写入侧的唯一产出路。
//!
//! 本文件及 `fastpath/` 下五个数据文件从主线 `memory::long_term::fastpath`
//! 复制而来（2026-12 lite 拆分，双方独立演化；主线另有模型抽取路径，本
//! 引擎只有规则路）。与主线的差异：
//!
//! - 主线的 [`MemoryWriteFastPath`] trait 与 `KvRuleFastPath::extract ->
//!   Option<MemoryAnalyzerResult>` 服务「快链路短路模型抽取」的对照语义；
//!   lite 无模型路径，抽取器直接产出 [`MemoryRecord`] 三元组——
//!   [`KvRuleFastPath::extract_records`] 返回 `None` 表示「门控放行但抽取
//!   开关关闭」（宿主 A/B 对照配置），引擎按无写入处理；
//! - `MemoryAnalyzerResult`/summary 拼装不在面内：句子化由引擎侧
//!   `sentence.rs` 的口语化模板承担（召回向量用它）。
//!
//! 门控行为对齐主线（词表判定）：当前批 user 消息无显式记忆指令时短路，
//! 有指令且 `kv_write_fast_path` 开启时做词典规则抽取（零模型），命中即
//! 产出三元组，无命中产出空集（同样不落库）。

mod dictionary;
mod directive;
mod query_fuser;
mod rule_extractor;
mod subject;

pub use dictionary::KvDictionary;
pub use query_fuser::fuse;
use rule_extractor::KvRuleExtractor;
// 三元组统一校验（records.rs）与句子化（sentence.rs）复用的内部件。
pub(super) use dictionary::KvEntry;
pub(crate) use query_fuser::render_value;
pub(crate) use rule_extractor::extract_value;
pub(crate) use rule_extractor::trim_number;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::models::message::BaseMessage;

use super::records::MemoryRecord;

/// 快链路配置（引擎配置的 `fast_path` 段，schema 与主线逐字段兼容）。
///
/// 开关矩阵对齐 BBP 宿主现状（`DIRECTIVE_GATED` / `kvWriteFastPath`）：
///
/// | directive_gated | kv_write_fast_path | lite 行为 |
/// |---|---|---|
/// | false | false | 不抽取（引擎写入 no-op） |
/// | true  | false | 仅门控：无指令短路；有指令也不抽取（A/B 对照） |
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

/// 快链路配置错误（对齐主线 `config.rs::fast_path_error` 的错误带）。
pub(crate) fn fast_path_error(error_msg: &str) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", serde_json::Value::from("fast_path"))
        .with("error_msg", serde_json::Value::from(error_msg))
        .build("fast_path config invalid")
}

/// 词典驱动的 K-V 规则快链路（lite 写入侧的唯一实现）。
pub struct KvRuleFastPath {
    directive_gated: bool,
    kv_write_fast_path: bool,
    directives: Vec<String>,
    dictionary: Option<KvDictionary>,
}

impl KvRuleFastPath {
    /// 按配置装配。`kv_write_fast_path` 开启但词典缺失时返回配置错误
    ///（fail-fast，对齐词典加载语义）。
    pub fn from_config(config: &FastPathConfig) -> Result<Self, BaseError> {
        let dictionary = match &config.dictionary {
            Some(dictionary) => Some(dictionary.clone()),
            None if config.kv_write_fast_path => {
                return Err(fast_path_error("kv_write_fast_path requires a dictionary"));
            }
            None => None,
        };
        Ok(Self {
            directive_gated: config.directive_gated,
            kv_write_fast_path: config.kv_write_fast_path,
            directives: config.memory_directives.clone().unwrap_or_else(|| {
                directive::DEFAULT_MEMORY_DIRECTIVES
                    .iter()
                    .map(|directive| directive.to_string())
                    .collect()
            }),
            dictionary,
        })
    }

    /// 配置中的词典（值域校验、召回融合与句子化共用同一份数据）。
    pub fn dictionary(&self) -> Option<&KvDictionary> {
        self.dictionary.as_ref()
    }

    /// 对当前批消息执行规则抽取。
    ///
    /// - `None`：门控放行但 `kv_write_fast_path` 关闭（A/B 对照配置），
    ///   或词典缺失——引擎按「本轮无写入」处理；
    /// - `Some(records)`：抽取结果（命中产出三元组；指令放行但词典
    ///   无命中产出空集，同样不落库）。
    pub fn extract_records(&self, messages: &[BaseMessage]) -> Option<Vec<MemoryRecord>> {
        let user_text = directive::user_text(messages);
        // ① 指令门控：无显式记忆指令 → 本轮不产生任何写入
        if self.directive_gated {
            let directives: Vec<&str> = self.directives.iter().map(String::as_str).collect();
            if !directive::has_memory_directive(&user_text, &directives) {
                log::info!(
                    "[memory-lite] fast-path: no memory directive in current batch, skip extraction"
                );
                return Some(Vec::new());
            }
        }
        // ② 快链路关闭（仅门控开启）→ 不抽取（主线语义是放行模型路径，
        //    lite 无模型路径，等价于本轮无写入）
        if !self.kv_write_fast_path {
            return None;
        }
        // ③ 词典规则抽取：命中产出三元组（零模型）；无命中产出空集
        let dictionary = self.dictionary.as_ref()?;
        let extracted = KvRuleExtractor::extract_triples(&user_text, dictionary);
        if extracted.is_empty() {
            log::info!(
                "[memory-lite] fast-path: directive present but no dictionary key/value hit, nothing to store"
            );
        } else {
            log::info!(
                "[memory-lite] fast-path: rule extraction hit {} record(s), zero model call",
                extracted.len()
            );
        }
        Some(extracted)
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
        let fast_path = KvRuleFastPath::from_config(&config(true, true)).expect("build");
        let records = fast_path
            .extract_records(&[user_message("今天天气怎么样")])
            .expect("gated skip");
        assert!(records.is_empty());
    }

    #[test]
    fn gate_passes_but_write_off_yields_none() {
        let fast_path = KvRuleFastPath::from_config(&config(true, false)).expect("build");
        // 有指令但抽取开关关 → None（引擎按无写入处理）
        assert!(fast_path
            .extract_records(&[user_message("请记住：氛围灯红色")])
            .is_none());
    }

    #[test]
    fn rule_extraction_yields_triples() {
        let fast_path = KvRuleFastPath::from_config(&config(true, true)).expect("build");
        let records = fast_path
            .extract_records(&[user_message("请记住：我喜欢的氛围灯是红色")])
            .expect("fast path hit");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].subject, "我");
        assert_eq!(records[0].relation, "氛围灯颜色");
        assert_eq!(records[0].object, "红");
    }

    #[test]
    fn rule_extraction_keeps_named_subjects() {
        let fast_path = KvRuleFastPath::from_config(&config(true, true)).expect("build");
        let records = fast_path
            .extract_records(&[user_message("请记住，我老婆喜好氛围灯红色")])
            .expect("fast path hit");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].subject, "我老婆");
    }

    #[test]
    fn extraction_without_directive_gate_extracts_directly() {
        let fast_path = KvRuleFastPath::from_config(&config(false, true)).expect("build");
        // 门控关：无指令也直接规则抽取（词典无命中 → 空集不落库）
        let records = fast_path
            .extract_records(&[user_message("随便聊聊")])
            .expect("no gate");
        assert!(records.is_empty());
        let records = fast_path
            .extract_records(&[user_message("氛围灯我喜欢蓝色")])
            .expect("hit");
        assert_eq!(records.len(), 1);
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
    fn utterance_and_triple_paths_agree_on_canonical_values() {
        use crate::memory::long_term_memory_lite::records::validate_records;
        use crate::memory::long_term_memory_lite::MemoryRecord;

        let dict = KvDictionary::parse(
            r#"{"profile_variables":[{"key":"姓名","type":"string"}],
                "dictionary":[
                    {"key":"氛围灯颜色","type":"enum","values":["红","冰蓝"],
                     "triggers":["氛围灯颜色"],"aliases":{"暖光":"红"}},
                    {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},"unit":"%",
                     "triggers":["氛围灯亮度"]},
                    {"key":"空调主驾温度","type":"number","unit":"℃",
                     "range":{"min":16,"max":30},"triggers":["空调温度","空调习惯"]},
                    {"key":"主驾座椅加热","type":"level","range":{"min":0,"max":3},"unit":"档",
                     "triggers":["座椅加热"]},
                    {"key":"底盘高度习惯","type":"level","range":{"min":1,"max":3},"unit":"档",
                     "triggers":["底盘"],"aliases":{"低":"1","标准":"2","高":"3"}},
                    {"key":"空调手动风量","type":"level","range":{"min":1,"max":7},"unit":"档",
                     "triggers":["风量"]}
                ]}"#,
        )
        .expect("parse dictionary");
        // 同一事实的两种输入：话术 vs 各种写法的 object，归一结果必须一致
        for (query, relation, object) in [
            ("请记住，风量我习惯七档", "空调手动风量", "七档"),
            ("请记住，座椅加热习惯两档", "主驾座椅加热", "两档"),
            ("请记住，底盘习惯标准高度", "底盘高度习惯", "标准"),
            ("请记住，空调习惯二十四度半", "空调主驾温度", "二十四度半"),
            ("请记住，氛围灯亮度百分之三十", "氛围灯亮度", "百分之三十"),
            ("请记住，氛围灯我喜欢暖光", "氛围灯颜色", "暖光"),
        ] {
            let (_, utterance_value) = KvRuleExtractor::extract(query, &dict)
                .into_iter()
                .find(|(key, _)| key == relation)
                .unwrap_or_else(|| panic!("utterance must extract {relation}: {query}"));
            let entry = dict.by_key(relation).expect("entry");
            let expected = entry.value_with_unit(&utterance_value);
            let candidate = MemoryRecord {
                subject: "我".to_string(),
                relation: relation.to_string(),
                object: object.to_string(),
            };
            let (mut accepted, rejected) =
                validate_records(std::slice::from_ref(&candidate), Some(&dict));
            assert!(rejected.is_empty(), "query={query}");
            let record = accepted.pop().expect("accepted record");
            assert_eq!(record.relation, relation, "query={query}");
            assert_eq!(record.object, expected, "query={query}");
        }
    }

    #[test]
    fn custom_directives_override_default_table() {
        let custom = FastPathConfig {
            directive_gated: true,
            kv_write_fast_path: true,
            memory_directives: Some(vec!["钉一下".to_string()]),
            dictionary: Some(dictionary()),
        };
        let fast_path = KvRuleFastPath::from_config(&custom).expect("build");
        // 默认词表不含「钉一下」；自定义后指令放行——但句中无词典值，
        // 规则抽取产出空集（同样不落库）
        let records = fast_path
            .extract_records(&[user_message("帮我把氛围灯颜色钉一下")])
            .expect("directive hit, no value");
        assert!(records.is_empty());
        // 「请记住」不在自定义词表 → 门控短路
        assert!(fast_path
            .extract_records(&[user_message("请记住我的氛围灯是红色")])
            .expect("gated skip")
            .is_empty());
    }
}
