//! K-V 召回融合改写器——命令型 query + 变量库召回 → 定语插入改写，
//! 不调任何模型。移植自 BBP demo 的 `QueryFuser`（PR !363 任务 B）。
//!
//! 核心案例：query「打开氛围灯」+ 召回「氛围灯颜色=红」→「打开红色的
//! 氛围灯」。三条铁律：
//!
//! 1. **仅命令型触发融合**：偏好陈述（含 喜欢/习惯/平时/记住…）、问句、
//!    闲聊（无命令动词）一律原样返回，防止把记忆写入轮也改写掉；
//! 2. **冲突时 query 优先**：query 已显式指定的 key（规则抽取能抽到值，
//!    如「打开蓝色的氛围灯」）不被召回值覆盖——召回只能补缺，不能顶嘴；
//! 3. **召回脏值防线**：枚举外/越界/不可解析的召回值不进改写（与写入侧
//!    值域校验互为镜像防线）。
//!
//! 锚点表/修饰符表/偏好信号词/命令动词为内置 L0 默认值，可通过词典
//! JSON 顶层 `fusion` 段整表覆盖。

use std::collections::HashSet;

use super::dictionary::{FusionTables, KvDictionary, KvEntry};
use super::rule_extractor::KvRuleExtractor;

/// 内置融合白名单：锚点词 → 有序可融合 key 列表。
/// 列表序即定语串接顺序（如 颜色→模式→亮度）。
const DEFAULT_ANCHORS: [(&str, &[&str]); 10] = [
    ("氛围灯", &["氛围灯颜色", "氛围灯模式", "氛围灯亮度"]),
    ("空调", &["空调主驾温度", "空调手动风量"]),
    ("座椅加热", &["主驾座椅加热"]),
    ("座椅通风", &["主驾座椅通风"]),
    (
        "座椅按摩",
        &["座椅按摩模式", "座椅按摩时长", "座椅按摩强度"],
    ),
    ("天窗", &["天窗常用开度"]),
    ("车窗", &["行车车窗开度"]),
    ("窗户", &["行车车窗开度"]),
    ("香氛", &["香氛浓度偏好", "香氛类型偏好"]),
    ("大灯", &["大灯常用模式"]),
];

/// 内置渲染模板：key → 值后缀（红+色=红色、30+%亮度=30%亮度）。
const DEFAULT_MODIFIERS: [(&str, &str); 15] = [
    ("氛围灯颜色", "色"),
    ("氛围灯模式", "模式"),
    ("氛围灯亮度", "%亮度"),
    ("空调主驾温度", "度"),
    ("空调手动风量", "档风量"),
    ("主驾座椅加热", "档"),
    ("主驾座椅通风", "档"),
    ("座椅按摩模式", "模式"),
    ("座椅按摩时长", "分钟"),
    ("座椅按摩强度", "力度"),
    ("天窗常用开度", "%开度"),
    ("行车车窗开度", "%开度"),
    ("香氛浓度偏好", "浓度"),
    ("香氛类型偏好", ""),
    ("大灯常用模式", "模式"),
];

/// 内置偏好信号词：含任一即视为偏好/记忆表述而非设备命令。
const DEFAULT_PREFERENCE_MARKERS: [&str; 9] = [
    "喜欢", "习惯", "平时", "偏好", "记住", "以后", "通常", "一般", "常用",
];

/// 内置命令动词：命令型 query 必须至少包含其一（锚点命中是前提，
/// 动词表可以宽）。
const DEFAULT_COMMAND_VERBS: [&str; 23] = [
    "打开", "开启", "关闭", "关掉", "开", "关", "把", "帮", "请", "调", "切换", "启动", "停止",
    "熄灭", "播放", "放", "去", "设置", "摇", "升", "降", "弄", "来",
];

