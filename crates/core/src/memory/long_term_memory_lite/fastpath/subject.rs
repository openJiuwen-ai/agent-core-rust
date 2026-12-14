//! 主语识别——规则 fastpath 的具名主体左扫算法。
//!
//! 词典 schema 本身无 subject 概念，主语从话术结构判定。判定顺序
//! （详见 [`subject_for`]）：
//!
//! 1. **标记左扫**：最早的、不嵌在锚点区间内的偏好标记（喜欢/喜好/
//!    习惯/…），从标记向左扫到最近子句分隔符取片段，剥服务动词前缀
//!    （请/帮我/记住…）与锚点后缀（「小明氛围灯喜欢…」→ 小明）后：
//!    - 片段为空、第一人称或以「我」收尾（前邻非功能词）→ 「我」；
//!    - 1..=8 字、无功能词、与锚点无包含关系 → 具名主语；
//!    - 片段是设备域词（与锚点有包含关系） → 「我」（非主体信号）；
//!    - 其余 → `None`：可能含未能解析的具名主体，跳过该条不降级为「我」
//!      （防止把他人的偏好误记为说话人的偏好）；
//! 2. **领属式**（无标记或标记全部嵌在锚点内时）：本条目锚点前紧邻
//!    「{片段}的」且片段为具名段 → 该片段
//!    （「我老婆的座椅加热习惯是3档」→ 我老婆）；
//! 3. 无信号 → 「我」（既有 K-V 语义：用户自身偏好）。
//!
//! 画像槽位（「我叫小明」）不经本模块：subject 恒为「我」，槽位值即宾语。

use super::dictionary::{KvDictionary, KvEntry};

/// 偏好标记词：标记左侧最近的子句片段视为主语候选。
const PREFERENCE_MARKERS: [&str; 10] = [
    "喜欢", "喜好", "偏爱", "偏好", "钟意", "中意", "习惯", "爱", "要", "想要",
];

/// 子句分隔符：主语候选的左边界。
const CLAUSE_SEPARATORS: [char; 10] = ['，', '。', '：', ':', '；', '！', '？', '、', ',', '\n'];

/// 服务动词前缀：从主语候选开头剥离（「帮我记住我老婆…」→ 我老婆）。
const SERVICE_PREFIXES: [&str; 8] = [
    "请",
    "帮我",
    "麻烦你",
    "麻烦",
    "记住",
    "记得",
    "顺便",
    "让我",
];

/// 第一人称集合：整段等于其中之一时主语为「我」（复数含说话人，归我）。
const FIRST_PERSON: [&str; 5] = ["我", "我们", "咱们", "本人", "我自己"];

/// 功能词：候选片段含任一即视为子句碎片而非主语；也是「…我」收尾判定
/// 中复合主语的信号（「老婆和我」的前邻「和」）。
const FUNCTION_WORDS: [char; 13] = [
    '的', '是', '了', '也', '都', '就', '还', '很', '最', '太', '不', '和', '跟',
];

/// 主语候选的最大长度（Unicode 字符数）。
const SUBJECT_MAX_CHARS: usize = 8;

/// 计算一条命中条目在本轮话术中的主语。
///
/// 返回 `None` 表示归属不明：该条记录跳过（不落库），不降级为「我」。
pub(super) fn subject_for(
    text: &str,
    entry: &KvEntry,
    dictionary: &KvDictionary,
) -> Option<String> {
    let anchors = all_anchors(dictionary);
    if let Some(subject) = marker_subject(text, &anchors) {
        return match subject {
            MarkerSubject::Me => Some("我".to_string()),
            MarkerSubject::Named(name) => Some(name),
            MarkerSubject::Domain => Some("我".to_string()),
            MarkerSubject::Unattributable => None,
        };
    }
    if let Some(subject) = possessive_subject(text, entry, &anchors) {
        return Some(subject);
    }
    // 无信号：默认说话人自身（既有 K-V 语义）。
    Some("我".to_string())
}

/// 标记左扫的判定结果。
enum MarkerSubject {
    /// 第一人称或空片段。
    Me,
    /// 具名主语。
    Named(String),
    /// 设备域词片段（非主体信号，回归「我」）。
    Domain,
    /// 归属不明（跳过）。
    Unattributable,
}

