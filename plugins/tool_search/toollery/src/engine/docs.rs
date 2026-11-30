use std::collections::HashSet;

use sha2::{Sha256, Digest};

use super::types::{EntityKind, SkillScope};

/// A flattened index document representing a single verified proxy query.
/// One tool/skill produces multiple `ProxyQueryDoc`s; the index is keyed by
/// `proxy_id`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProxyQueryDoc {
    /// Globally unique proxy identifier, e.g. `tool:grep:q0`.
    /// Propagated into `ScoredEntity.supporting_proxy_ids`.
    pub proxy_id: String,
    /// Entity type this document points to.
    pub entity_kind: EntityKind,
    /// Entity name this document points to.
    pub entity_name: String,
    /// Inherited from the manual; Phase 3 uses it for domain-based gating.
    pub domain: Option<String>,
    /// Inherited from skill manual; tool documents leave this empty.
    pub runs_on: Vec<String>,
    /// Inherited from `ToolManual.restricted` (skills are always `false`).
    pub restricted: bool,
    /// Text to be embedded – the `query_text` of a single verified proxy query.
    pub query_text: String,
    /// Offline round-trip verification score (0–1). Phase 2 may use as
    /// aggregation weight.
    pub verification_score: f32,
    /// Manual version that produced this document (for staleness checks).
    pub manual_version: String,
    /// `source_hash` of the source manual at generation time (for manifest
    /// drift detection).
    pub source_hash: String,
}

/// A single round-trip verified proxy query stored inside a manual.
/// Offline precursor to `ProxyQueryDoc`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VerifiedProxyQuery {
    /// Manual-scoped unique proxy id; maps 1:1 to `ProxyQueryDoc.proxy_id`
    /// after flattening.
    pub proxy_id: String,
    /// Concrete query text.
    pub query_text: String,
    /// Offline verification score derived from round-trip retrieval hit rate.
    pub verification_score: f32,
    /// Whether strict round-trip passed; Phase 1 drops entries where `false`.
    pub passed_round_trip: bool,
}

/// Offline tool manual: single source of truth for verify, index build, and
/// prompt generation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolManual {
    /// Machine name; must equal `ToolDefinition::name()`.
    pub tool_name: String,
    /// Coarse domain tag (manual / semi-auto labelled). Empty means uncategorised.
    pub domain: Option<String>,
    /// Whether this is a restricted tool requiring skill authorisation (e.g. `exec_cli`).
    pub restricted: bool,
    /// Prompt snippet aligned with `ToolDefinition::prompt_snippet()`.
    pub prompt_snippet: Option<String>,
    /// Prompt guidelines aligned with `ToolDefinition::prompt_guidelines()`.
    pub guidelines: Vec<String>,
    /// Offline-generated, round-trip verified proxy queries; sole data source for
    /// the primary retrieval index.
    pub verified_proxy_queries: Vec<VerifiedProxyQuery>,
    /// Manual version string; must be monotonically increasing across regenerations.
    pub manual_version: String,
    /// Hex-12 hash from `compute_source_hash`; used for manifest drift detection.
    pub source_hash: String,
}

/// Offline skill manual; structurally symmetric with `ToolManual` but carries
/// additional scheduling-semantic fields.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SkillManual {
    /// Skill identifier matching directory name / frontmatter `name`.
    pub skill_name: String,
    /// Frontmatter description.
    pub description: String,
    /// Frontmatter `when_to_use` (may be absent).
    pub when_to_use: Option<String>,
    /// Frontmatter triggers; the offline builder auto-promotes each into a
    /// `VerifiedProxyQuery`.
    pub triggers: Vec<String>,
    /// Frontmatter `runs_on`; also determines `SkillScope`.
    pub runs_on: Vec<String>,
    /// Tools that must be visible when this skill is activated. Phase 3 closure input.
    pub depends_on_tools: Vec<String>,
    /// Scope snapshot derived from `runs_on`.
    pub scope: SkillScope,
    /// Round-trip verified proxy queries (same semantics as `ToolManual`).
    pub verified_proxy_queries: Vec<VerifiedProxyQuery>,
    /// Manual version string.
    pub manual_version: String,
    /// Hex-12 source hash.
    pub source_hash: String,
}

/// Flatten a `ToolManual` into `ProxyQueryDoc`s for index ingestion.
///
/// Iterates `verified_proxy_queries`, skipping entries where
/// `passed_round_trip == false`. Each surviving entry becomes a
/// `ProxyQueryDoc` inheriting the manual's domain / restricted /
/// source_hash / manual_version.
pub fn build_proxy_docs_from_tool_manual(m: &ToolManual) -> Vec<ProxyQueryDoc> {
    m.verified_proxy_queries
        .iter()
        .filter(|q| q.passed_round_trip)
        .map(|q| ProxyQueryDoc {
            proxy_id: q.proxy_id.clone(),
            entity_kind: EntityKind::Tool,
            entity_name: m.tool_name.clone(),
            domain: m.domain.clone(),
            runs_on: vec![],
            restricted: m.restricted,
            query_text: q.query_text.clone(),
            verification_score: q.verification_score,
            manual_version: m.manual_version.clone(),
            source_hash: m.source_hash.clone(),
        })
        .collect()
}