/// 对命令型 query 执行召回融合改写；非命令、无召回或全部被防线拦截时
/// 原样返回。
///
/// - `query`：本轮用户原话
/// - `recalled`：变量库召回（key=词典 key，value=库中现值）
/// - `dictionary`：K-V 词典（冲突抽取与值域校验用，可带 `fusion` 覆盖段）
pub fn fuse(query: &str, recalled: &[(String, String)], dictionary: &KvDictionary) -> String {
    if query.trim().is_empty() {
        return String::new();
    }
    if recalled.is_empty() {
        return query.to_string();
    }
    if !is_command(query, dictionary) {
        return query.to_string();
    }
    // 铁律②的判定基础：query 自己已显式指定的 key=value
    //（含「把氛围灯调到50%」里的亮度=50）
    let explicit = KvRuleExtractor::extract(query, dictionary);
    let explicit_keys: HashSet<String> = extracted_keys(&explicit);

    let anchors = effective_anchors(dictionary);
    let spans = anchor_spans(query, &anchors);
    let mut rewritten = String::new();
    let mut used_keys: HashSet<String> = HashSet::new();
    let mut cursor = 0usize;
    let mut changed = false;
    for span in &spans {
        let anchor_text = &query[span.0..span.1];
        let modifiers = modifiers(
            anchor_text,
            recalled,
            dictionary,
            &explicit_keys,
            &mut used_keys,
            &anchors,
        );
        if modifiers.is_empty() {
            continue;
        }
        // 锚点前紧邻「的」（如「打开蓝色的氛围灯」）被融合定语吸收为
        // 连接词，避免「…的…的」叠字
        let absorbs_de = span.0 > 0 && query[..span.0].chars().next_back() == Some('的');
        let insert_at = if absorbs_de {
            // 回退一个「的」字符的字节起点
            let de_len = '的'.len_utf8();
            span.0 - de_len
        } else {
            span.0
        };
        rewritten.push_str(&query[cursor..insert_at]);
        rewritten.push_str(&modifiers);
        rewritten.push('的');
        cursor = span.0;
        changed = true;
    }
    if !changed {
        return query.to_string();
    }
    rewritten.push_str(&query[cursor..]);
    rewritten
}

/// 命令型判定：命中融合锚点 && 非问句 && 非偏好表述 && 含命令动词。
/// 锚点前置把「跟我聊聊氛围灯」「现在去充电」这类无设备锚点的话术先挡掉。
pub fn is_command(query: &str, dictionary: &KvDictionary) -> bool {
    if query.trim().is_empty() {
        return false;
    }
    if query.contains('？') || query.contains('?') {
        return false;
    }
    for marker in effective_preference_markers(dictionary) {
        if query.contains(marker) {
            return false;
        }
    }
    if anchor_spans(query, &effective_anchors(dictionary)).is_empty() {
        return false;
    }
    effective_command_verbs(dictionary)
        .iter()
        .any(|verb| query.contains(verb))
}

// ————— 融合内部 —————

/// 生效锚点表：词典 `fusion` 段覆盖（整表），否则内置默认。
fn effective_anchors(dictionary: &KvDictionary) -> Vec<(String, Vec<String>)> {
    match dictionary.fusion() {
        Some(FusionTables { anchors, .. }) if !anchors.is_empty() => anchors.clone(),
        _ => DEFAULT_ANCHORS
            .iter()
            .map(|(anchor, keys)| {
                (
                    (*anchor).to_string(),
                    keys.iter().map(|key| (*key).to_string()).collect(),
                )
            })
            .collect(),
    }
}

/// 生效修饰符表：词典 `fusion` 段覆盖（整表），否则内置默认。
fn effective_modifiers(dictionary: &KvDictionary) -> Vec<(&str, &str)> {
    match dictionary.fusion() {
        Some(FusionTables { modifiers, .. }) if !modifiers.is_empty() => modifiers
            .iter()
            .map(|(key, suffix)| (key.as_str(), suffix.as_str()))
            .collect(),
        _ => DEFAULT_MODIFIERS.to_vec(),
    }
}

