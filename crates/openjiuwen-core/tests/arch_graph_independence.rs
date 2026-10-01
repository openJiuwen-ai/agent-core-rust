//! Architecture gate: `graph` MUST NOT depend on `workflow`.
//!
//! The upstream Python tree has a `graph -> workflow` reverse edge (4 files, all
//! thin: the `ComponentAbility` enum, `WorkflowSpec` for stream topology, and the
//! function-local imports in `visualization/drawable.py`). Rust breaks the cycle
//! by **designing it out at definition time** rather than refactoring later:
//! `ComponentAbility` / `CompIOConfig` live in `crate::graph::io`, and the
//! workflow-side topology reaches graph through the `StreamTopology` trait.
//!
//! This test guards against the cycle creeping back in. It is a source scan (not
//! a compile-time check) because a `use crate::workflow::...` line inside
//! `graph` would still compile fine — it would just reintroduce the layering
//! violation the port is meant to avoid.
//!
//! See the design doc: `jiuwen-core-graph-workflow-rust化-详细设计稿.md` §2.3.

use std::fs;
use std::path::{Path, PathBuf};

/// Collect every `.rs` file under `dir` (recursively).
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn graph_must_not_depend_on_workflow() {
    let graph_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/graph");
    assert!(graph_dir.is_dir(), "missing {}", graph_dir.display());

    let mut files = Vec::new();
    rust_files(&graph_dir, &mut files);
    assert!(!files.is_empty(), "no .rs files found under {}", graph_dir.display());

    let mut violations = Vec::new();
    for file in &files {
        let src = fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in src.lines().enumerate() {
            let trimmed = line.trim_start();
            // Skip comments (`//`, `//!`, `///`) — the gate guards *code* dependencies,
            // and prose about the rule (including this very test's own docs) must not
            // trip it.
            if trimmed.starts_with("//") {
                continue;
            }
            let code = match trimmed.split_once("//") {
                Some((before, _)) => before, // strip trailing line comment
                None => trimmed,
            };
            // Match `use crate::workflow`, `crate::workflow::X`, `use super::workflow`, etc.
            if code.contains("crate::workflow") || code.contains("super::workflow") {
                violations.push(format!("{}:{}: {}", file.display(), lineno + 1, trimmed));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "graph -> workflow dependency detected ({} occurrence(s)).\n\
         Shared execution-surface types belong in `crate::graph::io`; stream topology \
         reaches graph via the `StreamTopology` trait. See design doc §2.3.\n{}",
        violations.len(),
        violations.join("\n")
    );
}
