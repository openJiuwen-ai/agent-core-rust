//! 长期记忆三元组记录——lite 引擎的统一类型、校验入口与结构化存储契约
//!（从主线 `memory::long_term::records` 复制，见模块 mod.rs 的出处说明）。
//!
//! 规则 fastpath 产出 [`MemoryRecord`]（`{subject, relation, object}`），
//! 候选经 [`validate_records`] 校验/归一后，经 [`MemoryRecordStore`] 以
//! `memory_records` 批次字段交给宿主 adapter；adapter 可自由改写并负责
//! 最终落库正确性。宿主也可直接提供候选记录，复用同一套校验：relation
//! 的 key 别名归一到规范 key；object 的各种写法按与话术抽取相同的规则
//! 归一，数值型落库为「数字+单位」（`2档`、`30%`、`24℃`）。
//!
//! 拒绝原因短码（`RejectedMemoryRecord::reason`）：`empty_field`（字段为空）、
//! `field_too_long`（超长）、`unknown_relation`（relation 不在词典/画像槽位）、
//! `enum_value_rejected`（枚举外值）、`numeric_value_rejected`（数值越界）、
//! `numeric_value_unparseable`（数值不可解析）。未配置词典时仅做格式校验。

use crate::common::exception::BaseError;
use crate::memory::long_term_memory_lite::fastpath::extract_value;
use crate::memory::long_term_memory_lite::fastpath::trim_number;
use crate::memory::long_term_memory_lite::fastpath::{KvDictionary, KvEntry};

/// 一条结构化记忆记录（三元组）。三个字段均为非空文本；`user_id`
/// 是独立写入上下文（[`RecordWriteContext`]），不进入三元组。
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemoryRecord {
    /// 事实主体（如「我」「我老婆」「小明」）；为「我」时保留字面值，
    /// 主体解析不由 AAR 猜测。
    #[serde(default)]
    pub subject: String,
    /// 主体与宾语之间的关系（词典规范 key 或画像槽位 key）。
    #[serde(default)]
    pub relation: String,
    /// 关系对应的规范值：枚举规范值、数值「数字+单位」（如 `2档`、`24℃`）
    /// 或自由文本。
    #[serde(default)]
    pub object: String,
}

/// 校验失败的候选记录；`reason` 为机器可读短码（取值见模块头注释）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RejectedMemoryRecord {
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub relation: String,
    #[serde(default)]
    pub object: String,
    #[serde(default)]
    pub reason: String,
}

/// 一条记录删除过滤：字段为 `None` 的维度不过滤；`subject` 与 `relation`
/// 均 `None` 时删除写入上下文（该用户）内全部记录。
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemoryRecordDelete {
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub relation: Option<String>,
}

/// 记录写入上下文：记录按 `user_id` 隔离（userId 是 lite 引擎唯一的
/// 用户维度）。
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordWriteContext {
    #[serde(default)]
    pub user_id: Option<String>,
}

/// 一次记录提交批次：upsert、删除与被拒信息段共用同一事务边界。
/// `rejected` 是校验被拒记录的信息段（adapter 可日志/审计，不是写指令）。
pub(super) struct RecordCommit<'a> {
    /// 写入上下文的 user 维度（批次携带记录段时必填）。
    pub user_id: &'a str,
    /// 校验通过的记录（按 `(subject, relation)` upsert 语义）。
    pub records: &'a [MemoryRecord],
    /// 校验被拒的记录（信息段）。
    pub rejected: &'a [RejectedMemoryRecord],
    /// 删除过滤。
    pub deletes: &'a [MemoryRecordDelete],
}