/// Flatten a `SkillManual` into `ProxyQueryDoc`s, including trigger-promoted
/// proxies.
///
/// First emits docs from `verified_proxy_queries` (same filter as tool variant,
/// `entity_kind = Skill`, `restricted = false`). Then auto-promotes each
/// trigger string that is not already covered by an existing proxy query into
/// a synthetic `ProxyQueryDoc` with `verification_score = 1.0`.
pub fn build_proxy_docs_from_skill_manual(m: &SkillManual) -> Vec<ProxyQueryDoc> {
    let mut docs: Vec<ProxyQueryDoc> = m
        .verified_proxy_queries
        .iter()
        .filter(|q| q.passed_round_trip)
        .map(|q| ProxyQueryDoc {
            proxy_id: q.proxy_id.clone(),
            entity_kind: EntityKind::Skill,
            entity_name: m.skill_name.clone(),
            domain: None,
            runs_on: m.runs_on.clone(),
            restricted: false,
            query_text: q.query_text.clone(),
            verification_score: q.verification_score,
            manual_version: m.manual_version.clone(),
            source_hash: m.source_hash.clone(),
        })
        .collect();

    let existing_texts: HashSet<String> = docs.iter().map(|d| d.query_text.clone()).collect();

    for (i, trigger) in m.triggers.iter().enumerate() {
        if existing_texts.contains(trigger.as_str()) {
            continue;
        }
        docs.push(ProxyQueryDoc {
            proxy_id: format!(
                "skill:{}:{}:{}:trigger:{}",
                m.skill_name, m.manual_version, m.source_hash, i
            ),
            entity_kind: EntityKind::Skill,
            entity_name: m.skill_name.clone(),
            domain: None,
            runs_on: m.runs_on.clone(),
            restricted: false,
            query_text: trigger.clone(),
            verification_score: 1.0,
            manual_version: m.manual_version.clone(),
            source_hash: m.source_hash.clone(),
        });
    }

    docs
}

/// Compute the first 12 hex chars of `sha256(bytes)` as `source_hash` for
/// manifest drift comparison.
pub fn compute_source_hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    let hex_full = format!("{:x}", hash);
    hex_full[..12].to_string()
}