/// 标记左扫判定。
fn marker_subject(text: &str, anchors: &[&str]) -> Option<MarkerSubject> {
    // 最早的、不嵌在锚点区间内的偏好标记。
    let mut marker_start: Option<usize> = None;
    for marker in PREFERENCE_MARKERS {
        let mut search_from = 0;
        while let Some(position) = text[search_from..].find(marker) {
            let start = search_from + position;
            let end = start + marker.len();
            if !overlaps_anchor(text, start, end, anchors) {
                if marker_start.map_or(true, |current| start < current) {
                    marker_start = Some(start);
                }
                break;
            }
            search_from = end;
        }
    }
    let marker_start = marker_start?;
    // 从标记向左扫到最近的子句分隔符。
    let run_start = text[..marker_start]
        .char_indices()
        .rev()
        .find(|(_, c)| CLAUSE_SEPARATORS.contains(c))
        .map_or(0, |(position, c)| position + c.len_utf8());
    let run = strip_service_prefixes(&text[run_start..marker_start]);
    let run = strip_anchor_suffixes(run, anchors);
    let run = run.strip_suffix('的').unwrap_or(run);
    let run = run.trim();
    if run.is_empty() || first_person_like(run) {
        return Some(MarkerSubject::Me);
    }
    if name_like(run, anchors) {
        return Some(MarkerSubject::Named(run.to_string()));
    }
    // 与锚点有包含关系的片段是设备域词（「空调」「氛围灯」），非主体信号。
    if anchors
        .iter()
        .any(|anchor| run.contains(anchor) || anchor.contains(run))
    {
        return Some(MarkerSubject::Domain);
    }
    Some(MarkerSubject::Unattributable)
}

/// 领属式判定：本条目锚点在文中的首次出现若紧邻「{片段}的」，取片段。
fn possessive_subject(text: &str, entry: &KvEntry, anchors: &[&str]) -> Option<String> {
    // 本条目的锚点（key + 触发词 + 别名键），取最早出现者。
    let mut own: Vec<&str> = vec![entry.key.as_str()];
    own.extend(entry.triggers.iter().map(String::as_str));
    own.extend(entry.aliases.iter().map(|(alias, _)| alias.as_str()));
    let anchor_start = own.iter().filter_map(|anchor| text.find(anchor)).min()?;
    let run = text[..anchor_start].strip_suffix('的')?;
    let run = strip_service_prefixes(run).trim();
    if run.is_empty() || first_person_like(run) {
        return Some("我".to_string());
    }
    name_like(run, anchors).then(|| run.to_string())
}

/// 全词典锚点（key + 触发词 + 别名键 + 画像槽位 key），供包含/嵌套判定。
fn all_anchors(dictionary: &KvDictionary) -> Vec<&str> {
    let mut anchors = Vec::new();
    for entry in dictionary
        .dictionary()
        .iter()
        .chain(dictionary.profile_variables())
    {
        anchors.push(entry.key.as_str());
        anchors.extend(entry.triggers.iter().map(String::as_str));
        anchors.extend(entry.aliases.iter().map(|(alias, _)| alias.as_str()));
    }
    anchors
}

/// `[start, end)` 区间是否与任一锚点出现区间重叠。
fn overlaps_anchor(text: &str, start: usize, end: usize, anchors: &[&str]) -> bool {
    anchors.iter().any(|anchor| {
        let mut search_from = 0;
        while let Some(position) = text[search_from..].find(anchor) {
            let anchor_start = search_from + position;
            let anchor_end = anchor_start + anchor.len();
            if start < anchor_end && anchor_start < end {
                return true;
            }
            search_from = anchor_end;
        }
        false
    })
}

/// 重复剥离片段开头的服务动词前缀。
fn strip_service_prefixes(mut run: &str) -> &str {
    loop {
        let Some(prefix) = SERVICE_PREFIXES
            .iter()
            .find(|prefix| run.starts_with(*prefix))
        else {
            return run;
        };
        run = &run[prefix.len()..];
    }
}

/// 重复剥离片段结尾的锚点后缀（最长优先，「小明氛围灯」→ 小明）。
fn strip_anchor_suffixes<'a>(mut run: &'a str, anchors: &[&str]) -> &'a str {
    loop {
        let Some(suffix) = anchors
            .iter()
            .filter(|anchor| !anchor.is_empty() && run.ends_with(*anchor))
            .max_by_key(|anchor| anchor.chars().count())
        else {
            return run;
        };
        run = &run[..run.len() - suffix.len()];
    }
}

/// 片段是否表达第一人称（说话人自身）：
/// - 整段属 [`FIRST_PERSON`] 集合；或
/// - 以「我」收尾且前邻不是功能词（「蓝色的氛围灯我」归我，
///   「老婆和我」的「和」是复合主语信号，不归我）。
fn first_person_like(run: &str) -> bool {
    if FIRST_PERSON.contains(&run) {
        return true;
    }
    match run.strip_suffix('我') {
        Some(rest) if !rest.is_empty() => !rest
            .chars()
            .next_back()
            .is_some_and(|c| FUNCTION_WORDS.contains(&c)),
        Some(_) => true,
        None => false,
    }
}