/// 结构化记录存储契约（宿主存储模式的记录通道）。
///
/// 实现方（JNI 桥 → Java 适配器，或测试替身）在自己的事务中执行
/// [`RecordCommit`]，全成或全败；查询用于引擎侧变量视图的合成回读。
pub(super) trait MemoryRecordStore: Send + Sync {
    /// 提交一次记录批次；实现方须在自身事务内全量提交或回滚。
    ///
    /// # Errors
    /// 实现方存储失败时返回错误；调用方将该错误向上传播（不报告成功）。
    fn commit_records(&self, commit: RecordCommit<'_>) -> Result<(), BaseError>;

    /// 查询该用户的记录；`subject` 为 `None` 时返回全部主体。
    ///
    /// # Errors
    /// 实现方存储失败时返回错误。
    fn query_records(
        &self,
        user_id: &str,
        subject: Option<&str>,
    ) -> Result<Vec<MemoryRecord>, BaseError>;
}

// ---- 统一校验/归一 ----

/// subject 的长度上限（Unicode 字符数）。
const SUBJECT_MAX_CHARS: usize = 32;
/// relation 的长度上限（Unicode 字符数）。
const RELATION_MAX_CHARS: usize = 64;
/// object 的长度上限（Unicode 字符数）。
const OBJECT_MAX_CHARS: usize = 128;

const REJECT_EMPTY_FIELD: &str = "empty_field";
const REJECT_FIELD_TOO_LONG: &str = "field_too_long";
const REJECT_UNKNOWN_RELATION: &str = "unknown_relation";
const REJECT_ENUM_VALUE: &str = "enum_value_rejected";
const REJECT_NUMERIC_VALUE: &str = "numeric_value_rejected";
const REJECT_NUMERIC_PARSE: &str = "numeric_value_unparseable";

/// 统一校验入口：规则 fastpath 与模型抽取的候选都经此处校验/归一。
///
/// 配置词典时：`relation` 必须是词典规范 key、条目 `key_aliases` 中的别名
/// 或画像槽位 key（不识别词典外的 relation），写成别名时归一为规范 key。
/// `object` 按条目类型归一——enum 做「别名 → 规范值」与枚举校验；
/// percent/level/number 做值域校验并归一为「数字 + 条目单位」
///（`24.50℃`→`24.5℃`，未配置单位时为 `trim_number` 规范串）；string 等
/// 开放类型接受自由文本。object 的写法与话术抽取共用同一套规则：规范形
///（裸数字、数字+单位、枚举字面、别名）直接通过，其余写法当作一小段话术
/// 解析（`三档`、`百分之三十`、`暖光`）。未配置词典时仅做非空/长度格式
/// 校验。`subject` 只做格式校验，不做主体推断。
///
/// 逐条拒绝：非法记录进入 `rejected`（带原因短码），合法记录继续。
pub(super) fn validate_records(
    candidates: &[MemoryRecord],
    dictionary: Option<&KvDictionary>,
) -> (Vec<MemoryRecord>, Vec<RejectedMemoryRecord>) {
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    for candidate in candidates {
        match validate_one(candidate, dictionary) {
            Ok(record) => accepted.push(record),
            Err(reason) => rejected.push(RejectedMemoryRecord {
                subject: candidate.subject.clone(),
                relation: candidate.relation.clone(),
                object: candidate.object.clone(),
                reason,
            }),
        }
    }
    (accepted, rejected)
}

/// 单条校验：裁剪空白、格式检查、词典归一。
fn validate_one(
    candidate: &MemoryRecord,
    dictionary: Option<&KvDictionary>,
) -> Result<MemoryRecord, String> {
    let mut record = MemoryRecord {
        subject: candidate.subject.trim().to_string(),
        relation: candidate.relation.trim().to_string(),
        object: candidate.object.trim().to_string(),
    };
    if record.subject.is_empty() || record.relation.is_empty() || record.object.is_empty() {
        return Err(REJECT_EMPTY_FIELD.to_string());
    }
    if record.subject.chars().count() > SUBJECT_MAX_CHARS
        || record.relation.chars().count() > RELATION_MAX_CHARS
        || record.object.chars().count() > OBJECT_MAX_CHARS
    {
        return Err(REJECT_FIELD_TOO_LONG.to_string());
    }
    if let Some(dictionary) = dictionary {
        // relation 必须落在词典规范 key、其 key 别名或画像槽位 key 上；
        // 写成别名时归一为规范 key。
        let Some((entry, canonical_relation)) = dictionary.resolve_entry(&record.relation) else {
            return Err(REJECT_UNKNOWN_RELATION.to_string());
        };
        if let Some(canonical_relation) = canonical_relation {
            record.relation = canonical_relation.to_string();
        }
        match entry.entry_type.as_deref().unwrap_or("string") {
            "enum" => {
                let Some(canonical) = canonical_enum(entry, &record.object) else {
                    return Err(REJECT_ENUM_VALUE.to_string());
                };
                record.object = canonical;
            }
            "percent" | "level" | "number" => {
                record.object = canonical_numeric(entry, &record.object)?;
            }
            _ => {}
        }
    }
    Ok(record)
}

/// enum 条目 object 的规范值：先按值别名与枚举字面精确匹配，不认识时再按
/// 话术写法归一（`红色`→`红`、`15分钟`→`15`、`8点半`→`08:30`）。
/// 两种方式都不认识时返回 `None`。
fn canonical_enum(entry: &KvEntry, object: &str) -> Option<String> {
    if let Some((_, canonical)) = entry.aliases.iter().find(|(alias, _)| *alias == object) {
        return Some(canonical.clone());
    }
    if entry.values.iter().any(|value| value == object) {
        return Some(object.to_string());
    }
    extract_value(entry, object)
}

/// 数值条目（percent / level / number）object 的规范值：`数字 + 条目单位`
///（未配置单位时为裸数字）。
///
/// 分两级归一：① 规范形直接通过——裸数字，或带本条目单位的「数字+单位」，
/// 按条目值域校验；② 兜底——把 object 当作一小段话术，用与规则抽取相同的
/// 写法规则解析（`三档`、`二十四度半`、`百分之三十`），解析时已做值域筛选。
/// 被拒时返回拒绝原因短码。
fn canonical_numeric(entry: &KvEntry, object: &str) -> Result<String, String> {
    let number = entry.strip_unit(object);
    if let Ok(value) = number.parse::<f64>() {
        if out_of_range(value, entry) {
            return Err(REJECT_NUMERIC_VALUE.to_string());
        }
        return Ok(entry.value_with_unit(&trim_number(number)));
    }
    if let Some(number) = extract_value(entry, object) {
        return Ok(entry.value_with_unit(&number));
    }
    Err(numeric_reject_reason(entry, object))
}

/// 数值 object 被拒的原因：放开值域后仍能按话术规则解析出数值，说明只是
/// 越界（`numeric_value_rejected`）；否则是写法不认识
///（`numeric_value_unparseable`）。
fn numeric_reject_reason(entry: &KvEntry, object: &str) -> String {
    let mut relaxed = entry.clone();
    relaxed.range_min = None;
    relaxed.range_max = None;
    if extract_value(&relaxed, object).is_some() {
        REJECT_NUMERIC_VALUE
    } else {
        REJECT_NUMERIC_PARSE
    }
    .to_string()
}

/// 数值是否越出条目值域（未配置的边界不约束）。
fn out_of_range(value: f64, entry: &KvEntry) -> bool {
    entry.range_min.is_some_and(|min| value < min as f64)
        || entry.range_max.is_some_and(|max| value > max as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> KvDictionary {
        // 覆盖全部条目类型、单位与 key 别名的最小词典
        KvDictionary::parse(
            r#"{"profile_variables":[{"key":"姓名","type":"string"}],
                "dictionary":[
                    {"key":"氛围灯颜色","type":"enum","values":["红","冰蓝"],
                     "triggers":["氛围灯颜色"],"aliases":{"暖光":"红"}},
                    {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},"unit":"%",
                     "triggers":["氛围灯亮度"]},
                    {"key":"空调主驾温度","type":"number","unit":"℃",
                     "range":{"min":16,"max":30},"triggers":["空调温度","空调习惯"]},
                    {"key":"伴我回家时长","type":"number","unit":"秒",
                     "range":{"min":5,"max":60},"triggers":["回家照路"]},
                    {"key":"座椅按摩时长","type":"enum","unit":"分钟",
                     "values":["5","10","15","20"],"triggers":["按摩时长"]},
                    {"key":"闹钟时间","type":"enum","values":["08:00","08:30"],
                     "triggers":["闹钟时间"]},
                    {"key":"主驾座椅加热","type":"level","range":{"min":0,"max":3},"unit":"档",
                     "triggers":["座椅加热"]},
                    {"key":"底盘高度习惯","type":"level","range":{"min":1,"max":3},"unit":"档",
                     "triggers":["底盘"],"aliases":{"低":"1","标准":"2","高":"3"}},
                    {"key":"空调手动风量","type":"level","range":{"min":1,"max":7},"unit":"档",
                     "triggers":["风量"],"key_aliases":["空调风速","风速"]}
                ]}"#,
        )
        .expect("parse dictionary")
    }

