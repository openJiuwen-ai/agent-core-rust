//! K-V 词典——规则快链路的数据层。
//!
//! 词典是宿主持有的业务数据资产（车控偏好 key 库），不内置在 core：
//! 调用方从 assets（或任何来源）读出 JSON 文本，经引擎配置注入，由
//! [`KvDictionary::parse`] 解析为带索引的结构。key 清单、值域、触发词、
//! 别名全部来自词典数据；本模块只定义 schema、做加载校验和建索引，
//! 不包含任何具体 key。
//!
//! 解析失败的语义对齐宿主 Java 版（`KvDictionary.load`）：词典是核心
//! 配置资产，文件缺失、格式非法、key 为空或重复一律报错，不允许静默
//! 退化成「无变量抽取」。
//!
//! 顶层 `fusion` 段是可选的召回融合覆盖配置（锚点/修饰符/偏好信号词/
//! 命令动词）。缺省时 [`super::query_fuser`] 使用内置 L0 默认表；提供时
//! 整表覆盖对应项。

use std::collections::HashMap;

use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// 词典 schema 版本（JSON 顶层 `version` 字段，供后续兼容性判断）。
#[derive(Clone, Debug, PartialEq)]
pub struct KvDictionary {
    version: i64,
    /// 用户画像变量（姓名/饮品/食物/居住地等开放槽位）。
    profile_variables: Vec<KvEntry>,
    /// 车控偏好词典（key 全中文，全局唯一）。
    dictionary: Vec<KvEntry>,
    /// key → 词典条目下标（加载时构建，仅覆盖 `dictionary` 段）。
    entries_by_key: HashMap<String, usize>,
    /// 值 → 拥有该值的枚举条目数（惰性语义改为加载期构建）：只有「独占值」
    /// 才允许做命中信号——「自动/标准/开」等多域共有值出现在文本里不代表
    /// 命中任何条目，这是防组合爆炸的第一道闸。
    enum_value_ownership: HashMap<String, usize>,
    /// key 别名 → 规范 key（画像槽位与词典条目共用；加载期校验唯一）。
    canonical_keys_by_alias: HashMap<String, String>,
    /// 召回融合的覆盖表（可选）。缺省时融合器使用内置 L0 默认表。
    fusion: Option<FusionTables>,
}

/// 一条可记忆的车控/画像 key 的 schema。
///
/// `entry_type` 取值 `string`（画像开放槽位）/ `percent` / `enum` / `level`
/// / `number`；percent/level/number 用 `range_min`/`range_max`（level 的
/// 上下限即档位范围）；enum 用 `values` 全量枚举；`unit` 为单位锚点
/// （抽取与渲染共用，数值规范值以「数字+单位」落库）；`key_aliases`
/// 让宿主传入的别名 relation 归一到本条目的规范 key。
#[derive(Clone, Debug, PartialEq)]
pub struct KvEntry {
    /// 变量名（落库 key，全局唯一）。
    pub key: String,
    /// 所属设备域（展示/分类用）。
    pub domain: Option<String>,
    /// 值类型：string | percent | enum | level | number。
    pub entry_type: Option<String>,
    /// 数值域下界（percent/level/number）。
    pub range_min: Option<i64>,
    /// 数值域上界（percent/level/number）。
    pub range_max: Option<i64>,
    /// 单位锚点（number 的 ℃/秒/%、level 的档；数值型枚举的 N+unit 模式）。
    /// 数值规范值以「数字+单位」落库，单位取此字段。
    pub unit: Option<String>,
    /// enum 全量枚举值。
    pub values: Vec<String>,
    /// 条目描述（prompt 变量定义用）。
    pub description: Option<String>,
    /// 命中触发词（文本包含任一即视为聊到该条目的域）。
    pub triggers: Vec<String>,
    /// 口语近邻 → 规范值（规则抽取的归一化字典，键也算命中信号）。
    /// 保持 JSON 书写序。
    pub aliases: Vec<(String, String)>,
    /// key 的别名（JSON `key_aliases`）：宿主传入的 relation 写成别名时归一
    /// 到本条目的规范 key。规则抽取不使用（relation 取自条目本身）。
    key_aliases: Vec<String>,
}

