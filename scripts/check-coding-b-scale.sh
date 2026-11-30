#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export JIUWEN_TEST_RG="${JIUWEN_TEST_RG:-$(command -v rg)}"
export CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-true}"
cargo test --locked -p openjiuwen-harness --features test-support --test person_b scale_100k_three_searches -- --ignored --nocapture
