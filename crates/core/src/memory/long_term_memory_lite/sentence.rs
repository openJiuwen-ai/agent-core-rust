//! 三元组句子化——记录的向量召回形态。
//!
//! 写入与召回的向量都以「自然语句」为单位（2026-12 lite 设计拍板）：库内
//! 句子必须贴近用户真实会说的话，因为召回时 query 是口语，embedding 相似
//! 度取决于两边的语言分布一致性。书面的「用户的氛围灯颜色偏好为红」与
//! 用户问的「我平时喜欢什么氛围灯颜色」相似度会打折。
//!
//! 拼装规则（值渲染复用 [`crate::memory::long_term_memory_lite::fastpath`]
//! 的融合修饰符表，词典 `fusion` 段可整表覆盖）：
//!
//! | 场景 | 三元组 | 拼装句 |
//! |---|---|---|
//! | 偏好类（enum/percent/level/number） | (我, 氛围灯颜色, 红) | 我喜欢氛围灯颜色为红色 |
//! | 具名主体 | (我老婆, 氛围灯颜色, 红) | 我老婆喜欢氛围灯颜色为红色 |
//! | 画像类（string 型槽位） | (我, 姓名, 小明) | 我的姓名是小明 |
//!
//! 值渲染失败（词典缺条目、类型开放、脏值防线拦截）时退到通用归属句
//! 「{subject}的{relation}是{object}」，句子化永不放大故障。

use crate::memory::long_term_memory_lite::fastpath::render_value;
use crate::memory::long_term_memory_lite::fastpath::KvDictionary;
use crate::memory::long_term_memory_lite::records::MemoryRecord;

/// 把一条三元组记录拼成自然语句。
///
/// - `dictionary`：引擎配置的 K-V 词典（值渲染与类型判定用）；`None` 时
///   一律产出通用归属句。
/// - 输出恒为非空文本（三个字段经 [`crate::memory::long_term_memory_lite::records::validate_records`]
///   保证非空；未经校验的输入也按原样拼接，不做失败路径）。
pub(super) fn compose_sentence(record: &MemoryRecord, dictionary: Option<&KvDictionary>) -> String {
    let rendered = dictionary
        .and_then(|dictionary| render_value(&record.relation, &record.object, dictionary));
    match rendered {
        Some(value) => format!("{}喜欢{}为{}", record.subject, record.relation, value),
        None => format!("{}的{}是{}", record.subject, record.relation, record.object),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> KvDictionary {
        KvDictionary::parse(
            r#"{"profile_variables":[{"key":"姓名","type":"string"}],
                "dictionary":[
                    {"key":"氛围灯颜色","type":"enum","values":["红","冰蓝"],
                     "triggers":["氛围灯颜色"],"aliases":{"暖光":"红"}},
                    {"key":"氛围灯亮度","type":"percent","range":{"min":5,"max":100},"unit":"%",
                     "triggers":["氛围灯亮度"]},
                    {"key":"空调主驾温度","type":"number","unit":"℃",
                     "range":{"min":16,"max":30},"triggers":["空调温度"]}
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

    #[test]
    fn preference_records_read_like_user_speech() {
        let dict = dictionary();
        // 偏好类：值渲染（红+色=红色）
        assert_eq!(
            compose_sentence(&record("我", "氛围灯颜色", "红"), Some(&dict)),
            "我喜欢氛围灯颜色为红色"
        );
        // 具名主体
        assert_eq!(
            compose_sentence(&record("我老婆", "氛围灯颜色", "红"), Some(&dict)),
            "我老婆喜欢氛围灯颜色为红色"
        );
        // 数值渲染（30 + %亮度）
        assert_eq!(
            compose_sentence(&record("我", "氛围灯亮度", "30"), Some(&dict)),
            "我喜欢氛围灯亮度为30%亮度"
        );
        // 温度单位
        assert_eq!(
            compose_sentence(&record("我", "空调主驾温度", "24"), Some(&dict)),
            "我喜欢空调主驾温度为24度"
        );
        // 落库值是「数字+单位」：去掉单位后再拼修饰符
        assert_eq!(
            compose_sentence(&record("我", "氛围灯亮度", "30%"), Some(&dict)),
            "我喜欢氛围灯亮度为30%亮度"
        );
        assert_eq!(
            compose_sentence(&record("我", "空调主驾温度", "24℃"), Some(&dict)),
            "我喜欢空调主驾温度为24度"
        );
    }

    #[test]
    fn profile_slots_use_possessive_form() {
        let dict = dictionary();
        // string 型画像槽位：渲染表无该 key → 归属句
        assert_eq!(
            compose_sentence(&record("我", "姓名", "小明"), Some(&dict)),
            "我的姓名是小明"
        );
    }

    #[test]
    fn without_dictionary_falls_back_to_possessive_form() {
        assert_eq!(
            compose_sentence(&record("我", "氛围灯颜色", "红"), None),
            "我的氛围灯颜色是红"
        );
    }

    #[test]
    fn dirty_values_fall_back_instead_of_failing() {
        let dict = dictionary();
        // 枚举外脏值：渲染防线拦截 → 通用归属句（不放大故障）
        assert_eq!(
            compose_sentence(&record("我", "氛围灯颜色", "粉紫"), Some(&dict)),
            "我的氛围灯颜色是粉紫"
        );
    }
}
