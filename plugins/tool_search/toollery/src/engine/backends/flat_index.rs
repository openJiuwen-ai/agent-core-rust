/// Brute-force dense vector index with cosine similarity retrieval.
/// Suitable for small-to-medium document sets (< 100k) produced by toollery
/// manual ingestion; avoids external ANN library dependencies.
pub struct FlatVectorIndex<D: Clone + Send + Sync> {
    docs: Vec<D>,
    vectors: Vec<Vec<f32>>,
    norms: Vec<f32>,
    backend_id_str: String,
}

impl<D: Clone + Send + Sync> FlatVectorIndex<D> {
    /// Construct an empty index bound to `backend_id`.
    pub fn new(backend_id: &str) -> Self {
        Self {
            docs: Vec::new(),
            vectors: Vec::new(),
            norms: Vec::new(),
            backend_id_str: backend_id.to_string(),
        }
    }
}

impl<D: Clone + Send + Sync + 'static> crate::engine::index::VectorIndex for FlatVectorIndex<D> {
    type Doc = D;

    /// Full rebuild: stores `(doc, vector)` pairs and pre-computes L2 norms.
    fn rebuild(&mut self, docs: Vec<(D, Vec<f32>)>) -> anyhow::Result<()> {
        if let Some((_, first_vector)) = docs.first() {
            let dimension = first_vector.len();
            anyhow::ensure!(dimension > 0, "vector index entry is empty");
            anyhow::ensure!(
                docs.iter().all(|(_, vector)| vector.len() == dimension),
                "vector index dimensions differ"
            );
            anyhow::ensure!(
                docs.iter()
                    .flat_map(|(_, vector)| vector.iter())
                    .all(|value| value.is_finite()),
                "vector index contains a non-finite value"
            );
        }

        self.docs.clear();
        self.vectors.clear();
        self.norms.clear();

        self.docs.reserve(docs.len());
        self.vectors.reserve(docs.len());
        self.norms.reserve(docs.len());

        for (doc, vec) in docs {
            let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
            self.norms.push(norm);
            self.vectors.push(vec);
            self.docs.push(doc);
        }
        Ok(())
    }

    /// Brute-force cosine similarity search returning top-k `(Doc, score)`
    /// in descending score order.
    fn search(&self, query_vec: &[f32], top_k: usize) -> Vec<(D, f32)> {
        self.search_filtered(query_vec, top_k, &|_| true)
    }

    fn search_filtered(
        &self,
        query_vec: &[f32],
        top_k: usize,
        allow: &dyn Fn(&D) -> bool,
    ) -> Vec<(D, f32)> {
        if self.docs.is_empty() {
            return vec![];
        }

        let query_norm = query_vec.iter().map(|v| v * v).sum::<f32>().sqrt();
        if query_norm == 0.0 {
            return vec![];
        }

        let mut scored: Vec<(usize, f32)> = self
            .vectors
            .iter()
            .enumerate()
            .filter_map(|(idx, doc_vec)| {
                if !allow(&self.docs[idx]) {
                    return None;
                }
                let d_norm = self.norms[idx];
                if d_norm == 0.0 {
                    return None;
                }
                let dot: f32 = query_vec
                    .iter()
                    .zip(doc_vec.iter())
                    .map(|(q, d)| q * d)
                    .sum();
                let cosine = dot / (query_norm * d_norm);
                if cosine > 0.0 {
                    Some((idx, cosine))
                } else {
                    None
                }
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(top_k);

        scored
            .into_iter()
            .map(|(idx, score)| (self.docs[idx].clone(), score))
            .collect()
    }

    /// Number of documents currently indexed.
    fn doc_count(&self) -> usize {
        self.docs.len()
    }

    /// Backend id that produced this index.
    fn backend_id(&self) -> &str {
        &self.backend_id_str
    }

    fn export_pairs(&self) -> Vec<(D, Vec<f32>)> {
        self.docs
            .iter()
            .cloned()
            .zip(self.vectors.iter().cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::index::VectorIndex;

    #[test]
    fn should_search_empty_index_without_panic() {
        let idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        let results = idx.search(&[1.0, 0.0], 5);
        assert!(results.is_empty());
    }

    #[test]
    fn should_return_docs_ranked_by_cosine_similarity() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![
            ("exact_match".to_string(), vec![1.0, 0.0, 0.0]),
            ("orthogonal".to_string(), vec![0.0, 1.0, 0.0]),
            ("partial_match".to_string(), vec![0.7, 0.7, 0.0]),
        ])
        .unwrap();

        let results = idx.search(&[1.0, 0.0, 0.0], 3);
        assert!(!results.is_empty());
        assert_eq!(results[0].0, "exact_match");
        assert!((results[0].1 - 1.0).abs() < 1e-5);
    }

    #[test]
    fn should_respect_top_k_limit() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![
            ("a".to_string(), vec![1.0, 0.0]),
            ("b".to_string(), vec![0.5, 0.5]),
            ("c".to_string(), vec![0.0, 1.0]),
        ])
        .unwrap();

        let results = idx.search(&[0.6, 0.6], 1);
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn should_report_correct_doc_count() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        assert_eq!(idx.doc_count(), 0);
        idx.rebuild(vec![
            ("a".to_string(), vec![1.0]),
            ("b".to_string(), vec![0.5]),
        ])
        .unwrap();
        assert_eq!(idx.doc_count(), 2);
    }

    #[test]
    fn should_return_empty_for_orthogonal_query() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![("a".to_string(), vec![1.0, 0.0, 0.0])])
            .unwrap();
        let results = idx.search(&[0.0, 0.0, 1.0], 5);
        assert!(results.is_empty());
    }

    #[test]
    fn should_return_empty_for_zero_query_vector() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![("a".to_string(), vec![1.0, 0.0])])
            .unwrap();
        let results = idx.search(&[0.0, 0.0], 5);
        assert!(results.is_empty());
    }

    #[test]
    fn should_handle_rebuild_replacing_previous_data() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![("old".to_string(), vec![1.0])]).unwrap();
        assert_eq!(idx.doc_count(), 1);

        idx.rebuild(vec![
            ("new1".to_string(), vec![1.0]),
            ("new2".to_string(), vec![0.5]),
        ])
        .unwrap();
        assert_eq!(idx.doc_count(), 2);
        let results = idx.search(&[1.0], 5);
        assert_eq!(results[0].0, "new1");
    }

    #[test]
    fn should_reject_rebuild_with_inconsistent_vector_dimensions() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");

        let error = idx
            .rebuild(vec![
                ("first".to_string(), vec![1.0, 0.0]),
                ("second".to_string(), vec![1.0, 0.0, 0.0]),
            ])
            .expect_err("mixed vector dimensions must not be restored");

        assert_eq!(error.to_string(), "vector index dimensions differ");
        assert_eq!(idx.doc_count(), 0);
    }

    #[test]
    fn should_reject_rebuild_with_empty_vectors() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");

        let error = idx
            .rebuild(vec![("empty".to_string(), Vec::new())])
            .expect_err("empty vectors must not be restored");

        assert_eq!(error.to_string(), "vector index entry is empty");
        assert_eq!(idx.doc_count(), 0);
    }

    #[test]
    fn should_reject_rebuild_with_non_finite_values() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");

        let error = idx
            .rebuild(vec![("invalid".to_string(), vec![f32::NAN, 0.0])])
            .expect_err("non-finite vectors must not be restored");

        assert_eq!(error.to_string(), "vector index contains a non-finite value");
        assert_eq!(idx.doc_count(), 0);
    }

    #[test]
    fn should_produce_scores_in_descending_order() {
        let mut idx: FlatVectorIndex<String> = FlatVectorIndex::new("test");
        idx.rebuild(vec![
            ("low".to_string(), vec![0.1, 0.9]),
            ("mid".to_string(), vec![0.5, 0.5]),
            ("high".to_string(), vec![0.9, 0.1]),
        ])
        .unwrap();

        let results = idx.search(&[1.0, 0.0], 3);
        for pair in results.windows(2) {
            assert!(pair[0].1 >= pair[1].1);
        }
    }
}