impl KvEntry {
    /// 去掉数值文本末尾可选的本条目单位（`2档`→`2`）；不带单位时原样返回。
    pub(crate) fn strip_unit<'a>(&self, value: &'a str) -> &'a str {
        self.unit
            .as_deref()
            .and_then(|unit| value.strip_suffix(unit))
            .map_or(value, str::trim_end)
    }

    /// 数值规范值：数字串 + 本条目单位（`2`→`2档`）；未配置单位时为裸数字。
    pub(crate) fn value_with_unit(&self, number: &str) -> String {
        format!("{number}{}", self.unit.as_deref().unwrap_or_default())
    }

    /// 是否为数值型条目（percent / level / number）。
    pub(crate) fn is_numeric(&self) -> bool {
        matches!(
            self.entry_type.as_deref(),
            Some("percent" | "level" | "number")
        )
    }
}

/// 召回融合覆盖表——与内置 L0 默认表同构的四张表。
///
/// 提供任一表即整表覆盖对应内置默认；未提供的表继续用内置默认。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FusionTables {
    /// 融合锚点 → 有序可融合 key 列表（列表序即定语串接顺序）。
    pub anchors: Vec<(String, Vec<String>)>,
    /// 渲染后缀：key → 值后缀（红+色=红色、30+%亮度=30%亮度）。
    pub modifiers: HashMap<String, String>,
    /// 偏好信号词：含任一即视为偏好表述而非设备命令。
    pub preference_markers: Vec<String>,
    /// 命令动词：命令型 query 至少包含其一。
    pub command_verbs: Vec<String>,
}

impl KvDictionary {
    /// 解析词典 JSON 文本。
    ///
    /// # Errors
    /// JSON 非法、`dictionary` 缺失或为空、key 为空或重复、key 别名空白/重复/
    /// 与规范 key 重名时返回 `MEMORY_SET_CONFIG_EXECUTION_ERROR`。
    pub fn parse(json: &str) -> Result<Self, BaseError> {
        let value: Value = serde_json::from_str(json)
            .map_err(|e| dictionary_error(&format!("invalid JSON: {e}")))?;
        Self::from_value(&value)
    }

    /// 从已解析的 JSON 值构建词典（`Deserialize` 的自定义实现复用此处）。
    pub(crate) fn from_value(value: &Value) -> Result<Self, BaseError> {
        let object = value
            .as_object()
            .ok_or_else(|| dictionary_error("dictionary must be a JSON object"))?;
        let dictionary = object
            .get("dictionary")
            .and_then(Value::as_array)
            .ok_or_else(|| dictionary_error("dictionary array is required"))?;
        if dictionary.is_empty() {
            return Err(dictionary_error("dictionary must not be empty"));
        }
        let profile_variables = parse_entries(
            object
                .get("profile_variables")
                .and_then(Value::as_array)
                .map(|v| v.as_slice())
                .unwrap_or_default(),
        )?;
        let dictionary_entries = parse_entries(dictionary.as_slice())?;

        // key 唯一性只在主词典内校验（画像槽位与词典 key 属不同命名空间）
        let mut entries_by_key = HashMap::with_capacity(dictionary_entries.len());
        for (index, entry) in dictionary_entries.iter().enumerate() {
            if entry.key.trim().is_empty() {
                return Err(dictionary_error("dictionary entry has a blank key"));
            }
            if entries_by_key.insert(entry.key.clone(), index).is_some() {
                return Err(dictionary_error(&format!(
                    "duplicate dictionary key: {}",
                    entry.key
                )));
            }
        }

        // 独占值倒排：只统计 enum 条目的 values（画像与数值型不参与命中信号）
        let mut enum_value_ownership: HashMap<String, usize> = HashMap::new();
        for entry in &dictionary_entries {
            if entry.entry_type.as_deref() != Some("enum") {
                continue;
            }
            for value in &entry.values {
                *enum_value_ownership.entry(value.clone()).or_insert(0) += 1;
            }
        }

        // key 别名倒排：别名在画像槽位与词典的全部条目中唯一，且不得与规范
        // key 重名（重名会让 relation 的归属产生歧义）
        let is_canonical_key = |name: &str| {
            entries_by_key.contains_key(name)
                || profile_variables.iter().any(|entry| entry.key == name)
        };
        let mut canonical_keys_by_alias: HashMap<String, String> = HashMap::new();
        for entry in dictionary_entries.iter().chain(profile_variables.iter()) {
            for alias in &entry.key_aliases {
                if alias.trim().is_empty() {
                    return Err(dictionary_error("dictionary entry has a blank key alias"));
                }
                if is_canonical_key(alias) {
                    return Err(dictionary_error(&format!(
                        "key alias must not equal a canonical key: {alias}"
                    )));
                }
                if canonical_keys_by_alias
                    .insert(alias.clone(), entry.key.clone())
                    .is_some()
                {
                    return Err(dictionary_error(&format!("duplicate key alias: {alias}")));
                }
            }
        }

        let fusion = object
            .get("fusion")
            .filter(|v| !v.is_null())
            .map(parse_fusion_tables)
            .transpose()?;

        Ok(Self {
            version: object.get("version").and_then(Value::as_i64).unwrap_or(0),
            profile_variables,
            dictionary: dictionary_entries,
            entries_by_key,
            enum_value_ownership,
            canonical_keys_by_alias,
            fusion,
        })
    }

