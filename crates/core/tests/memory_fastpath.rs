//! K-V 规则快链路的评测数据集回归（行为等价性钉子）。
//!
//! 数据集与词典资产拷贝自 BBP demo（PR !363 交付物，真机 746 checks
//! 的同一批数据）：200 条抽取 + 50 条融合逐条断言 Rust 移植与 Java
//! 实现行为一致。词典迭代后此测试即数据集对账闸——两侧资产不允许
//! 漂移（对齐 demo `KvEvalDatasetTest` 的对账语义）。

use std::collections::BTreeMap;

use openjiuwen_core::memory::long_term::fastpath::{fuse, KvDictionary, KvRuleExtractor};
use serde::Deserialize;

const DICTIONARY_JSON: &str = include_str!("data/memory-fastpath-kv-dictionary.json");
const EXTRACT_DATASET_JSON: &str = include_str!("data/memory-fastpath-eval-dataset.json");
const FUSION_DATASET_JSON: &str = include_str!("data/memory-fastpath-fusion-eval-dataset.json");

#[derive(Deserialize)]
struct ExtractCase {
    id: i64,
    #[serde(default)]
    #[allow(dead_code)]
    category: String,
    query: String,
    expect_write: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ExtractDataset {
    cases: Vec<ExtractCase>,
}

#[derive(Deserialize)]
struct FusionCase {
    id: i64,
    #[serde(default)]
    #[allow(dead_code)]
    category: String,
    query: String,
    #[serde(default)]
    recall: BTreeMap<String, String>,
    expect_rewrite: String,
}

#[derive(Deserialize)]
struct FusionDataset {
    cases: Vec<FusionCase>,
}

fn dictionary() -> KvDictionary {
    KvDictionary::parse(DICTIONARY_JSON).expect("parse the shared dictionary asset")
}

/// 数据集对账：每条 `expect_write` 的 key 必须存在于词典/画像变量，
/// 值必须落在对应类型值域内（词典与数据集两份资产不许漂移）。
#[test]
fn extract_dataset_stays_consistent_with_dictionary() {
    let dictionary = dictionary();
    let dataset: ExtractDataset =
        serde_json::from_str(EXTRACT_DATASET_JSON).expect("parse extract dataset");
    assert!(dataset.cases.len() >= 195, "dataset should keep ~200 cases");

    let profile_keys: Vec<&str> = dictionary
        .profile_variables()
        .iter()
        .map(|entry| entry.key.as_str())
        .collect();
    for case in &dataset.cases {
        for (key, value) in &case.expect_write {
            let Some(entry) = dictionary.by_key(key) else {
                assert!(
                    profile_keys.contains(&key.as_str()),
                    "case {} references a key missing from dictionary/profile: {}",
                    case.id,
                    key
                );
                assert!(
                    !value.is_empty(),
                    "case {} profile value must be non-empty",
                    case.id
                );
                continue;
            };
            match entry.entry_type.as_deref().unwrap_or_default() {
                "enum" => assert!(
                    entry.values.iter().any(|candidate| candidate == value),
                    "case {}: value {} is outside the enum of {}",
                    case.id,
                    value,
                    key
                ),
                "percent" | "level" | "number" => {
                    let parsed: f64 = value.parse().unwrap_or_else(|_| {
                        panic!(
                            "case {}: value {} of {} is not numeric",
                            case.id, value, key
                        )
                    });
                    if let Some(min) = entry.range_min {
                        assert!(
                            parsed >= min as f64,
                            "case {}: value {} is below the lower bound {} of {}",
                            case.id,
                            value,
                            min,
                            key
                        );
                    }
                    if let Some(max) = entry.range_max {
                        assert!(
                            parsed <= max as f64,
                            "case {}: value {} is above the upper bound {} of {}",
                            case.id,
                            value,
                            max,
                            key
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

/// 200 条抽取回归（对齐 demo `KvRuleExtractorTest` 的断言语义）：
/// `pref*` / `negation` 类只要求**覆盖**（expect_write 的每个 key-value
/// 必须被命中），多抽的跨域噪声合法（全局值域防线兜底）；通过率
/// 96% 下限对齐 Java 版余量——已知未覆盖条目在失败明细里持续可见，
/// 收敛目标为 100%。
#[test]
fn extraction_covers_expected_variables() {
    let dictionary = dictionary();
    let dataset: ExtractDataset =
        serde_json::from_str(EXTRACT_DATASET_JSON).expect("parse extract dataset");
    let mut evaluated = 0usize;
    let mut passed = 0usize;
    let mut failures = Vec::new();
    for case in &dataset.cases {
        if !case.category.starts_with("pref") && case.category != "negation" {
            continue;
        }
        evaluated += 1;
        let extracted: BTreeMap<String, String> =
            KvRuleExtractor::extract(&case.query, &dictionary)
                .into_iter()
                .collect();
        let all_hit = case
            .expect_write
            .iter()
            .all(|(key, value)| extracted.get(key).map_or(false, |actual| actual == value));
        if all_hit {
            passed += 1;
        } else {
            failures.push(format!(
                "case {} ({}): query={:?} expected {:?} extracted {:?}",
                case.id, case.category, case.query, case.expect_write, extracted
            ));
        }
    }
    assert!(
        evaluated >= 150,
        "expected at least 150 store-worthy cases, got {evaluated}"
    );
    assert!(
        passed * 100 >= evaluated * 96,
        "coverage {}/{} ({:.1}%) below the 96% floor; failures:\n{}",
        passed,
        evaluated,
        100.0 * passed as f64 / evaluated as f64,
        failures.join("\n")
    );
}

/// 陷阱类（越界/枚举外/词典外）：规则抽取绝不能产出任何值——
/// 值域校验是硬防线。
#[test]
fn extractor_rejects_traps() {
    let dictionary = dictionary();
    let dataset: ExtractDataset =
        serde_json::from_str(EXTRACT_DATASET_JSON).expect("parse extract dataset");
    for case in &dataset.cases {
        if !case.category.starts_with("trap") {
            continue;
        }
        let extracted = KvRuleExtractor::extract(&case.query, &dictionary);
        assert!(
            extracted.is_empty(),
            "trap case {} ({}) produced values: {}",
            case.id,
            case.query,
            extracted
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

/// 全局不变量：任何话术的抽取输出都必须通过值域校验（含
/// command / chitchat——多抽合法但不越界）。
#[test]
fn all_extracted_values_are_in_range() {
    let dictionary = dictionary();
    let dataset: ExtractDataset =
        serde_json::from_str(EXTRACT_DATASET_JSON).expect("parse extract dataset");
    let profile_keys: Vec<&str> = dictionary
        .profile_variables()
        .iter()
        .map(|entry| entry.key.as_str())
        .collect();
    for case in &dataset.cases {
        for (key, value) in KvRuleExtractor::extract(&case.query, &dictionary) {
            if profile_keys.contains(&key.as_str()) {
                continue;
            }
            let entry = dictionary
                .by_key(&key)
                .unwrap_or_else(|| panic!("case {} extracted an unknown key: {key}", case.id));
            match entry.entry_type.as_deref().unwrap_or_default() {
                "percent" | "level" | "number" => {
                    let parsed: f64 = value.parse().unwrap_or_else(|_| {
                        panic!("case {}: {key}={value} is not numeric", case.id)
                    });
                    let range = format!(
                        "{}-{}",
                        entry.range_min.map(|v| v.to_string()).unwrap_or_default(),
                        entry.range_max.map(|v| v.to_string()).unwrap_or_default()
                    );
                    assert!(
                        (entry.range_min.is_none() || parsed >= entry.range_min.unwrap() as f64)
                            && (entry.range_max.is_none()
                                || parsed <= entry.range_max.unwrap() as f64),
                        "case {}: out-of-range value {key}={value}, domain={range}",
                        case.id
                    );
                }
                "enum" => {
                    assert!(
                        entry.values.iter().any(|candidate| candidate == &value),
                        "case {}: non-enum value {key}={value}, legal={:?}",
                        case.id,
                        entry.values
                    );
                }
                _ => {}
            }
        }
    }
}

/// 召回快链路评测：query 命中的词典 keys 覆盖 expect_write keys 的比例
///（打印 + 85% 下限断言，对齐 demo `recallHitsCoverExpectedKeys`；
/// 画像槽位不走词典命中）。
#[test]
fn recall_hits_cover_expected_keys() {
    let dictionary = dictionary();
    let dataset: ExtractDataset =
        serde_json::from_str(EXTRACT_DATASET_JSON).expect("parse extract dataset");
    let mut evaluated = 0usize;
    let mut all_hit = 0usize;
    let mut misses = Vec::new();
    for case in &dataset.cases {
        if !case.category.starts_with("pref") {
            continue;
        }
        let hit_keys: Vec<&str> = KvRuleExtractor::hit_entries(&case.query, &dictionary)
            .iter()
            .map(|entry| entry.key.as_str())
            .collect();
        evaluated += 1;
        let mut any = false;
        let mut full = true;
        for key in case.expect_write.keys() {
            if matches!(key.as_str(), "姓名" | "饮品" | "食物" | "居住地") {
                continue;
            }
            if hit_keys.contains(&key.as_str()) {
                any = true;
            } else {
                full = false;
            }
        }
        if full {
            all_hit += 1;
        } else if !any {
            misses.push(format!(
                "case {} {} hit no expected key",
                case.id, case.query
            ));
        }
    }
    assert!(
        all_hit * 100 >= evaluated * 85,
        "full hit rate {}/{} ({:.1}%) below the 85% floor; misses:\n{}",
        all_hit,
        evaluated,
        100.0 * all_hit as f64 / evaluated as f64,
        misses.join("\n")
    );
}

/// 50 条融合逐条断言：改写结果与评测集预期完全一致（含三铁律与
/// 脏值防线的全部考点）。
#[test]
fn fusion_dataset_matches_expected_rewrites() {
    let dictionary = dictionary();
    let dataset: FusionDataset =
        serde_json::from_str(FUSION_DATASET_JSON).expect("parse fusion dataset");
    let mut failures = Vec::new();
    for case in &dataset.cases {
        let recalled: Vec<(String, String)> = case
            .recall
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let rewritten = fuse(&case.query, &recalled, &dictionary);
        if rewritten != case.expect_rewrite {
            failures.push(format!(
                "case {} ({}): query={:?} recall={:?} expected {:?} got {:?}",
                case.id, case.category, case.query, case.recall, case.expect_rewrite, rewritten
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        dataset.cases.len(),
        failures.join("\n")
    );
}
