//! K-V 规则抽取器——话术 → 词典 key=value，不调任何模型。
//!
//! 移植自 BBP demo 的 `KvRuleExtractor`（PR !363），行为逐分支对齐：
//! 命中判定（triggers / aliases 键 / enum 独占值）→ 类型化值抽取
//! （percent / level / number / enum，单位锚定防跨域误抄）→ 值域校验
//! 铁律（越界即弃）。输出保持词典序 + 画像优先，等价 Java 版
//! `LinkedHashMap` 的插入序。
//!
//! 画像槽位（姓名/饮品/食物/居住地）v1 沿用内置模式，后续可数据化进词典。
//! Java 正则的边界 lookahead（`(?=$|[，。…])`）不可用，等价表达为排除类
//! 「`，。,.!！?？` 与空白之外的字符」：两者对健康话术（捕获段不含分隔符）
//! 行为一致，仅「捕获起点即分隔符」的病态输入有差异。
//!
//! v2 起 regex 退役为确定性分派。匹配语义逐模式对齐原正则：
//! leftmost-first 起点扫描 + 非重叠迭代（等价 `captures_iter`）；贪婪字符类
//! + 尾锚点一次判定——各模式的类成员与锚点字符两两互斥，正则回溯中的
//! 「类收缩」不可能救活匹配，简单贪心即与回溯语义等价。等价性由本文件
//! 内联单元测试与主线 `memory::long_term::fastpath` 的三层行为闸钉死；
//! 本文件是 lite 引擎从主线复制的独立演化件（见模块 mod.rs 的出处说明）。

use super::dictionary::{KvDictionary, KvEntry};
use super::subject;
use crate::memory::long_term_memory_lite::records::MemoryRecord;

/// 中文数字字符表（`parse_chinese_number` 用：字符位置即数值）。
const CHINESE_DIGITS: &str = "零一二三四五六七八九";

/// 量词特词表：口语分数/对半 → 固定百分比。
const PERCENT_SPECIAL: [(&str, f64); 4] = [
    ("一半", 50.0),
    ("半成", 5.0),
    ("三分之一", 33.0),
    ("四分之一", 25.0),
];

/// K-V 规则快链路抽取器。无状态，全部逻辑为关联函数。
pub struct KvRuleExtractor;

impl KvRuleExtractor {
    /// 命中的词典条目（仅供测试断言抽取顺序）。
    #[cfg(test)]
    pub fn hit_entries<'a>(text: &str, dictionary: &'a KvDictionary) -> Vec<&'a KvEntry> {
        let mut hits = Vec::new();
        if text.trim().is_empty() {
            return hits;
        }
        for entry in dictionary.dictionary() {
            if hits_entry(entry, text, dictionary) {
                hits.push(entry);
            }
        }
        hits
    }

    /// 对话术执行完整规则抽取：命中条目 → 类型化值抽取 → 值域校验。
    ///
    /// 返回 `(key, value)` 序列，画像槽位在前、词典条目按词典序在后；
    /// 空 = 无命中或值全部被防线拦截（调用方按「无关键信息」处理）。
    /// 本函数保持字节级不变：召回融合（`fuse` 的显式 key 判定）与
    /// 200 条 golden 数据集依赖它；三元组写入路径走 [`Self::extract_triples`]。
    pub fn extract(text: &str, dictionary: &KvDictionary) -> Vec<(String, String)> {
        Self::extract_impl(text, dictionary, false)
            .into_iter()
            .map(|record| (record.relation, record.object))
            .collect()
    }

    /// 对话术执行完整规则抽取并产出结构化三元组：每条记录带主语
    /// （[`subject`] 左扫算法），画像槽位 subject 恒为「我」。
    ///
    /// 与 [`Self::extract`] 的差异：主语归属不明时跳过该条——记录层面
    /// 「不降级为『我』」，防止把他人的偏好误记为说话人的偏好。
    pub fn extract_triples(text: &str, dictionary: &KvDictionary) -> Vec<MemoryRecord> {
        Self::extract_impl(text, dictionary, true)
    }

    /// 抽取内核：`with_subjects=false` 时不做主语识别（subject 恒空，
    /// 不跳过任何条目），`extract` 由此保持既有 K-V 语义。
    fn extract_impl(
        text: &str,
        dictionary: &KvDictionary,
        with_subjects: bool,
    ) -> Vec<MemoryRecord> {
        let mut result: Vec<MemoryRecord> = Vec::new();
        if text.trim().is_empty() {
            return result;
        }
        // 画像槽位优先（「我叫小明」不与车控词典冲突）；主体恒为说话人
        for (key, value) in extract_profiles(text) {
            if !result.iter().any(|record| record.relation == key) {
                result.push(MemoryRecord {
                    subject: "我".to_string(),
                    relation: key,
                    object: value,
                });
            }
        }
        for entry in dictionary.dictionary() {
            if !hits_entry(entry, text, dictionary) {
                continue;
            }
            // 主驾位消歧：文本明确提到副驾/后排时，主驾槽位不抢值
            //（「副驾座椅加热习惯2档」「后排孩子习惯25度」）
            if (entry.key.starts_with("主驾") || entry.key == "空调主驾温度")
                && (text.contains("副驾") || text.contains("后排"))
            {
                continue;
            }
            if let Some(value) = extract_value(entry, text) {
                if result.iter().any(|record| record.relation == entry.key) {
                    continue;
                }
                // 主语识别：归属不明 → 跳过该条（仅三元组路径）
                let subject = if with_subjects {
                    match subject::subject_for(text, entry, dictionary) {
                        Some(subject) => subject,
                        None => {
                            log::info!(
                                "[memory] fast-path rule extraction: subject unattributable for key '{}', record skipped",
                                entry.key
                            );
                            continue;
                        }
                    }
                } else {
                    String::new()
                };
                result.push(MemoryRecord {
                    subject,
                    relation: entry.key.clone(),
                    object: value,
                });
            }
        }
        result
    }
}