/// Compute a content hash over the full serialised manual payload.
///
/// Unlike `source_hash` (which tracks the upstream SKILL.md / tool source),
/// this hash covers every field that influences the embedding index —
/// triggers, proxy queries, description, etc. A change in any of these
/// triggers an index rebuild even when the original source file has not
/// changed (e.g. manual was regenerated by an LLM pipeline).
pub fn compute_manual_hash<T: serde::Serialize>(manual: &T) -> String {
    let json = serde_json::to_string(manual).unwrap_or_default();
    compute_source_hash(json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_vpq(id: &str, text: &str, score: f32, passed: bool) -> VerifiedProxyQuery {
        VerifiedProxyQuery {
            proxy_id: id.to_string(),
            query_text: text.to_string(),
            verification_score: score,
            passed_round_trip: passed,
        }
    }

    fn make_tool_manual(queries: Vec<VerifiedProxyQuery>) -> ToolManual {
        ToolManual {
            tool_name: "grep".to_string(),
            domain: Some("coding".to_string()),
            restricted: false,
            prompt_snippet: None,
            guidelines: vec![],
            verified_proxy_queries: queries,
            manual_version: "1.0".to_string(),
            source_hash: "aabbccddee00".to_string(),
        }
    }

    fn make_skill_manual(
        queries: Vec<VerifiedProxyQuery>,
        triggers: Vec<&str>,
    ) -> SkillManual {
        SkillManual {
            skill_name: "code-search".to_string(),
            description: "search code".to_string(),
            when_to_use: None,
            triggers: triggers.into_iter().map(String::from).collect(),
            runs_on: vec!["pc".to_string()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: queries,
            manual_version: "2.0".to_string(),
            source_hash: "112233445566".to_string(),
        }
    }

    // ---- T1: compute_source_hash ----

    #[test]
    fn should_return_12_hex_chars() {
        let h = compute_source_hash(b"hello world");
        assert_eq!(h.len(), 12);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn should_be_deterministic_for_same_input() {
        let a = compute_source_hash(b"same bytes");
        let b = compute_source_hash(b"same bytes");
        assert_eq!(a, b);
    }

    #[test]
    fn should_differ_for_different_input() {
        let a = compute_source_hash(b"aaa");
        let b = compute_source_hash(b"bbb");
        assert_ne!(a, b);
    }

    // ---- T2: build_proxy_docs_from_tool_manual ----

    #[test]
    fn should_skip_failed_round_trip_queries() {
        let m = make_tool_manual(vec![
            make_vpq("q0", "find files", 0.9, true),
            make_vpq("q1", "bad query", 0.2, false),
        ]);
        let docs = build_proxy_docs_from_tool_manual(&m);
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].proxy_id, "q0");
    }

    #[test]
    fn should_inherit_tool_manual_fields() {
        let m = make_tool_manual(vec![make_vpq("q0", "search", 0.95, true)]);
        let docs = build_proxy_docs_from_tool_manual(&m);
        let d = &docs[0];
        assert_eq!(d.entity_kind, EntityKind::Tool);
        assert_eq!(d.entity_name, "grep");
        assert_eq!(d.domain, Some("coding".to_string()));
        assert!(!d.restricted);
        assert!(d.runs_on.is_empty());
        assert_eq!(d.manual_version, "1.0");
        assert_eq!(d.source_hash, "aabbccddee00");
    }

    #[test]
    fn should_return_empty_for_all_failed_queries() {
        let m = make_tool_manual(vec![
            make_vpq("q0", "a", 0.1, false),
            make_vpq("q1", "b", 0.1, false),
        ]);
        assert!(build_proxy_docs_from_tool_manual(&m).is_empty());
    }

    // ---- T3: build_proxy_docs_from_skill_manual ----

    #[test]
    fn should_auto_promote_triggers_not_in_verified_queries() {
        let m = make_skill_manual(
            vec![make_vpq("q0", "search code", 0.8, true)],
            vec!["search code", "find function", "grep symbol"],
        );
        let docs = build_proxy_docs_from_skill_manual(&m);
        // q0 + 2 promoted triggers ("find function", "grep symbol")
        // "search code" already covered by q0, not duplicated
        assert_eq!(docs.len(), 3);
        assert_eq!(docs[0].proxy_id, "q0");
        assert!(docs[1].proxy_id.contains("trigger:1"));
        assert!(docs[2].proxy_id.contains("trigger:2"));
    }

    #[test]
    fn should_set_promoted_trigger_score_to_one() {
        let m = make_skill_manual(vec![], vec!["find stuff"]);
        let docs = build_proxy_docs_from_skill_manual(&m);
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].verification_score, 1.0);
    }

    #[test]
    fn should_mark_skill_docs_as_unrestricted() {
        let m = make_skill_manual(
            vec![make_vpq("q0", "x", 0.9, true)],
            vec![],
        );
        let docs = build_proxy_docs_from_skill_manual(&m);
        assert!(!docs[0].restricted);
        assert_eq!(docs[0].entity_kind, EntityKind::Skill);
    }

    #[test]
    fn should_inherit_runs_on_from_skill_manual() {
        let m = make_skill_manual(vec![], vec!["trigger"]);
        let docs = build_proxy_docs_from_skill_manual(&m);
        assert_eq!(docs[0].runs_on, vec!["pc".to_string()]);
    }

    // ---- T31: fixture deserialization ----

    #[test]
    fn should_deserialize_fixture_tool_manuals() {
        let fixtures = [
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/grep.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/bash.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/web_search.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/SkillLoad.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/exec_cli.json")),
        ];
        for (i, json) in fixtures.iter().enumerate() {
            let m: ToolManual = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("fixture tool manual [{i}] failed: {e}"));
            assert!(!m.tool_name.is_empty());
            assert!(m.verified_proxy_queries.len() >= 3, "{}: needs >= 3 queries", m.tool_name);
        }
    }

    #[test]
    fn should_deserialize_fixture_skill_manuals() {
        let fixtures = [
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/skills/local-code-search.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/skills/cloud-planner.json")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/skills/device-app-ctl.json")),
        ];
        for (i, json) in fixtures.iter().enumerate() {
            let m: SkillManual = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("fixture skill manual [{i}] failed: {e}"));
            assert!(!m.skill_name.is_empty());
            assert!(m.verified_proxy_queries.len() >= 3, "{}: needs >= 3 queries", m.skill_name);
        }
    }

    #[test]
    fn should_build_proxy_docs_from_fixture_tool_manuals() {
        let json = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/grep.json"));
        let m: ToolManual = serde_json::from_str(json).unwrap();
        let docs = build_proxy_docs_from_tool_manual(&m);
        assert!(
            !docs.is_empty(),
            "grep fixture should produce at least one proxy doc"
        );
        for d in &docs {
            assert_eq!(d.entity_kind, EntityKind::Tool);
            assert_eq!(d.entity_name, "grep");
        }
    }

    #[test]
    fn should_build_proxy_docs_from_fixture_skill_manuals() {
        let json = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/skills/local-code-search.json"));
        let m: SkillManual = serde_json::from_str(json).unwrap();
        let docs = build_proxy_docs_from_skill_manual(&m);
        assert!(
            !docs.is_empty(),
            "local-code-search fixture should produce proxy docs"
        );
        for d in &docs {
            assert_eq!(d.entity_kind, EntityKind::Skill);
            assert_eq!(d.entity_name, "local-code-search");
        }
    }

    #[test]
    fn should_flag_exec_cli_as_restricted_in_fixture() {
        let json = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/toollery/manuals/tools/exec_cli.json"));
        let m: ToolManual = serde_json::from_str(json).unwrap();
        assert!(m.restricted, "exec_cli should be restricted=true");
        let docs = build_proxy_docs_from_tool_manual(&m);
        for d in &docs {
            assert!(d.restricted, "exec_cli proxy docs should be restricted");
        }
    }
}
