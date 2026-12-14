//! lite 引擎的句子向量索引——按 userId 分桶的进程内暴力余弦表。
//!
//! 设计取舍：通用 `InMemoryVectorStore` 的 search 忽略过滤条件、对全库
//! 取 top-k（`store::vector::in_memory` 的唯一调用点恒 `filters: None`），
//! 无法表达「只在该用户的句子里检索」——先全库取 top_k 再按用户过滤会
//! 让该用户的命中被其他用户的文档挤出窗口（召回不完整）。本索引自建
//! 「每用户一桶」的结构：检索先定位桶（用户隔离），再在桶内逐条算
//! vec0 相似度后取 top_k。量级前提是单用户记录数在暴力扫描可承受范围
//! 内（车机场景几十~几百条三元组，毫秒级）。
//!
//! 打分口径与 `InMemoryVectorStore` 一致：`max(0, (1+cos)/2)`，退化对
//! （零向量/维度不匹配）记 0.0（`threshold` 过滤语义跨形态不变）。

use std::collections::HashMap;
use std::sync::Mutex;

use crate::memory::long_term_memory_lite::records::MemoryRecord;
use crate::memory::long_term_memory_lite::LiteVectorHit;

/// 桶内一条向量文档：三元组 + 拼句 + 句子向量。
struct VectorDoc {
    record: MemoryRecord,
    sentence: String,
    vector: Vec<f64>,
}

/// 按 userId 分桶的句子向量索引（线程安全；进程内、重启清空，build 时
/// 从宿主表全量重建）。
pub(super) struct VectorIndex {
    buckets: Mutex<HashMap<String, Vec<VectorDoc>>>,
}

impl VectorIndex {
    pub(super) fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// 覆盖式 upsert：同 `(subject, relation)` 的旧文档被替换（对齐
    /// 记录通道的 upsert 语义）。空批次为 no-op。
    pub(super) fn upsert(&self, user_id: &str, docs: Vec<(MemoryRecord, String, Vec<f64>)>) {
        if docs.is_empty() {
            return;
        }
        let mut buckets = self.buckets.lock().expect("vector index lock");
        let bucket = buckets.entry(user_id.to_string()).or_default();
        for (record, sentence, vector) in docs {
            bucket.retain(|doc| {
                doc.record.subject != record.subject || doc.record.relation != record.relation
            });
            bucket.push(VectorDoc {
                record,
                sentence,
                vector,
            });
        }
    }

    /// 移除已删除或值变化的文档，返回需要计算向量的记录。
    pub(super) fn retain_current(
        &self,
        user_id: &str,
        records: &[MemoryRecord],
    ) -> Vec<MemoryRecord> {
        let mut buckets = self.buckets.lock().expect("vector index lock");
        let Some(bucket) = buckets.get_mut(user_id) else {
            return records.to_vec();
        };
        bucket.retain(|doc| records.contains(&doc.record));
        records
            .iter()
            .filter(|record| !bucket.iter().any(|doc| &doc.record == *record))
            .cloned()
            .collect()
    }

    /// 删除该用户下指定 `(subject, relation)` 的文档（找不到即 no-op）。
    pub(super) fn drop_records(&self, user_id: &str, records: &[MemoryRecord]) {
        if records.is_empty() {
            return;
        }
        let mut buckets = self.buckets.lock().expect("vector index lock");
        if let Some(bucket) = buckets.get_mut(user_id) {
            bucket.retain(|doc| {
                !records.iter().any(|record| {
                    record.subject == doc.record.subject && record.relation == doc.record.relation
                })
            });
        }
    }

    /// 清空该用户的整桶（用户级删除用）。
    pub(super) fn clear_user(&self, user_id: &str) {
        let mut buckets = self.buckets.lock().expect("vector index lock");
        buckets.remove(user_id);
    }

    /// 清空全部索引（build 重建用；构建期引擎独占，无并发面）。
    pub(super) fn clear(&self) {
        self.buckets.lock().expect("vector index lock").clear();
    }

    /// 该用户桶内检索：逐条 vec0 相似度、降序取 top_k。空桶/维度不匹配
    /// 返回空集（不跨用户取数）。
    pub(super) fn search(&self, user_id: &str, query: &[f64], top_k: usize) -> Vec<LiteVectorHit> {
        let buckets = self.buckets.lock().expect("vector index lock");
        let Some(bucket) = buckets.get(user_id) else {
            return Vec::new();
        };
        let mut hits: Vec<LiteVectorHit> = bucket
            .iter()
            .map(|doc| LiteVectorHit {
                record: doc.record.clone(),
                sentence: doc.sentence.clone(),
                score: vector_score(query, &doc.vector),
            })
            .collect();
        // 最好优先；`sort_by` 稳定排序保住并列时的插入序（对齐
        // `InMemoryVectorStore::search` 的排序语义）。
        hits.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(top_k);
        hits
    }
}

/// 余弦相似度；长度不等或零向量返回 0.0（对齐
/// `store::vector::in_memory::cosine` 的退化口径）。
fn cosine(left: &[f64], right: &[f64]) -> f64 {
    if left.len() != right.len() {
        return 0.0;
    }
    let (mut dot, mut left_norm, mut right_norm) = (0.0, 0.0, 0.0);
    for (a, b) in left.iter().zip(right) {
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        return 0.0;
    }
    dot / (left_norm.sqrt() * right_norm.sqrt())
}