fn effective_preference_markers(dictionary: &KvDictionary) -> Vec<&str> {
    match dictionary.fusion() {
        Some(FusionTables {
            preference_markers, ..
        }) if !preference_markers.is_empty() => {
            preference_markers.iter().map(String::as_str).collect()
        }
        _ => DEFAULT_PREFERENCE_MARKERS.to_vec(),
    }
}

fn effective_command_verbs(dictionary: &KvDictionary) -> Vec<&str> {
    match dictionary.fusion() {
        Some(FusionTables { command_verbs, .. }) if !command_verbs.is_empty() => {
            command_verbs.iter().map(String::as_str).collect()
        }
        _ => DEFAULT_COMMAND_VERBS.to_vec(),
    }
}

/// 计算某锚点的定语串：召回中无冲突且值合法的 key 按锚点表顺序渲染
/// 串接；空串表示无产出。`used_keys` 记录已融合 key（跨锚点同 key
/// 如 车窗/窗户 只融合一次）。
fn modifiers(
    anchor: &str,
    recalled: &[(String, String)],
    dictionary: &KvDictionary,
    explicit_keys: &HashSet<String>,
    used_keys: &mut HashSet<String>,
    anchors: &[(String, Vec<String>)],
) -> String {
    let anchor_keys = anchors
        .iter()
        .find(|(name, _)| name == anchor)
        .map(|(_, keys)| keys.clone())
        .unwrap_or_default();
    let mut mods = String::new();
    for key in &anchor_keys {
        if used_keys.contains(key) {
            continue;
        }
        let Some((_, value)) = recalled.iter().find(|(name, _)| name == key) else {
            continue;
        };
        if explicit_keys.contains(key) {
            continue;
        }
        let Some(rendered) = render_value(key, value.trim(), dictionary) else {
            continue;
        };
        mods.push_str(&rendered);
        used_keys.insert(key.clone());
    }
    mods
}

fn extracted_keys(extracted: &[(String, String)]) -> HashSet<String> {
    extracted.iter().map(|(key, _)| key.clone()).collect()
}

/// 渲染单 key 的自然短语（值+后缀）；key 不在渲染白名单、词典缺条目或
/// 值非法返回 `None`。句子化（`sentence.rs`）复用本函数——同一份词典
/// 语义，不做第二套渲染表。
pub(crate) fn render_value(key: &str, value: &str, dictionary: &KvDictionary) -> Option<String> {
    let modifiers = effective_modifiers(dictionary);
    let suffix = modifiers
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, suffix)| *suffix)?;
    let entry = dictionary.by_key(key)?;
    if !value_legal(entry, value) {
        return None;
    }
    // 数值落库为「数字+单位」，单位由修饰符后缀表达：渲染前去掉落库单位，
    // 避免出现「2档档」「30%%亮度」
    let shown = if entry.is_numeric() {
        entry.strip_unit(value)
    } else {
        value
    };
    Some(format!("{shown}{suffix}"))
}

/// 值域校验（与规则抽取写入侧同款铁律）：enum 须在枚举，数值须在 range
/// 内（可带条目单位，兼容落库前的裸数字存量值）。其他类型不入 L0 融合。
fn value_legal(entry: &KvEntry, value: &str) -> bool {
    match entry.entry_type.as_deref().unwrap_or_default() {
        "enum" => entry.values.iter().any(|candidate| candidate == value),
        "percent" | "level" | "number" => match entry.strip_unit(value).parse::<f64>() {
            Ok(parsed) => {
                (entry.range_min.is_none() || parsed >= entry.range_min.unwrap() as f64)
                    && (entry.range_max.is_none() || parsed <= entry.range_max.unwrap() as f64)
            }
            Err(_) => false,
        },
        _ => false,
    }
}

