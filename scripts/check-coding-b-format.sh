#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
rustfmt --edition 2021 --check \
  crates/openjiuwen-harness/src/{workspace,tools,search,git,worktree,lsp,skills,project_rules}/mod.rs \
  crates/openjiuwen-harness/tests/person_b.rs \
  crates/openjiuwen-harness/examples/coding_workspace.rs