/// vec0 相似度 `max(0, (1+cos)/2)`；退化对（零向量/维度不匹配）记 0.0
/// 而不是 0.5（对齐 `store::vector::in_memory::vector_score`）。
fn vector_score(query: &[f64], stored: &[f64]) -> f64 {
    if query.len() != stored.len()
        || query.iter().all(|value| *value == 0.0)
        || stored.iter().all(|value| *value == 0.0)
    {
        return 0.0;
    }
    ((1.0 + cosine(query, stored)) / 2.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(subject: &str, relation: &str, object: &str) -> MemoryRecord {
        MemoryRecord {
            subject: subject.to_string(),
            relation: relation.to_string(),
            object: object.to_string(),
        }
    }

    fn doc(
        record: MemoryRecord,
        sentence: &str,
        vector: Vec<f64>,
    ) -> (MemoryRecord, String, Vec<f64>) {
        (record, sentence.to_string(), vector)
    }

    #[test]
    fn upsert_replaces_same_key_and_appends_new() {
        let index = VectorIndex::new();
        index.upsert(
            "u1",
            vec![doc(
                record("我", "氛围灯颜色", "红"),
                "红句",
                vec![1.0, 0.0],
            )],
        );
        // 同 (subject, relation) 覆盖：桶内只留新值
        index.upsert(
            "u1",
            vec![doc(
                record("我", "氛围灯颜色", "蓝"),
                "蓝句",
                vec![0.0, 1.0],
            )],
        );
        index.upsert(
            "u1",
            vec![doc(
                record("我", "空调温度", "24"),
                "空调句",
                vec![1.0, 1.0],
            )],
        );
        let hits = index.search("u1", &[1.0, 0.0], 10);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|hit| hit.sentence != "红句"));
    }

    #[test]
    fn search_is_scoped_to_the_users_bucket() {
        let index = VectorIndex::new();
        index.upsert(
            "u1",
            vec![doc(
                record("我", "氛围灯颜色", "红"),
                "u1 句",
                vec![1.0, 0.0],
            )],
        );
        index.upsert(
            "u2",
            vec![doc(
                record("我", "氛围灯颜色", "蓝"),
                "u2 句",
                vec![1.0, 0.0],
            )],
        );
        // u2 的 query 与 u1 文档完全同向，但只能命中 u2 自己的桶
        let hits = index.search("u2", &[1.0, 0.0], 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].sentence, "u2 句");
        // 未知用户返回空
        assert!(index.search("u3", &[1.0, 0.0], 10).is_empty());
    }

    #[test]
    fn search_ranks_by_score_and_honors_top_k() {
        let index = VectorIndex::new();
        index.upsert(
            "u1",
            vec![
                doc(record("我", "a", "x"), "正交", vec![0.0, 1.0]),
                doc(record("我", "b", "x"), "同向", vec![1.0, 0.0]),
                doc(record("我", "c", "x"), "反向", vec![-1.0, 0.0]),
            ],
        );
        let hits = index.search("u1", &[1.0, 0.0], 2);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].sentence, "同向");
        assert_eq!(hits[0].score, 1.0);
        // 反向向量 cos=-1 → score=0；正交 cos=0 → 0.5
        assert_eq!(hits[1].sentence, "正交");
        assert_eq!(hits[1].score, 0.5);
    }

    #[test]
    fn degenerate_vectors_score_zero_not_half() {
        let index = VectorIndex::new();
        index.upsert(
            "u1",
            vec![doc(record("我", "a", "x"), "零向量", vec![0.0, 0.0])],
        );
        let hits = index.search("u1", &[1.0, 0.0], 10);
        assert_eq!(hits[0].score, 0.0);
        // 维度不匹配按 0.0（不 panic）
        let hits = index.search("u1", &[1.0, 0.0, 0.0], 10);
        assert_eq!(hits[0].score, 0.0);
    }

    #[test]
    fn drop_and_clear_remove_documents() {
        let index = VectorIndex::new();
        index.upsert(
            "u1",
            vec![
                doc(record("我", "氛围灯颜色", "红"), "句 1", vec![1.0, 0.0]),
                doc(record("我", "空调温度", "24"), "句 2", vec![0.0, 1.0]),
            ],
        );
        index.drop_records("u1", &[record("我", "氛围灯颜色", "红")]);
        assert_eq!(index.search("u1", &[1.0, 0.0], 10).len(), 1);
        index.clear_user("u1");
        assert!(index.search("u1", &[1.0, 0.0], 10).is_empty());
        index.upsert(
            "u1",
            vec![doc(record("我", "a", "x"), "句", vec![1.0, 0.0])],
        );
        index.upsert(
            "u2",
            vec![doc(record("我", "a", "x"), "句", vec![1.0, 0.0])],
        );
        index.clear();
        assert!(index.search("u1", &[1.0, 0.0], 10).is_empty());
        assert!(index.search("u2", &[1.0, 0.0], 10).is_empty());
    }
}