    fn record(subject: &str, relation: &str, object: &str) -> MemoryRecord {
        MemoryRecord {
            subject: subject.to_string(),
            relation: relation.to_string(),
            object: object.to_string(),
        }
    }

    fn rejected_reasons(candidates: &[MemoryRecord], dict: &KvDictionary) -> Vec<String> {
        validate_records(candidates, Some(dict))
            .1
            .into_iter()
            .map(|rejected| rejected.reason)
            .collect()
    }

    /// 断言 object 归一为 `expected` 且未被拒绝。
    fn assert_normalized(dict: &KvDictionary, relation: &str, object: &str, expected: &str) {
        let (accepted, rejected) = validate_records(&[record("我", relation, object)], Some(dict));
        assert_eq!(
            accepted,
            vec![record("我", relation, expected)],
            "object={object}"
        );
        assert!(rejected.is_empty(), "object={object}");
    }

    #[test]
    fn normalizes_enum_alias_and_keeps_literal_values() {
        let dict = dictionary();
        // 别名归一
        let (accepted, rejected) =
            validate_records(&[record("我", "氛围灯颜色", "暖光")], Some(&dict));
        assert_eq!(accepted, vec![record("我", "氛围灯颜色", "红")]);
        assert!(rejected.is_empty());
        // 枚举字面原样保留
        let (accepted, _) = validate_records(&[record("我", "氛围灯颜色", "冰蓝")], Some(&dict));
        assert_eq!(accepted, vec![record("我", "氛围灯颜色", "冰蓝")]);
    }