    /// 词典 schema 版本。
    #[cfg(test)]
    pub(crate) fn version(&self) -> i64 {
        self.version
    }

    /// 用户画像变量（开放槽位）。
    pub(crate) fn profile_variables(&self) -> &[KvEntry] {
        &self.profile_variables
    }

    /// 全量车控词典。
    pub(crate) fn dictionary(&self) -> &[KvEntry] {
        &self.dictionary
    }

    /// 按 key 精确查找主词典条目。
    pub(crate) fn by_key(&self, key: &str) -> Option<&KvEntry> {
        self.entries_by_key
            .get(key)
            .map(|&index| &self.dictionary[index])
    }

    /// 按 relation 名称解析词典条目。返回 (条目, 规范 key)：`relation` 本身
    /// 就是规范 key 时第二项为 `None`（无需归一）；命中某个条目的 key 别名
    /// 时为该条目的规范 key。两者都不是时返回 `None`。
    pub(crate) fn resolve_entry(&self, relation: &str) -> Option<(&KvEntry, Option<&str>)> {
        if let Some(&index) = self.entries_by_key.get(relation) {
            return Some((&self.dictionary[index], None));
        }
        if let Some(entry) = self
            .profile_variables
            .iter()
            .find(|entry| entry.key == relation)
        {
            return Some((entry, None));
        }
        let canonical = self.canonical_keys_by_alias.get(relation)?;
        if let Some(&index) = self.entries_by_key.get(canonical) {
            return Some((&self.dictionary[index], Some(canonical.as_str())));
        }
        self.profile_variables
            .iter()
            .find(|entry| entry.key == canonical.as_str())
            .map(|entry| (entry, Some(canonical.as_str())))
    }

    /// 枚举值被几个条目拥有（0 = 无条目拥有）。
    pub(crate) fn enum_value_ownership(&self, value: &str) -> usize {
        self.enum_value_ownership.get(value).copied().unwrap_or(0)
    }

    /// 融合覆盖表（可选）。
    pub(crate) fn fusion(&self) -> Option<&FusionTables> {
        self.fusion.as_ref()
    }
}

impl serde::Serialize for KvDictionary {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("version", &self.version)?;
        map.serialize_entry("profile_variables", &self.profile_variables)?;
        map.serialize_entry("dictionary", &self.dictionary)?;
        map.end()
    }
}

impl<'de> serde::Deserialize<'de> for KvDictionary {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_value(&value).map_err(serde::de::Error::custom)
    }
}