/// query 中命中的锚点区间 `(start, end)`（字节坐标，按位置升序）；
/// 区间重叠时保留先出现者（如「车窗户」）。
fn anchor_spans(query: &str, anchors: &[(String, Vec<String>)]) -> Vec<(usize, usize)> {
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (anchor, _) in anchors {
        if let Some(position) = query.find(anchor.as_str()) {
            candidates.push((position, position + anchor.len()));
        }
    }
    candidates.sort_by_key(|span| span.0);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut covered = 0usize;
    for span in candidates {
        if span.0 < covered {
            continue;
        }
        spans.push(span);
        covered = span.1;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> KvDictionary {
        KvDictionary::parse(
            r#"{"version":1,"dictionary":[
                {"key":"氛围灯颜色","type":"enum","values":["红","蓝","冰蓝","紫","粉"],
                 "triggers":["氛围灯颜色","红色","蓝色","紫色","白色","粉色"],
                 "aliases":{"暖光":"红"}},
                {"key":"氛围灯模式","type":"enum","values":["呼吸","渐变","音乐律动"],
                 "triggers":["氛围灯模式"]},
                {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},
                 "triggers":["氛围灯亮度","氛围灯","亮度"]},
                {"key":"氛围灯场景联动","type":"enum","values":["休憩"],
                 "triggers":["氛围灯场景联动"]}
            ]}"#,
        )
        .expect("parse dictionary")
    }

    fn recall(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn fuses_color_into_command() {
        let dict = dictionary();
        assert_eq!(
            fuse("打开氛围灯", &recall(&[("氛围灯颜色", "红")]), &dict),
            "打开红色的氛围灯"
        );
        assert_eq!(
            fuse("打开氛围灯", &recall(&[("氛围灯颜色", "冰蓝")]), &dict),
            "打开冰蓝色的氛围灯"
        );
        assert_eq!(
            fuse("把氛围灯打开", &recall(&[("氛围灯颜色", "粉")]), &dict),
            "把粉色的氛围灯打开"
        );
    }

    #[test]
    fn multiple_modifiers_join_in_anchor_order() {
        let dict = dictionary();
        assert_eq!(
            fuse(
                "打开氛围灯",
                &recall(&[("氛围灯颜色", "红"), ("氛围灯亮度", "30")]),
                &dict
            ),
            "打开红色30%亮度的氛围灯"
        );
        assert_eq!(
            fuse(
                "打开氛围灯",
                &recall(&[
                    ("氛围灯颜色", "红"),
                    ("氛围灯模式", "呼吸"),
                    ("氛围灯亮度", "30")
                ]),
                &dict
            ),
            "打开红色呼吸模式30%亮度的氛围灯"
        );
    }

    #[test]
    fn non_command_queries_are_returned_unchanged() {
        let dict = dictionary();
        let recalled = recall(&[("氛围灯颜色", "红")]);
        assert_eq!(
            fuse("我喜欢氛围灯亮度30%", &recalled, &dict),
            "我喜欢氛围灯亮度30%"
        );
        assert_eq!(
            fuse("氛围灯现在什么颜色？", &recalled, &dict),
            "氛围灯现在什么颜色？"
        );
        assert_eq!(
            fuse("记住氛围灯平时用红色", &recalled, &dict),
            "记住氛围灯平时用红色"
        );
        assert_eq!(fuse("跟我聊聊氛围灯", &recalled, &dict), "跟我聊聊氛围灯");
    }

    #[test]
    fn query_first_on_conflict() {
        let dict = dictionary();
        assert_eq!(
            fuse("打开蓝色的氛围灯", &recall(&[("氛围灯颜色", "红")]), &dict),
            "打开蓝色的氛围灯"
        );
        // 半冲突：亮度被 query 指定跳过，颜色无冲突正常融合
        assert_eq!(
            fuse("把氛围灯调到50%", &recall(&[("氛围灯颜色", "红")]), &dict),
            "把红色的氛围灯调到50%"
        );
        assert_eq!(
            fuse("把氛围灯调到50%", &recall(&[("氛围灯亮度", "30")]), &dict),
            "把氛围灯调到50%"
        );
    }

    #[test]
    fn dirty_recall_values_are_blocked() {
        let dict = dictionary();
        // 枚举外脏值
        assert_eq!(
            fuse("打开氛围灯", &recall(&[("氛围灯颜色", "粉紫")]), &dict),
            "打开氛围灯"
        );
        // 越界脏值
        assert_eq!(
            fuse("打开氛围灯", &recall(&[("氛围灯亮度", "150")]), &dict),
            "打开氛围灯"
        );
    }

    #[test]
    fn cross_domain_recall_does_not_leak() {
        let dict = dictionary();
        assert_eq!(
            fuse("打开氛围灯", &recall(&[("空调主驾温度", "24")]), &dict),
            "打开氛围灯"
        );
    }

    #[test]
    fn values_stored_with_units_render_without_doubling() {
        let dict = KvDictionary::parse(
            r#"{"dictionary":[
                {"key":"主驾座椅加热","type":"level","range":{"min":0,"max":3},"unit":"档",
                 "triggers":["座椅加热"]},
                {"key":"天窗常用开度","type":"percent","range":{"min":0,"max":100},"unit":"%",
                 "triggers":["天窗"]},
                {"key":"空调主驾温度","type":"number","unit":"℃","range":{"min":16,"max":30},
                 "triggers":["空调温度"]}
            ]}"#,
        )
        .expect("parse dictionary");
        // 落库值是「数字+单位」：渲染时去掉单位再拼修饰符，不重复拼单位
        assert_eq!(
            fuse("打开座椅加热", &recall(&[("主驾座椅加热", "2档")]), &dict),
            "打开2档的座椅加热"
        );
        assert_eq!(
            fuse("打开天窗", &recall(&[("天窗常用开度", "33%")]), &dict),
            "打开33%开度的天窗"
        );
        assert_eq!(
            fuse("打开空调", &recall(&[("空调主驾温度", "24℃")]), &dict),
            "打开24度的空调"
        );
        // 宿主表中的存量裸数字仍可渲染
        assert_eq!(
            fuse("打开座椅加热", &recall(&[("主驾座椅加热", "2")]), &dict),
            "打开2档的座椅加热"
        );
        // 去掉单位后仍做值域校验：带单位的越界值是脏值
        assert_eq!(
            fuse("打开座椅加热", &recall(&[("主驾座椅加热", "9档")]), &dict),
            "打开座椅加热"
        );
    }

    #[test]
    fn no_recall_returns_unchanged() {
        let dict = dictionary();
        assert_eq!(fuse("打开氛围灯", &[], &dict), "打开氛围灯");
        assert_eq!(fuse("", &recall(&[("氛围灯颜色", "红")]), &dict), "");
    }

    #[test]
    fn absorbs_de_before_anchor() {
        let dict = dictionary();
        // 「打开蓝色的氛围灯」：锚点前的「的」被吸收，不产生叠字
        assert_eq!(
            fuse(
                "打开蓝色的氛围灯",
                &recall(&[("氛围灯模式", "呼吸")]),
                &dict
            ),
            "打开蓝色呼吸模式的氛围灯"
        );
    }

    #[test]
    fn fusion_section_overrides_defaults() {
        let dict = KvDictionary::parse(
            r#"{"dictionary":[{"key":"氛围灯颜色","type":"enum","values":["红"],"triggers":["氛围灯颜色"]}],
                "fusion":{"anchors":{"氛围灯":["氛围灯颜色"]},
                          "modifiers":{"氛围灯颜色":"色的"},
                          "command_verbs":["亮"]}}"#,
        )
        .unwrap();
        // 自定义后缀 + 自定义命令动词生效
        assert_eq!(
            fuse("亮氛围灯", &recall(&[("氛围灯颜色", "红")]), &dict),
            "亮红色的的氛围灯"
        );
        // 偏好信号词未覆盖 → 内置默认继续生效
        assert_eq!(
            fuse("喜欢亮氛围灯", &recall(&[("氛围灯颜色", "红")]), &dict),
            "喜欢亮氛围灯"
        );
    }
}