    #[test]
    fn numeric_objects_are_stored_with_the_entry_unit() {
        let dict = dictionary();
        // 裸数字是规范形：去尾零后拼上条目单位
        assert_normalized(&dict, "氛围灯亮度", "30", "30%");
        assert_normalized(&dict, "氛围灯亮度", "40.50", "40.5%");
        assert_normalized(&dict, "空调主驾温度", "24.50", "24.5℃");
        assert_normalized(&dict, "伴我回家时长", "30", "30秒");
        assert_normalized(&dict, "主驾座椅加热", "2", "2档");
    }

    #[test]
    fn numeric_notations_normalize_like_utterances() {
        let dict = dictionary();
        // level：数字+单位、中文数字、词典别名
        assert_normalized(&dict, "主驾座椅加热", "2档", "2档");
        assert_normalized(&dict, "主驾座椅加热", "2 档", "2档");
        assert_normalized(&dict, "主驾座椅加热", "三档", "3档");
        assert_normalized(&dict, "主驾座椅加热", "两档", "2档");
        assert_normalized(&dict, "底盘高度习惯", "高", "3档");
        assert_normalized(&dict, "底盘高度习惯", "标准", "2档");
        // number：口语单位、词典单位符号、中文数字、半值
        assert_normalized(&dict, "空调主驾温度", "24度", "24℃");
        assert_normalized(&dict, "空调主驾温度", "24℃", "24℃");
        assert_normalized(&dict, "空调主驾温度", "二十四度半", "24.5℃");
        assert_normalized(&dict, "伴我回家时长", "半分钟", "30秒");
        assert_normalized(&dict, "伴我回家时长", "30秒", "30秒");
        // percent：百分号、中文数字、成数、分数
        assert_normalized(&dict, "氛围灯亮度", "30%", "30%");
        assert_normalized(&dict, "氛围灯亮度", "百分之三十", "30%");
        assert_normalized(&dict, "氛围灯亮度", "三成", "30%");
        assert_normalized(&dict, "氛围灯亮度", "一半", "50%");
    }