/// 解析条目数组（词典与画像槽位共用）。
fn parse_entries(values: &[Value]) -> Result<Vec<KvEntry>, BaseError> {
    let mut entries = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let object = value
            .as_object()
            .ok_or_else(|| dictionary_error(&format!("entry {index} must be an object")))?;
        let key = object
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let aliases = object
            .get("aliases")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(alias, canonical)| {
                        (
                            alias.clone(),
                            canonical.as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect::<Vec<(String, String)>>()
            })
            .unwrap_or_default();
        entries.push(KvEntry {
            key,
            domain: object
                .get("domain")
                .and_then(Value::as_str)
                .map(str::to_string),
            entry_type: object
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_string),
            range_min: object
                .get("range")
                .and_then(Value::as_object)
                .and_then(|range| range.get("min"))
                .and_then(Value::as_i64),
            range_max: object
                .get("range")
                .and_then(Value::as_object)
                .and_then(|range| range.get("max"))
                .and_then(Value::as_i64),
            unit: object
                .get("unit")
                .and_then(Value::as_str)
                .map(str::to_string),
            values: string_array(object.get("values")),
            description: object
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string),
            triggers: string_array(object.get("triggers")),
            aliases,
            key_aliases: string_array(object.get("key_aliases")),
        });
    }
    Ok(entries)
}

/// 解析顶层 `fusion` 覆盖段。
fn parse_fusion_tables(value: &Value) -> Result<FusionTables, BaseError> {
    let object = value
        .as_object()
        .ok_or_else(|| dictionary_error("fusion must be a JSON object"))?;
    let anchors = object.get("anchors").and_then(Value::as_object).map(|map| {
        map.iter()
            .map(|(anchor, keys)| {
                (
                    anchor.clone(),
                    keys.as_array()
                        .map(|keys| string_array(Some(&Value::Array(keys.clone()))))
                        .unwrap_or_default(),
                )
            })
            .collect::<Vec<(String, Vec<String>)>>()
    });
    let modifiers = object
        .get("modifiers")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, suffix)| (key.clone(), suffix.as_str().unwrap_or_default().to_string()))
                .collect::<HashMap<String, String>>()
        });
    Ok(FusionTables {
        anchors: anchors.unwrap_or_default(),
        modifiers: modifiers.unwrap_or_default(),
        preference_markers: string_array(object.get("preference_markers")),
        command_verbs: string_array(object.get("command_verbs")),
    })
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn dictionary_error(message: &str) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", serde_json::Value::from("kv_dictionary"))
        .with("error_msg", serde_json::Value::from(message))
        .build("kv_dictionary invalid")
}