// ————— 命中判定 —————

/// 条目命中：triggers / aliases 键 / enum 独占值 任一出现在文本中即命中。
/// enum 值与别名是强信号，percent/level/number 依赖触发词把守域边界。
fn hits_entry(entry: &KvEntry, text: &str, dictionary: &KvDictionary) -> bool {
    for trigger in &entry.triggers {
        if text.contains(trigger.as_str()) {
            return true;
        }
    }
    for (alias, _) in &entry.aliases {
        if text.contains(alias.as_str()) {
            return true;
        }
    }
    if entry.entry_type.as_deref() == Some("enum") {
        // 只有独占值（仅此条目拥有）才做命中信号；多域共有值
        //（自动/标准/开）出现在文本里不代表命中任何条目
        for value in &entry.values {
            if value.chars().count() >= 2
                && text.contains(value.as_str())
                && dictionary.enum_value_ownership(value) == 1
            {
                return true;
            }
        }
    }
    false
}

// ————— 值抽取 —————

/// 按条目类型把一段文本解析为规范值：数值型返回通过值域校验的裸数字串，
/// enum 返回规范枚举值；其余类型或解析不出时返回 `None`。
///
/// 话术抽取与三元组 object 归一共用本函数，保证「哪些写法合法」只有一份规则。
pub(crate) fn extract_value(entry: &KvEntry, text: &str) -> Option<String> {
    match entry.entry_type.as_deref().unwrap_or("string") {
        "percent" => extract_percent(text, entry.range_min, entry.range_max),
        "level" => extract_level(text, entry),
        "number" => extract_number(entry, text),
        "enum" => extract_enum(entry, text),
        _ => None,
    }
}

// ————— 确定性文本扫描器（regex 退役，等价性依据见模块头注释） —————

/// `pos`（须在字符边界上）的下一个字符边界；用于未命中时按字符推进起点。
fn next_char_boundary(text: &str, pos: usize) -> usize {
    (pos + 1..text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len())
}

