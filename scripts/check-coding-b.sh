#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z "${JIUWEN_TEST_RG:-}" ]]; then
  JIUWEN_TEST_RG="$(command -v rg || true)"
  export JIUWEN_TEST_RG
fi
[[ -n "$JIUWEN_TEST_RG" && -x "$JIUWEN_TEST_RG" ]] || { echo 'Set JIUWEN_TEST_RG to a provisioned ripgrep executable.' >&2; exit 2; }
export CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-true}"
bash scripts/check-coding-b-format.sh
cargo test --locked -p openjiuwen-harness --features test-support --test person_b
cargo check --locked -p openjiuwen-harness --all-targets