impl serde::Serialize for KvEntry {
    /// 序列化形态对齐输入 schema（`type` / `range` / `aliases` 对象），
    /// 保证引擎配置含词典时可完整 round-trip。
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(10))?;
        map.serialize_entry("key", &self.key)?;
        if let Some(domain) = &self.domain {
            map.serialize_entry("domain", domain)?;
        }
        if let Some(entry_type) = &self.entry_type {
            map.serialize_entry("type", entry_type)?;
        }
        if self.range_min.is_some() || self.range_max.is_some() {
            let range = serde_json::json!({
                "min": self.range_min,
                "max": self.range_max,
            });
            map.serialize_entry("range", &range)?;
        }
        if let Some(unit) = &self.unit {
            map.serialize_entry("unit", unit)?;
        }
        map.serialize_entry("values", &self.values)?;
        if let Some(description) = &self.description {
            map.serialize_entry("description", description)?;
        }
        map.serialize_entry("triggers", &self.triggers)?;
        if !self.key_aliases.is_empty() {
            map.serialize_entry("key_aliases", &self.key_aliases)?;
        }
        let mut aliases = serde_json::Map::new();
        for (alias, canonical) in &self.aliases {
            aliases.insert(alias.clone(), serde_json::Value::String(canonical.clone()));
        }
        map.serialize_entry("aliases", &aliases)?;
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_json(key: &str, entry_type: &str) -> String {
        format!(
            r#"{{"key":"{key}","type":"{entry_type}","triggers":["{key}"],"values":["a","b"]}}"#
        )
    }

    #[test]
    fn parses_the_full_shape_and_indexes_keys() {
        let json = format!(
            r#"{{"version":3,"profile_variables":[{}],"dictionary":[{},{},{}]}}"#,
            entry_json("姓名", "string"),
            entry_json("氛围灯颜色", "enum"),
            entry_json("音量习惯", "percent"),
            entry_json("空调主驾温度", "number")
        );
        let dictionary = KvDictionary::parse(&json).expect("parse");
        assert_eq!(dictionary.version(), 3);
        assert_eq!(dictionary.profile_variables().len(), 1);
        assert_eq!(dictionary.dictionary().len(), 3);
        assert!(dictionary.by_key("氛围灯颜色").is_some());
        assert!(dictionary.by_key("不存在的key").is_none());
        // 画像槽位不在主词典索引内
        assert!(dictionary.by_key("姓名").is_none());
    }

    #[test]
    fn enum_value_ownership_counts_only_enum_entries() {
        let json = format!(
            r#"{{"dictionary":[{},{}]}}"#,
            r#"{"key":"氛围灯颜色","type":"enum","values":["红","自动"]}"#,
            r#"{"key":"大灯常用模式","type":"enum","values":["自动"]}"#
        );
        let dictionary = KvDictionary::parse(&json).expect("parse");
        assert_eq!(dictionary.enum_value_ownership("红"), 1);
        assert_eq!(dictionary.enum_value_ownership("自动"), 2);
        assert_eq!(dictionary.enum_value_ownership("不存在"), 0);
    }

    #[test]
    fn duplicate_and_blank_keys_are_rejected() {
        let duplicated = format!(
            r#"{{"dictionary":[{},{}]}}"#,
            entry_json("氛围灯颜色", "enum"),
            entry_json("氛围灯颜色", "enum")
        );
        let error = KvDictionary::parse(&duplicated).expect_err("duplicate key");
        assert_eq!(error.code(), 158001);

        let blank = format!(r#"{{"dictionary":[{{"key":"  ","type":"enum"}}]}}"#);
        assert!(KvDictionary::parse(&blank).is_err());

        let empty = r#"{"dictionary":[]}"#;
        assert!(KvDictionary::parse(empty).is_err());
        assert!(KvDictionary::parse("not json").is_err());
    }

    #[test]
    fn aliases_keep_the_written_order() {
        let json = r#"{"dictionary":[{"key":"氛围灯冷暖色","type":"enum",
            "values":["冷白","暖白"],
            "aliases":{"暖光":"暖白","冷光":"冷白"}}]}"#;
        let dictionary = KvDictionary::parse(json).expect("parse");
        let entry = dictionary.by_key("氛围灯冷暖色").expect("entry");
        assert_eq!(
            entry.aliases,
            vec![
                ("暖光".to_string(), "暖白".to_string()),
                ("冷光".to_string(), "冷白".to_string())
            ]
        );
    }

    #[test]
    fn optional_fusion_section_is_parsed_and_keeps_anchor_order() {
        let json = r#"{"dictionary":[{"key":"氛围灯颜色","type":"enum","values":["红"]}],
            "fusion":{"anchors":{"氛围灯":["氛围灯颜色","氛围灯模式"],"空调":["空调主驾温度"]},
            "modifiers":{"氛围灯颜色":"色"},"preference_markers":["喜欢"],"command_verbs":["打开"]}}"#;
        let dictionary = KvDictionary::parse(json).expect("parse");
        let fusion = dictionary.fusion().expect("fusion section");
        assert_eq!(fusion.anchors.len(), 2);
        assert_eq!(fusion.anchors[0].0, "氛围灯");
        assert_eq!(fusion.anchors[0].1, vec!["氛围灯颜色", "氛围灯模式"]);
        assert_eq!(fusion.anchors[1].0, "空调");
        assert_eq!(
            fusion.modifiers.get("氛围灯颜色").map(String::as_str),
            Some("色")
        );
        assert_eq!(fusion.preference_markers, vec!["喜欢".to_string()]);
        assert_eq!(fusion.command_verbs, vec!["打开".to_string()]);
    }

    #[test]
    fn round_trips_through_serde() {
        let json = format!(
            r#"{{"version":1,"dictionary":[{}]}}"#,
            entry_json("氛围灯颜色", "enum")
        );
        let dictionary = KvDictionary::parse(&json).expect("parse");
        let serialized = serde_json::to_string(&dictionary).expect("serialize");
        let back: KvDictionary = serde_json::from_str(&serialized).expect("deserialize");
        assert_eq!(back.version(), dictionary.version());
        assert_eq!(back.dictionary().len(), 1);
        assert!(back.by_key("氛围灯颜色").is_some());
    }

    #[test]
    fn key_aliases_are_kept_through_serde() {
        let json = r#"{"dictionary":[
            {"key":"空调手动风量","type":"level","range":{"min":1,"max":7},
             "triggers":["风量"],"key_aliases":["空调风速","风速"]},
            {"key":"大灯常用模式","type":"enum","values":["自动"]}]}"#;
        let dictionary = KvDictionary::parse(json).expect("parse");
        let serialized = serde_json::to_string(&dictionary).expect("serialize");
        assert!(serialized.contains(r#""key_aliases":["空调风速","风速"]"#));
        let back: KvDictionary = serde_json::from_str(&serialized).expect("deserialize");
        let (_, key) = back.resolve_entry("空调风速").expect("alias hit");
        assert_eq!(key, Some("空调手动风量"));
    }

    #[test]
    fn entries_without_key_aliases_serialize_without_the_field() {
        let json = format!(
            r#"{{"version":1,"dictionary":[{}]}}"#,
            entry_json("氛围灯颜色", "enum")
        );
        let dictionary = KvDictionary::parse(&json).expect("parse");
        let serialized = serde_json::to_string(&dictionary).expect("serialize");
        assert!(!serialized.contains("key_aliases"));
    }

    #[test]
    fn key_aliases_resolve_to_canonical_keys() {
        let json = r#"{"profile_variables":[{"key":"姓名","type":"string","key_aliases":["名字"]}],
            "dictionary":[{"key":"空调手动风量","type":"level","range":{"min":1,"max":7},
                "triggers":["风量"],"key_aliases":["空调风速","风速"]}]}"#;
        let dictionary = KvDictionary::parse(json).expect("parse");
        let (entry, key) = dictionary.resolve_entry("空调风速").expect("alias hit");
        assert_eq!(key, Some("空调手动风量"));
        assert_eq!(entry.key, "空调手动风量");
        // 规范 key 原样解析：第二项为 None，表示无需归一
        let (_, key) = dictionary
            .resolve_entry("空调手动风量")
            .expect("canonical key");
        assert_eq!(key, None);
        // 画像槽位的 key 别名同样归一
        let (entry, key) = dictionary.resolve_entry("名字").expect("profile alias");
        assert_eq!(key, Some("姓名"));
        assert_eq!(entry.key, "姓名");
        assert!(dictionary.resolve_entry("不存在的别名").is_none());
    }

    #[test]
    fn key_aliases_must_be_unique_and_not_shadow_keys() {
        let entry = |key: &str, aliases: &str| {
            format!(
                r#"{{"key":"{key}","type":"level","range":{{"min":1,"max":7}},
                    "triggers":["{key}"],"key_aliases":{aliases}}}"#
            )
        };
        // 同一别名属于两个条目
        let duplicated = format!(
            r#"{{"dictionary":[{},{}]}}"#,
            entry("空调手动风量", r#"["风速"]"#),
            entry("空调自动风量上限", r#"["风速"]"#)
        );
        assert!(KvDictionary::parse(&duplicated).is_err());
        // 别名与另一个条目的规范 key 重名
        let shadowing = format!(
            r#"{{"dictionary":[{},{}]}}"#,
            entry("空调手动风量", r#"["空调自动风量上限"]"#),
            entry("空调自动风量上限", "[]")
        );
        assert!(KvDictionary::parse(&shadowing).is_err());
        // 别名与自己的规范 key 相同
        let self_named = format!(
            r#"{{"dictionary":[{}]}}"#,
            entry("空调手动风量", r#"["空调手动风量"]"#)
        );
        assert!(KvDictionary::parse(&self_named).is_err());
        // 画像槽位的别名与词典规范 key 重名
        let cross_section = format!(
            r#"{{"profile_variables":[{}],"dictionary":[{}]}}"#,
            r#"{"key":"姓名","type":"string","key_aliases":["空调手动风量"]}"#,
            entry("空调手动风量", "[]")
        );
        assert!(KvDictionary::parse(&cross_section).is_err());
        // 空白别名
        let blank = format!(
            r#"{{"dictionary":[{}]}}"#,
            entry("空调手动风量", r#"["  "]"#)
        );
        assert!(KvDictionary::parse(&blank).is_err());
    }
}