/// 数字字符判定：regex `\d`（Unicode Nd）的现实子集——ASCII 数字 + 全角
/// 数字 `０-９`（中文输入法产物）。其余 Nd 文字（天城文等）在本产品输入域
/// 不出现；旧实现对它们的「可匹配但 f64 解析必败」本就是退化路径，此处
/// 收窄为不匹配（该类输入两版最终都不产出候选，行为仍一致）。
fn is_digit_char(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

/// `\d+` 的贪婪匹配长度。
fn digits_run(text: &str) -> usize {
    class_run(text, is_digit_char)
}

/// `\d+(?:\.\d+)?` 的匹配长度：整数部分（≥1 位数字，前导无数字则整体不
/// 匹配）；后随 `.` 且 `.` 后有数字时并入小数。
fn decimal_number_run(text: &str) -> usize {
    let int_len = digits_run(text);
    if int_len == 0 {
        return 0;
    }
    if let Some(rest) = text[int_len..].strip_prefix('.') {
        let frac_len = digits_run(rest);
        if frac_len > 0 {
            return int_len + 1 + frac_len;
        }
    }
    int_len
}

/// `\s*` 的匹配长度（regex 的 `\s` 是 Unicode 语义，含全角空格等）。
fn whitespace_run(text: &str) -> usize {
    class_run(text, char::is_whitespace)
}

/// 中文数字类谓词。三个类互不相同，须逐模式对号：百分之类含「两」，
/// 成数类无「零」「百」，温度类无「两」。
fn is_cn_digit_percent(c: char) -> bool {
    matches!(
        c,
        '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '百' | '两'
    ) || is_digit_char(c)
}

fn is_cn_digit_tenth(c: char) -> bool {
    matches!(
        c,
        '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '两'
    ) || is_digit_char(c)
}

fn is_cn_digit_temp(c: char) -> bool {
    matches!(
        c,
        '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '百'
    ) || is_digit_char(c)
}

/// 字符类贪婪匹配长度（等价 `[class]+`）。
fn class_run(text: &str, pred: impl Fn(char) -> bool) -> usize {
    text.char_indices()
        .find(|(_, c)| !pred(*c))
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

/// leftmost-first、非重叠地产出全部匹配（等价 `Regex::captures_iter`）：
/// `try_at` 命中返回（整段匹配长度, 捕获值）；未命中则起点前进一个字符。
/// 契约：`try_at` 返回的长度必须落在字符边界上（各实现的匹配长度均由
/// 边界安全量累加，不变式由此维持）。逐起点重扫的复杂度为 O(n·m)，
/// 适用前提是本模块的短话术输入。
fn scan_all<T>(text: &str, mut try_at: impl FnMut(&str) -> Option<(usize, T)>) -> Vec<T> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < text.len() {
        match try_at(&text[pos..]) {
            Some((len, capture)) => {
                out.push(capture);
                pos += len;
            }
            None => pos = next_char_boundary(text, pos),
        }
    }
    out
}

/// `(\d+(?:\.\d+)?)\s*[%％]` → 捕获数字串。
fn scan_arabic_percents(text: &str) -> Vec<String> {
    scan_all(text, |s| {
        let num_len = decimal_number_run(s);
        if num_len == 0 {
            return None;
        }
        let ws = whitespace_run(&s[num_len..]);
        let tail = &s[num_len + ws..];
        let pct = tail.chars().next()?;
        (pct == '%' || pct == '％')
            .then(|| (num_len + ws + pct.len_utf8(), s[..num_len].to_string()))
    })
}

/// `百分之([零一二三四五六七八九十百两\d]+)` → 捕获数字串。
fn scan_chinese_percents(text: &str) -> Vec<String> {
    scan_all(text, |s| {
        let rest = s.strip_prefix("百分之")?;
        let run = class_run(rest, is_cn_digit_percent);
        (run > 0).then(|| ("百分之".len() + run, rest[..run].to_string()))
    })
}

/// `([一二三四五六七八九十两\d]+)成` → 捕获数字串。
fn scan_chinese_tenths(text: &str) -> Vec<String> {
    scan_all(text, |s| {
        let run = class_run(s, is_cn_digit_tenth);
        let anchor = '成';
        (run > 0 && s[run..].starts_with(anchor))
            .then(|| (run + anchor.len_utf8(), s[..run].to_string()))
    })
}

/// `(\d+(?:\.\d+)?)` 裸数字兜底 → 捕获数字串。
fn scan_bare_numbers(text: &str) -> Vec<String> {
    scan_all(text, |s| {
        let run = decimal_number_run(s);
        (run > 0).then(|| (run, s[..run].to_string()))
    })
}

/// `(\d+)\s*{anchor}` 家族（档/号/秒共用形状）→ 捕获数字串。
fn scan_digits_anchor(text: &str, anchor: char) -> Vec<String> {
    scan_all(text, |s| {
        let run = digits_run(s);
        if run == 0 {
            return None;
        }
        let ws = whitespace_run(&s[run..]);
        s[run + ws..]
            .starts_with(anchor)
            .then(|| (run + ws + anchor.len_utf8(), s[..run].to_string()))
    })
}

/// `([零一二三四五六七八九十两])\s*档` → 捕获单字符。
fn scan_chinese_levels(text: &str) -> Vec<String> {
    scan_all(text, |s| {
        let c = s.chars().next()?;
        if !matches!(
            c,
            '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '两'
        ) {
            return None;
        }
        let ws = whitespace_run(&s[c.len_utf8()..]);
        let anchor = '档';
        s[c.len_utf8() + ws..]
            .starts_with(anchor)
            .then(|| (c.len_utf8() + ws + anchor.len_utf8(), c.to_string()))
    })
}

/// `([零一二三四五六七八九十百\d]+)\s*度\s*半` → (捕获串, 整段匹配文本)。
/// 整段匹配文本回传给 `is_range_expression`（对齐 Java 版「匹配串首次出现」语义）。
fn scan_half_degrees(text: &str) -> Vec<(String, String)> {
    scan_all(text, |s| {
        let run = class_run(s, is_cn_digit_temp);
        if run == 0 {
            return None;
        }
        let ws1 = whitespace_run(&s[run..]);
        let after_deg = s[run + ws1..].strip_prefix('度')?;
        let ws2 = whitespace_run(after_deg);
        let half = '半';
        after_deg[ws2..].starts_with(half).then(|| {
            let len = run + ws1 + '度'.len_utf8() + ws2 + half.len_utf8();
            (len, (s[..run].to_string(), s[..len].to_string()))
        })
    })
}

/// `([零一二三四五六七八九十百\d]+)(?:点|\.)?(半)?\s*度` →
/// (捕获串, 是否「半」, 整段匹配文本)。
fn scan_degrees(text: &str) -> Vec<(String, bool, String)> {
    scan_all(text, |s| {
        let run = class_run(s, is_cn_digit_temp);
        if run == 0 {
            return None;
        }
        let mut len = run;
        let mut rest = &s[run..];
        // (?:点|\.)?：两候选互斥，按存在性直接判定。
        if rest.starts_with('点') {
            len += '点'.len_utf8();
            rest = &rest['点'.len_utf8()..];
        } else if let Some(after_dot) = rest.strip_prefix('.') {
            len += 1;
            rest = after_dot;
        }
        let half = rest.starts_with('半');
        if half {
            len += '半'.len_utf8();
            rest = &rest['半'.len_utf8()..];
        }
        let ws = whitespace_run(rest);
        let deg = '度';
        rest[ws..].starts_with(deg).then(|| {
            len += ws + deg.len_utf8();
            (len, (s[..run].to_string(), half, s[..len].to_string()))
        })
    })
}

/// `(\d+(?:\.\d+)?)\s*{unit}`（unit 为运行时词典单位，字面匹配与原
/// `regex::escape` 构造后语义一致）→ 捕获数字串。
fn scan_number_units(text: &str, unit: &str) -> Vec<String> {
    scan_all(text, |s| {
        let run = decimal_number_run(s);
        if run == 0 {
            return None;
        }
        let ws = whitespace_run(&s[run..]);
        let rest = &s[run + ws..];
        rest.starts_with(unit)
            .then(|| (run + ws + unit.len(), s[..run].to_string()))
    })
}

/// `(\d{1,2})点(半)?` → (小时数字串, 是否「半」）。贪婪取 2 个数字**字符**
///（不足 2 个即取到 run 末端，恰覆盖 1 位情形）；「点」不在数字类内，
/// 类收缩救不活匹配（互斥论证，见模块头），无需显式回退。数字可为多
/// 字节的全角字符，切点须按字符边界取，不可按字节硬切。
fn scan_clock_times(text: &str) -> Vec<(String, bool)> {
    scan_all(text, |s| {
        let run = digits_run(s);
        if run == 0 {
            return None;
        }
        // `take` = 消耗前 2 个数字字符的字节量（不足 2 个时为 run 末端）。
        let take = s[..run].char_indices().nth(2).map_or(run, |(i, _)| i);
        if let Some(after_digits) = s[take..].strip_prefix('点') {
            let has_half = after_digits.starts_with('半');
            let len = take + '点'.len_utf8() + if has_half { '半'.len_utf8() } else { 0 };
            return Some((len, (s[..take].to_string(), has_half)));
        }
        None
    })
}

fn extract_percent(text: &str, min: Option<i64>, max: Option<i64>) -> Option<String> {
    for (word, value) in PERCENT_SPECIAL {
        if text.contains(word) {
            if let Some(accepted) = accept_range(value, min, max) {
                return Some(accepted);
            }
        }
    }
    let mut candidates = percent_candidates(text);
    if candidates.is_empty() {
        // 单个不可解析候选即短路整个函数：对齐旧实现的 `.ok()?` 语义
        //（全角等无法 parse 的裸数字会杀死后续有效候选），原样保留。
        for number in scan_bare_numbers(text) {
            candidates.push(number.parse::<f64>().ok()?);
        }
    }
    for candidate in candidates {
        if let Some(accepted) = accept_range(candidate, min, max) {
            return Some(accepted);
        }
    }
    None
}

/// 依优先级产出全部候选数值（% → 百分之 → N成），供值域筛选。
fn percent_candidates(text: &str) -> Vec<f64> {
    let mut candidates = Vec::new();
    for number in scan_arabic_percents(text) {
        if let Ok(value) = number.parse::<f64>() {
            candidates.push(value);
        }
    }
    for number in scan_chinese_percents(text) {
        if let Some(value) = parse_chinese_number(&number) {
            candidates.push(value);
        }
    }
    for number in scan_chinese_tenths(text) {
        if let Some(value) = parse_chinese_number(&number) {
            candidates.push(value * 10.0);
        }
    }
    candidates
}

fn extract_level(text: &str, entry: &KvEntry) -> Option<String> {
    let (min, max) = (entry.range_min, entry.range_max);
    // level 类型也支持 alias 归一化（「底盘习惯标准高度」的 标准→2）
    let mut best_alias: Option<&(String, String)> = None;
    for alias in &entry.aliases {
        if text.contains(alias.0.as_str())
            && best_alias.map_or(true, |best| {
                alias.0.chars().count() > best.0.chars().count()
            })
        {
            best_alias = Some(alias);
        }
    }
    if let Some((_, canonical)) = best_alias {
        let value = canonical.parse::<f64>().ok()?;
        if let Some(accepted) = accept_range(value, min, max) {
            return Some(accepted);
        }
    }
    let mut candidates = Vec::new();
    for number in scan_digits_anchor(text, '档') {
        if let Ok(value) = number.parse::<f64>() {
            candidates.push(value);
        }
    }
    for number in scan_chinese_levels(text) {
        if let Some(value) = parse_chinese_number(&number) {
            candidates.push(value);
        }
    }
    if candidates.is_empty() {
        for number in scan_digits_anchor(text, '号') {
            if let Ok(value) = number.parse::<f64>() {
                candidates.push(value);
            }
        }
    }
    for candidate in candidates {
        if let Some(accepted) = accept_range(candidate, min, max) {
            return Some(accepted);
        }
    }
    None
}

fn extract_number(entry: &KvEntry, text: &str) -> Option<String> {
    let (min, max) = (entry.range_min, entry.range_max);
    match entry.unit.as_deref().unwrap_or_default() {
        "秒" => {
            if text.contains("半分钟") {
                return accept_range(30.0, min, max);
            }
            for number in scan_digits_anchor(text, '秒') {
                if let Ok(value) = number.parse::<f64>() {
                    if let Some(accepted) = accept_range(value, min, max) {
                        return Some(accepted);
                    }
                }
            }
            None
        }
        "℃" => {
            // 温度：N度 / N度半（含中文数字）。「度半」是独立模式：口语
            //「二十四度半」的「半」在度后，N(半)?度 模式只能匹配「N点半」句式。
            for (base_text, matched) in scan_half_degrees(text) {
                let Some(base) = parse_chinese_number(&base_text) else {
                    continue;
                };
                let value = base + 0.5;
                if is_range_expression(text, &matched) {
                    continue;
                }
                if let Some(accepted) = accept_range(value, min, max) {
                    return Some(accepted);
                }
            }
            // 拒「16度以下」类范围表述
            for (base_text, half, matched) in scan_degrees(text) {
                let Some(base) = parse_chinese_number(&base_text) else {
                    continue;
                };
                let value = base + if half { 0.5 } else { 0.0 };
                if is_range_expression(text, &matched) {
                    continue;
                }
                if let Some(accepted) = accept_range(value, min, max) {
                    return Some(accepted);
                }
            }
            None
        }
        "%" => extract_percent(text, min, max),
        _ => None,
    }
}

/// 值后紧跟范围/递进表述（「16度以下」「越冷越好」）→ 不是确定偏好值。
///
/// 对齐 Java 版实现：取匹配串**首次出现**位置的后一个字符判定
///（与本次匹配位置可能不同，属原实现语义，原样保留）。
fn is_range_expression(text: &str, matched: &str) -> bool {
    match text.find(matched) {
        Some(position) => {
            let after = position + matched.len();
            text[after..]
                .chars()
                .next()
                .map_or(false, |c| c == '以' || c == '越')
        }
        None => false,
    }
}

fn extract_enum(entry: &KvEntry, text: &str) -> Option<String> {
    // 1. 别名归一化：最长键优先，且支持后置否定（「暖光不要」——该出现不算数）
    let mut best_alias: Option<&(String, String)> = None;
    for alias in &entry.aliases {
        if find_affirmed_occurrence(text, &alias.0)
            && best_alias.map_or(true, |best| {
                alias.0.chars().count() > best.0.chars().count()
            })
        {
            best_alias = Some(alias);
        }
    }
    if let Some((_, canonical)) = best_alias {
        return Some(canonical.clone());
    }
    // 2. 特例：氛围灯颜色的复合色检测（「粉紫色」≠粉/紫，「冰蓝色」=冰蓝）
    if entry.key == "氛围灯颜色" {
        if let Some(resolved) = resolve_compound_color(text, entry) {
            return Some(resolved);
        }
        if text.contains('色') {
            return None;
        }
    }
    // 3. 枚举字面（长值优先；纯数字值跳过——「20」被任何含该数字的文本
    //    误含是荒谬的）
    let mut best: Option<&String> = None;
    for value in &entry.values {
        if is_numeric_value(value) || value.is_empty() {
            continue;
        }
        // 氛围灯模式特例：值后紧跟「灯」指的是灯本体（「呼吸灯我喜欢慢」
        // 是速度语境），不算模式
        if entry.key == "氛围灯模式" && followed_by(text, value, '灯') {
            continue;
        }
        if text.contains(value.as_str())
            && best.map_or(true, |current| {
                value.chars().count() > current.chars().count()
            })
        {
            best = Some(value);
        }
    }
    if let Some(value) = best {
        return Some(value.clone());
    }
    // 4. 数值型枚举（如按摩时长 5/10/15/20）：N+unit 模式
    let numeric_values =
        !entry.values.is_empty() && entry.values.iter().all(|v| is_numeric_value(v));
    if numeric_values {
        if let Some(unit) = &entry.unit {
            for number in scan_number_units(text, unit) {
                let candidate = trim_number(&number);
                if entry.values.contains(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    // 5. 时刻枚举（HH:MM，半小时粒度）：N点/N点半
    if is_time_values(&entry.values) {
        return extract_clock_time(text, &entry.values);
    }
    None
}

/// alias 的「被肯定」出现位置：出现处后面不紧跟否定词（「暖光不要」的
///「暖光」不算）。
fn find_affirmed_occurrence(text: &str, alias: &str) -> bool {
    let mut search_from = 0;
    while let Some(position) = text[search_from..].find(alias) {
        let after = search_from + position + alias.len();
        let tail: String = text[after..].chars().take(2).collect();
        let negated = tail == "不要" || tail == "不用" || tail.starts_with('别');
        if !negated {
            return true;
        }
        search_from = after;
    }
    false
}

fn followed_by(text: &str, value: &str, follower: char) -> bool {
    let mut search_from = 0;
    while let Some(position) = text[search_from..].find(value) {
        let after = search_from + position + value.len();
        if text[after..].chars().next() == Some(follower) {
            return true;
        }
        search_from = after;
    }
    false
}

/// 复合色消解：对文本中每个「色」字，取其前最多 4 个连续汉字，从长到短
/// 尝试后缀是否为合法色值；若 2 字后缀由两个单字色词拼成（粉紫/蓝绿），
/// 判定复合色冲突——整个位置拒绝（不退化到单字），防止「粉紫色」被抽
/// 成「粉」。
fn resolve_compound_color(text: &str, entry: &KvEntry) -> Option<String> {
    let mut legal: Vec<&str> = entry.values.iter().map(String::as_str).collect();
    legal.extend(entry.aliases.iter().map(|(word, _)| word.as_str()));
    let single_colors: Vec<&str> = entry
        .values
        .iter()
        .map(String::as_str)
        .filter(|value| value.chars().count() == 1)
        .collect();

    for (color_position, _) in text.match_indices('色') {
        // 取「色」前连续汉字（最多 4 字）
        let mut start = color_position;
        let mut count = 0;
        while count < 4 && start > 0 {
            let Some(prev) = text[..start].chars().next_back() else {
                break;
            };
            if !is_hanzi(prev) {
                break;
            }
            start -= prev.len_utf8();
            count += 1;
        }
        let prefix = &text[start..color_position];
        let mut compound_conflict = false;
        let prefix_len = prefix.chars().count();
        for len in (2..=prefix_len.min(4)).rev() {
            let suffix: String = prefix.chars().skip(prefix_len - len).collect();
            if legal.contains(&suffix.as_str()) {
                return Some(suffix);
            }
            if len == 2 {
                let mut chars = suffix.chars();
                if let (Some(first), Some(second)) = (chars.next(), chars.next()) {
                    let first = first.to_string();
                    let second = second.to_string();
                    if single_colors.contains(&first.as_str())
                        && single_colors.contains(&second.as_str())
                    {
                        compound_conflict = true;
                        break;
                    }
                }
            }
        }
        if !compound_conflict && !prefix.is_empty() {
            let last = prefix.chars().next_back().expect("prefix is non-empty");
            let last = last.to_string();
            if legal.contains(&last.as_str()) {
                return Some(last);
            }
        }
    }
    None
}

fn is_hanzi(c: char) -> bool {
    ('\u{4e00}'..='\u{9fa5}').contains(&c)
}

/// `^\d+(\.\d+)?$` 的全串匹配检查（原语义不变，供 `parse_chinese_number`
/// 与数值型枚举共用）。
fn is_numeric_value(value: &str) -> bool {
    !value.is_empty() && decimal_number_run(value) == value.len()
}

/// `^\d{2}:\d{2}$` 的全串匹配检查。仅校验词典配置值（域内恒为 ASCII
/// `HH:MM`），不做 Unicode 数字判定。
fn is_hh_mm(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[..2].iter().all(u8::is_ascii_digit)
        && bytes[2] == b':'
        && bytes[3..].iter().all(u8::is_ascii_digit)
}

fn is_time_values(values: &[String]) -> bool {
    !values.is_empty() && values.iter().all(|value| is_hh_mm(value))
}

fn extract_clock_time(text: &str, values: &[String]) -> Option<String> {
    let mut half: Option<String> = None;
    let mut exact: Option<String> = None;
    for (hour_text, has_half) in scan_clock_times(text) {
        // 解析失败即短路整个函数：对齐旧实现的 `.ok()?` 语义，原样保留。
        let hour: u32 = hour_text.parse().ok()?;
        let candidate = format!("{:02}:{}", hour % 24, if has_half { "30" } else { "00" });
        if values.contains(&candidate) {
            if has_half {
                half = Some(candidate);
            } else if exact.is_none() {
                exact = Some(candidate);
            }
        }
    }
    half.or(exact)
}

// ————— 画像槽位（v1 内置模式，后续数据化进词典） —————

/// 画像 SEGMENT 的字符判定：排除常见分隔符与空白（等价 Java 版边界
/// lookahead 的排除类改写，见模块头注释）。
fn is_segment_char(c: char) -> bool {
    !matches!(c, '，' | '。' | ',' | '.' | '!' | '！' | '?' | '？') && !c.is_whitespace()
}

/// 单个画像模式的首次匹配（leftmost）：前缀交替按声明序同位尝试；前缀
/// 命中后取 SEGMENT（≥1）。未命中位置前进一个字符（对齐正则引擎起点推进）。
/// 「名字[叫是]」模式以展开的前缀交替（名字叫/名字是）表达，语义逐点一致。
fn profile_first_match(text: &str, prefixes: &[&str]) -> Option<String> {
    let mut pos = 0;
    while pos < text.len() {
        let s = &text[pos..];
        for prefix in prefixes {
            let Some(after_prefix) = s.strip_prefix(prefix) else {
                continue;
            };
            let seg = class_run(after_prefix, is_segment_char);
            if seg > 0 {
                return Some(after_prefix[..seg].to_string());
            }
        }
        pos = next_char_boundary(text, pos);
    }
    None
}

fn extract_profiles(text: &str) -> Vec<(String, String)> {
    // 模式序优先：每键依次整文尝试各模式（对齐原 for-pattern 顺序），首个
    // 「命中且值合格」者生效；值不合格（空/超 20 字）换下一模式。
    const I_AM: &[&str] = &["我叫"];
    const NAME_IS: &[&str] = &["名字叫", "名字是"];
    const CALL_ME: &[&str] = &["叫我"];
    const DRINK: &[&str] = &["喜欢喝", "爱喝", "要喝"];
    const FOOD: &[&str] = &["爱吃", "喜欢吃"];
    const HOME: &[&str] = &["我家在", "住在", "老家在"];
    let slots: [(&str, &[&[&str]]); 4] = [
        ("姓名", &[I_AM, NAME_IS, CALL_ME]),
        ("饮品", &[DRINK]),
        ("食物", &[FOOD]),
        ("居住地", &[HOME]),
    ];
    let mut result = Vec::new();
    for (key, modes) in slots {
        'modes: for &prefixes in modes {
            if let Some(segment) = profile_first_match(text, prefixes) {
                let value = segment.trim();
                if !value.is_empty() && value.chars().count() <= 20 {
                    result.push((key.to_string(), value.to_string()));
                    break 'modes;
                }
            }
        }
    }
    result
}

// ————— 数值工具 —————

/// 简易中文数字解析（0-999：「二十四」→24、「十」→10、「两」→2、
///「一百零五」→105），失败返回 `None`。
pub(crate) fn parse_chinese_number(raw: &str) -> Option<f64> {
    if raw.is_empty() {
        return None;
    }
    if is_numeric_value(raw) {
        return raw.parse::<f64>().ok();
    }
    let mut total = 0.0;
    let mut current = 0.0;
    let mut any = false;
    for c in raw.chars() {
        let digit = if c == '两' {
            Some(2.0)
        } else {
            // 字符位置（0-9），不是字节偏移
            CHINESE_DIGITS
                .chars()
                .position(|d| d == c)
                .map(|index| index as f64)
        };
        if let Some(digit) = digit {
            current = current * 10.0 + digit;
            any = true;
        } else if c == '十' {
            current = if any && current > 0.0 { current } else { 1.0 };
            total += current * 10.0;
            current = 0.0;
            any = true;
        } else if c == '百' {
            current = if any && current > 0.0 { current } else { 1.0 };
            total += current * 100.0;
            current = 0.0;
            any = true;
        } else {
            return None;
        }
    }
    if any {
        Some(total + current)
    } else {
        None
    }
}

/// 值域校验：合法则格式化（去尾零）返回，越界返回 `None`。
fn accept_range(value: f64, min: Option<i64>, max: Option<i64>) -> Option<String> {
    if let Some(min) = min {
        if value < min as f64 {
            return None;
        }
    }
    if let Some(max) = max {
        if value > max as f64 {
            return None;
        }
    }
    Some(trim_number(&format!("{value}")))
}

/// 数值规范串：去尾零（`24.50`→`24.5`，`24.0`→`24`）。规则抽取的
/// `accept_range` 与三元组统一校验（`records::validate_one`）共用，保证
/// fastpath 与模型路径的数值 object 字节一致。
pub(crate) fn trim_number(value: &str) -> String {
    if value.contains('.') {
        value
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> KvDictionary {
        // 覆盖四类值域 + 画像的最小词典
        KvDictionary::parse(
            r#"{"version":1,
                "profile_variables":[{"key":"姓名","type":"string"}],
                "dictionary":[
                    {"key":"氛围灯颜色","type":"enum",
                     "values":["红","橙","蓝","冰蓝","紫","粉","白"],
                     "triggers":["氛围灯颜色","灯的颜色","冰蓝","蓝色","红色","紫色","白色","粉色"],
                     "aliases":{"暖光":"红","冷光":"冰蓝"}},
                    {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},
                     "triggers":["氛围灯亮度","灯的亮度"]},
                    {"key":"主驾座椅加热","type":"level","range":{"min":0,"max":3},
                     "triggers":["座椅加热","加热习惯"],
                     "aliases":{"标准":"2","高":"3"}},
                    {"key":"空调主驾温度","type":"number","unit":"℃",
                     "range":{"min":16,"max":30},"triggers":["空调温度","空调习惯"]},
                    {"key":"座椅按摩时长","type":"enum","unit":"分钟",
                     "values":["5","10","15","20"],"triggers":["按摩时长"]}
                ]}"#,
        )
        .expect("parse dictionary")
    }

    #[test]
    fn extracts_enum_by_literal_value() {
        let dict = dictionary();
        let extracted = KvRuleExtractor::extract("请记住：我喜欢的氛围灯是红色", &dict);
        assert_eq!(
            extracted,
            vec![("氛围灯颜色".to_string(), "红".to_string())]
        );
    }

    #[test]
    fn extracts_enum_by_alias_normalization() {
        let dict = dictionary();
        let extracted = KvRuleExtractor::extract("氛围灯我喜欢暖光", &dict);
        assert_eq!(
            extracted,
            vec![("氛围灯颜色".to_string(), "红".to_string())]
        );
    }

    #[test]
    fn negated_alias_is_not_extracted() {
        let dict = dictionary();
        // 「暖光不要」的暖光不算数；无其他信号 → 不抽取
        let extracted = KvRuleExtractor::extract("氛围灯暖光不要", &dict);
        assert!(extracted.is_empty());
    }

    #[test]
    fn percent_extracts_arabic_chinese_and_tenth_forms() {
        let dict = dictionary();
        assert_eq!(
            KvRuleExtractor::extract("氛围灯亮度百分之二十", &dict),
            vec![("氛围灯亮度".to_string(), "20".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("充电到八成的说法不在此词典", &dict),
            Vec::<(String, String)>::new()
        );
        // N成 ×10
        let dict_with_tenth = KvDictionary::parse(
            r#"{"dictionary":[{"key":"电量习惯","type":"percent","range":{"min":10,"max":100},"triggers":["电量习惯"]}]}"#,
        )
        .unwrap();
        assert_eq!(
            KvRuleExtractor::extract("电量习惯八成", &dict_with_tenth),
            vec![("电量习惯".to_string(), "80".to_string())]
        );
    }

    #[test]
    fn level_extracts_arabic_chinese_and_alias() {
        let dict = dictionary();
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯2档", &dict),
            vec![("主驾座椅加热".to_string(), "2".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯3档", &dict),
            vec![("主驾座椅加热".to_string(), "3".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯二档", &dict),
            vec![("主驾座椅加热".to_string(), "2".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯两档", &dict),
            vec![("主驾座椅加热".to_string(), "2".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯三档", &dict),
            vec![("主驾座椅加热".to_string(), "3".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("座椅加热习惯高", &dict),
            vec![("主驾座椅加热".to_string(), "3".to_string())]
        );
    }

    #[test]
    fn level_extracts_chinese_numerals_up_to_the_entry_range() {
        let dict = KvDictionary::parse(
            r#"{"dictionary":[{"key":"空调手动风量","type":"level","range":{"min":1,"max":7},
                 "triggers":["风量"]}]}"#,
        )
        .unwrap();
        assert_eq!(
            KvRuleExtractor::extract("风量我习惯七档", &dict),
            vec![("空调手动风量".to_string(), "7".to_string())]
        );
        // 8 档超出 level 上限 7
        assert!(KvRuleExtractor::extract("风量我习惯八档", &dict).is_empty());
    }

    #[test]
    fn number_extracts_celsius_with_half_degree() {
        let dict = dictionary();
        assert_eq!(
            KvRuleExtractor::extract("空调习惯二十四度半", &dict),
            vec![("空调主驾温度".to_string(), "24.5".to_string())]
        );
        assert_eq!(
            KvRuleExtractor::extract("空调习惯24度", &dict),
            vec![("空调主驾温度".to_string(), "24".to_string())]
        );
    }

    #[test]
    fn range_expression_is_rejected_for_number() {
        let dict = dictionary();
        // 「16度以下」是范围表述而非确定值——但 16 本身在值域内，
        // Java 版防线靠「以/越」紧跟判定
        let extracted = KvRuleExtractor::extract("空调习惯16度以下都行", &dict);
        assert!(extracted.is_empty());
    }

    #[test]
    fn out_of_range_values_are_dropped() {
        let dict = dictionary();
        // 200 超出 percent 上限 100
        let extracted = KvRuleExtractor::extract("氛围灯亮度习惯200%", &dict);
        assert!(extracted.is_empty());
        // 20 档超出 level 上限 3
        let extracted = KvRuleExtractor::extract("座椅加热习惯20档", &dict);
        assert!(extracted.is_empty());
    }

    #[test]
    fn compound_color_is_not_degraded_to_single_color() {
        let dict = dictionary();
        // 「粉紫色」是复合色（粉+紫 都是单字色）→ 整体拒绝，不得抽成「粉」
        let extracted = KvRuleExtractor::extract("氛围灯我喜欢粉紫色", &dict);
        assert!(extracted.is_empty());
        // 「冰蓝色」的 2 字后缀「冰蓝」是合法值
        let extracted = KvRuleExtractor::extract("氛围灯我喜欢冰蓝色", &dict);
        assert_eq!(
            extracted,
            vec![("氛围灯颜色".to_string(), "冰蓝".to_string())]
        );
    }

    #[test]
    fn numeric_enum_uses_unit_anchored_pattern() {
        let dict = dictionary();
        assert_eq!(
            KvRuleExtractor::extract("按摩时长习惯15分钟", &dict),
            vec![("座椅按摩时长".to_string(), "15".to_string())]
        );
        // 裸数字不匹配（值后必须跟单位）
        let extracted = KvRuleExtractor::extract("按摩时长习惯15", &dict);
        assert!(extracted.is_empty());
    }

    #[test]
    fn profile_slots_are_extracted_first() {
        let dict = dictionary();
        let extracted = KvRuleExtractor::extract("我叫小明，座椅加热习惯2档", &dict);
        assert_eq!(
            extracted,
            vec![
                ("姓名".to_string(), "小明".to_string()),
                ("主驾座椅加热".to_string(), "2".to_string()),
            ]
        );
    }

    #[test]
    fn extract_triples_carries_subjects_and_skips_unattributable() {
        let dict = dictionary();
        // 画像槽位：subject 恒为「我」
        assert_eq!(
            KvRuleExtractor::extract_triples("我叫小明，座椅加热习惯2档", &dict),
            vec![
                MemoryRecord {
                    subject: "我".to_string(),
                    relation: "姓名".to_string(),
                    object: "小明".to_string(),
                },
                MemoryRecord {
                    subject: "我".to_string(),
                    relation: "主驾座椅加热".to_string(),
                    object: "2".to_string(),
                },
            ]
        );
        // 具名主语
        assert_eq!(
            KvRuleExtractor::extract_triples("请记住，我老婆喜好氛围灯红色", &dict),
            vec![MemoryRecord {
                subject: "我老婆".to_string(),
                relation: "氛围灯颜色".to_string(),
                object: "红".to_string(),
            }]
        );
        // 归属不明：跳过该条（extract 仍会产出，两语义并存）
        assert!(KvRuleExtractor::extract_triples("我们都要座椅加热习惯2档", &dict).is_empty());
        assert_eq!(
            KvRuleExtractor::extract("我们都要座椅加热习惯2档", &dict),
            vec![("主驾座椅加热".to_string(), "2".to_string())]
        );
    }

    #[test]
    fn driver_seat_does_not_steal_passenger_values() {
        let dict = dictionary();
        // 文本提到副驾 → 主驾槽位不抢值
        let extracted = KvRuleExtractor::extract("副驾座椅加热习惯2档", &dict);
        assert!(extracted.is_empty());
    }

    #[test]
    fn chinese_number_parser_covers_zero_to_999() {
        assert_eq!(parse_chinese_number("二十四"), Some(24.0));
        assert_eq!(parse_chinese_number("十"), Some(10.0));
        assert_eq!(parse_chinese_number("两"), Some(2.0));
        assert_eq!(parse_chinese_number("一百零五"), Some(105.0));
        assert_eq!(parse_chinese_number("105"), Some(105.0));
        assert_eq!(parse_chinese_number("abc"), None);
        assert_eq!(parse_chinese_number(""), None);
    }

    #[test]
    fn hit_entries_reports_matched_entries() {
        let dict = dictionary();
        let hits = KvRuleExtractor::hit_entries("氛围灯颜色喜欢红色", &dict);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, "氛围灯颜色");
    }

    #[test]
    fn bare_number_fallback_within_range() {
        let dict = dictionary();
        // 「音量我习惯40」句式：条目由触发词把守，裸数字兜底
        assert_eq!(
            KvRuleExtractor::extract("氛围灯亮度我习惯40", &dict),
            vec![("氛围灯亮度".to_string(), "40".to_string())]
        );
    }

    #[test]
    fn degenerate_numeric_inputs_stay_equivalent() {
        let dict = dictionary();
        // 前导无数字的小数：`\d+` 要求至少 1 位数字，起点推进到数字处才命中
        //（等价旧正则行为，钉住 decimal_number_run 的前导判定）。
        assert_eq!(
            KvRuleExtractor::extract("氛围灯亮度.5%", &dict),
            vec![("氛围灯亮度".to_string(), "5".to_string())]
        );
        // 全角+ASCII 混排数字：混排捕获串无法解析为数值，整条抽取放弃
        //（等价旧实现的 `.ok()?` 短路语义）。
        assert!(KvRuleExtractor::extract("氛围灯亮度２5%", &dict).is_empty());
        // 全角数字进 N点 通道：解析必败 → 无产出（等价旧 `.ok()?` 短路）。
        let clock_dict = KvDictionary::parse(
            r#"{"dictionary":[{"key":"闹钟时间","type":"enum",
                 "values":["08:00","08:30"],"triggers":["闹钟时间"]}]}"#,
        )
        .unwrap();
        assert!(KvRuleExtractor::extract("闹钟时间习惯８点", &clock_dict).is_empty());
    }
}
