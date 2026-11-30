#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for name in JIUWEN_NODE JIUWEN_PYRIGHT_JS JIUWEN_RUST_ANALYZER; do
  [[ -n "${!name:-}" && -f "${!name}" ]] || { echo "Missing file configuration: $name" >&2; exit 2; }
done
export CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-true}"
cargo test --locked -p openjiuwen-harness --features test-support --test person_b live_python_lsp -- --ignored --nocapture
cargo test --locked -p openjiuwen-harness --features test-support --test person_b live_rust_lsp -- --ignored --nocapture