    #[test]
    fn enum_notations_normalize_like_utterances() {
        let dict = dictionary();
        assert_normalized(&dict, "氛围灯颜色", "红色", "红");
        assert_normalized(&dict, "氛围灯颜色", "冰蓝色", "冰蓝");
        assert_normalized(&dict, "座椅按摩时长", "15分钟", "15");
        assert_normalized(&dict, "闹钟时间", "8点半", "08:30");
    }

    #[test]
    fn rejections_keep_their_reason_codes() {
        let dict = dictionary();
        let reasons = rejected_reasons(
            &[
                // 能解析成数值但越界
                record("我", "主驾座椅加热", "四档"),
                record("我", "空调主驾温度", "31"),
                // 话术规则也解析不出
                record("我", "主驾座椅加热", "高档"),
                record("我", "主驾座椅加热", "档"),
                record("我", "主驾座椅加热", "两"),
                record("我", "氛围灯亮度", "亮一点"),
                // 范围表述不是确定值
                record("我", "空调主驾温度", "24度以下"),
                // 枚举外、relation 不认识
                record("我", "氛围灯颜色", "粉紫"),
                record("我", "不存在的key", "x"),
            ],
            &dict,
        );
        assert_eq!(
            reasons,
            [
                "numeric_value_rejected",
                "numeric_value_rejected",
                "numeric_value_unparseable",
                "numeric_value_unparseable",
                "numeric_value_unparseable",
                "numeric_value_unparseable",
                "numeric_value_unparseable",
                "enum_value_rejected",
                "unknown_relation",
            ]
        );
    }

    #[test]
    fn key_aliases_normalize_the_relation() {
        let dict = dictionary();
        let (accepted, rejected) =
            validate_records(&[record("我", "空调风速", "三档")], Some(&dict));
        assert_eq!(accepted, vec![record("我", "空调手动风量", "3档")]);
        assert!(rejected.is_empty());
    }

    #[test]
    fn unknown_relations_and_profile_slots() {
        let dict = dictionary();
        let (_, rejected) = validate_records(&[record("我", "不存在的key", "x")], Some(&dict));
        assert_eq!(rejected[0].reason, "unknown_relation");
        // 画像槽位是合法 relation，string 类型接受自由文本
        let (accepted, _) = validate_records(&[record("我", "姓名", "小明")], Some(&dict));
        assert_eq!(accepted, vec![record("我", "姓名", "小明")]);
    }

    #[test]
    fn format_rejections_without_dictionary() {
        let (accepted, rejected) = validate_records(
            &[
                record("我", "公司地址", "东来面馆"),
                record("", "公司地址", "东来面馆"),
                record("我", "公司地址", ""),
                record("我", &"长".repeat(RELATION_MAX_CHARS + 1), "x"),
            ],
            None,
        );
        assert_eq!(accepted, vec![record("我", "公司地址", "东来面馆")]);
        assert_eq!(rejected.len(), 3);
        assert!(rejected
            .iter()
            .all(|entry| entry.reason == "empty_field" || entry.reason == "field_too_long"));
    }

    #[test]
    fn trims_surrounding_whitespace() {
        let (accepted, _) = validate_records(&[record(" 我 ", " 姓名 ", " 小明 ")], None);
        assert_eq!(accepted, vec![record("我", "姓名", "小明")]);
    }
}
