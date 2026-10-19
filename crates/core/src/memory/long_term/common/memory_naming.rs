//! Index-name and hit helpers — the port of `openjiuwen/core/memory/common/base.py`.
//!
//! # Divergences (documented)
//!
//! 1. **`parse_memtype_from_idx_name` returns `String`, not `Option`.** Upstream
//!    annotates `Optional[str]` but `idx_name.split('_')[-1]` cannot yield
//!    `None` for a `str` input (an empty name gives `""`), so the annotation is
//!    a lie the port does not repeat.
//! 2. **`parse_memory_hit_infos` is infallible.** Upstream's `try/except`
//!    around two comprehensions can only fire on a malformed argument, which
//!    Rust's `&[(String, f64)]` makes unrepresentable; the `ValueError` branch
//!    therefore disappears.
//! 3. **The score map is a `BTreeMap`.** Upstream's comprehension preserves
//!    input order (`dict` is ordered); the callers index it by id, so the
//!    ordered map is the honest equivalent (the same choice `storage` makes
//!    throughout).

use std::collections::BTreeMap;

/// Python `generate_idx_name` (`common/base.py:7`) — the vector collection name
/// for one `(user, scope, memory-type)` triple.
///
/// Called by `SimpleMemoryIndex` when it creates a table (upstream
/// `foundation/store/simple_memory_index.py`, exercised by
/// `tests/unit_tests/core/foundation/store/test_simple_memory_index.py:205`).
pub fn generate_idx_name(user_id: &str, scope_id: &str, mem_type: &str) -> String {
    format!("uid_{user_id}_gid_{scope_id}_mtype_{mem_type}")
}

/// Python `parse_memtype_from_idx_name` (`common/base.py:12`) — the **last**
/// `_`-separated field of a collection name.
///
/// The one call site is `semantic_store.py:93`. Note that this is lossy for a
/// type whose own name contains `_` (`…_mtype_semantic_memory` parses back to
/// `memory`); upstream behaves the same, and the call site uses the result as a
/// registry key, so it only has to agree with the generator.
pub fn parse_memtype_from_idx_name(idx_name: &str) -> String {
    idx_name.rsplit('_').next().unwrap_or_default().to_string()
}

/// Python `parse_memory_hit_infos` (`common/base.py:18`) — a hit list split into
/// ids and an id→score map.
pub fn parse_memory_hit_infos(hits: &[(String, f64)]) -> (Vec<String>, BTreeMap<String, f64>) {
    let ids = hits.iter().map(|(id, _)| id.clone()).collect();
    let scores = hits
        .iter()
        .map(|(id, score)| (id.clone(), *score))
        .collect();
    (ids, scores)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idx_names_follow_upstreams_format() {
        // common/base.py:9 — `'uid_{}_gid_{}_mtype_{}'`.
        assert_eq!(
            generate_idx_name("u1", "s2", "user_profile"),
            "uid_u1_gid_s2_mtype_user_profile"
        );
    }

    #[test]
    fn the_memory_type_is_the_last_field() {
        // common/base.py:14 — `split('_')[-1]`, i.e. the last `_` field and
        // nothing more.
        assert_eq!(
            parse_memtype_from_idx_name("uid_u1_gid_s2_mtype_summary"),
            "summary"
        );
        assert_eq!(parse_memtype_from_idx_name("plain"), "plain");
        assert_eq!(parse_memtype_from_idx_name(""), "");
    }

    #[test]
    fn a_multi_word_memory_type_loses_its_prefix() {
        // Upstream's `.split('_')[-1]` returns only the final field, so a type
        // whose own name contains `_` does not survive the round trip
        // (`semantic_memory` -> `memory`). Preserved as-is: the one call site
        // (`semantic_store.py:93`) uses the result as a registry key, and the
        // two halves have to agree with each other, not with the type name.
        let name = generate_idx_name("u1", "s2", "semantic_memory");
        assert_eq!(name, "uid_u1_gid_s2_mtype_semantic_memory");
        assert_eq!(parse_memtype_from_idx_name(&name), "memory");

        // A single-word type does round-trip.
        let name = generate_idx_name("u1", "s2", "summary");
        assert_eq!(parse_memtype_from_idx_name(&name), "summary");
    }

    #[test]
    fn hits_split_into_ids_and_a_score_map() {
        // common/base.py:20-21.
        let hits = vec![
            ("m1".to_string(), 0.9),
            ("m2".to_string(), 0.5),
            ("m1".to_string(), 0.1),
        ];
        let (ids, scores) = parse_memory_hit_infos(&hits);
        assert_eq!(ids, vec!["m1", "m2", "m1"]);
        assert_eq!(scores["m1"], 0.1, "the last write wins, as upstream");
        assert_eq!(scores["m2"], 0.5);
    }

    #[test]
    fn no_hits_gives_empty_results() {
        // common/base.py:20-21 — the `if hits else []` / `else {}` arms.
        let (ids, scores) = parse_memory_hit_infos(&[]);
        assert!(ids.is_empty());
        assert!(scores.is_empty());
    }
}
