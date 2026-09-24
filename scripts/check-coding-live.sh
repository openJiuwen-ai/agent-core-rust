#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for name in JIUWEN_MODEL_API_KEY JIUWEN_MODEL_URL JIUWEN_MODEL_NAME JIUWEN_EMBEDDING_URL JIUWEN_EMBEDDING_API_KEY JIUWEN_EMBEDDING_MODEL JIUWEN_EMBEDDING_DIMENSION; do
  if [[ -z "${!name:-}" ]]; then
    echo "Missing configuration: $name (set it in your environment)" >&2
    exit 2
  fi
done
cargo test --locked -p openjiuwen-harness --features test-support --test contracts live_ -- --ignored --nocapture