/// 片段是否为具名主语：1..=8 字、无功能词、与锚点互不包含。
fn name_like(run: &str, anchors: &[&str]) -> bool {
    let count = run.chars().count();
    if count == 0 || count > SUBJECT_MAX_CHARS {
        return false;
    }
    if run.chars().any(|c| FUNCTION_WORDS.contains(&c)) {
        return false;
    }
    !anchors
        .iter()
        .any(|anchor| run.contains(anchor) || anchor.contains(run))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> KvDictionary {
        KvDictionary::parse(
            r#"{"profile_variables":[{"key":"姓名","type":"string"}],
                "dictionary":[
                    {"key":"氛围灯颜色","type":"enum","values":["红","蓝","冰蓝"],
                     "triggers":["氛围灯颜色","红色","蓝色"],"aliases":{"暖光":"红"}},
                    {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},
                     "triggers":["氛围灯亮度","氛围灯","亮度"]},
                    {"key":"主驾座椅加热","type":"level","range":{"min":0,"max":3},
                     "triggers":["座椅加热","加热习惯"],"aliases":{"标准":"2","高":"3"}},
                    {"key":"空调主驾温度","type":"number","unit":"℃",
                     "range":{"min":16,"max":30},"triggers":["空调温度","空调习惯"]}
                ]}"#,
        )
        .expect("parse dictionary")
    }

    fn subject(text: &str, key: &str) -> Option<String> {
        let dict = dictionary();
        let entry = dict.by_key(key).expect("entry");
        subject_for(text, entry, &dict)
    }

    #[test]
    fn first_person_default_and_marker() {
        // 无标记/无领属信号 → 我（既有 K-V 语义）
        assert_eq!(
            subject("氛围灯颜色喜欢红色", "氛围灯颜色"),
            Some("我".into())
        );
        // 标记左扫：分隔符后片段「我」
        assert_eq!(
            subject("请记住：我喜欢的氛围灯是红色", "氛围灯颜色"),
            Some("我".into())
        );
        // 后置句式：片段以「我」收尾（前邻「灯」非功能词）
        assert_eq!(
            subject("蓝色的氛围灯我喜欢", "氛围灯颜色"),
            Some("我".into())
        );
        // 锚点后缀剥离后为空片段
        assert_eq!(subject("氛围灯我喜欢红色", "氛围灯颜色"), Some("我".into()));
    }

    #[test]
    fn named_subjects_from_marker_left_scan() {
        // 用户场景：家属偏好不误归说话人
        assert_eq!(
            subject("请记住，我老婆喜好座椅加热3档", "主驾座椅加热"),
            Some("我老婆".into())
        );
        // 服务动词前缀剥离（无分隔符）
        assert_eq!(
            subject("帮我记住我老婆喜好座椅加热3档", "主驾座椅加热"),
            Some("我老婆".into())
        );
        // 具名人名
        assert_eq!(
            subject("小明喜欢红色氛围灯", "氛围灯颜色"),
            Some("小明".into())
        );
        // 锚点后缀剥离：「小明氛围灯喜欢红色」（氛围灯为亮度条目触发词）
        assert_eq!(
            subject("小明氛围灯喜欢红色", "氛围灯颜色"),
            Some("小明".into())
        );
        // 尾随「的」剥离
        assert_eq!(
            subject("请记住，老婆的爱车氛围灯用红色", "氛围灯颜色"),
            Some("老婆".into())
        );
    }

    #[test]
    fn possessive_subjects() {
        // 领属式：「{片段}的{锚点}」（标记「习惯」嵌在触发词内，由领属式接住）
        assert_eq!(
            subject("我老婆的座椅加热习惯是3档", "主驾座椅加热"),
            Some("我老婆".into())
        );
        // 领属式 + 第一人称
        assert_eq!(
            subject("我的座椅加热习惯是2档", "主驾座椅加热"),
            Some("我".into())
        );
        // 标记优先于领属式：「喜欢」给出更紧的左边界
        assert_eq!(
            subject("我老婆喜欢的蓝色氛围灯", "氛围灯颜色"),
            Some("我老婆".into())
        );
        // 无标记时领属式兜底
        assert_eq!(
            subject("我老婆的蓝色氛围灯", "氛围灯颜色"),
            Some("我老婆".into())
        );
    }

    #[test]
    fn embedded_markers_and_domain_fragments() {
        // 「习惯」嵌在触发词「加热习惯」内 → 不算标记 → 默认我（零回归）
        assert_eq!(
            subject("座椅加热习惯2档", "主驾座椅加热"),
            Some("我".into())
        );
        assert_eq!(
            subject("空调习惯二十四度半", "空调主驾温度"),
            Some("我".into())
        );
        // 域词片段（空调 ⊂ 空调温度）→ 我，非主体信号
        assert_eq!(
            subject("请记住空调要24度", "空调主驾温度"),
            Some("我".into())
        );
    }

    #[test]
    fn unattributable_subjects_are_skipped_not_degraded() {
        // 功能词片段（可能含未解析主体）→ 跳过，不降级为「我」
        assert_eq!(subject("我们都要座椅加热2档", "主驾座椅加热"), None);
        assert_eq!(
            subject("坐在后排的小朋友习惯座椅加热2档", "主驾座椅加热"),
            None
        );
        // 嵌套领属：含功能词不下结论（标记路径同样被功能词拦截）
        assert_eq!(subject("小明的老婆喜欢座椅加热3档", "主驾座椅加热"), None);
        // 复合主语「老婆和我」：前邻「和」是功能词 → 不归我
        assert_eq!(subject("老婆和我喜欢座椅加热2档", "主驾座椅加热"), None);
    }
}
