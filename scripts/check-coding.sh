#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/check-coding-format.sh
cargo check --locked -p openjiuwen-harness --features test-support --all-targets -p openjiuwen-jni -p openjiuwen-napi -p openjiuwen-py
cargo test --locked -p openjiuwen-harness --features test-support
cargo test --locked -p openjiuwen-core agent::
cargo test --locked -p openjiuwen-core react_loop::
cargo test --locked -p openjiuwen-core --test agent_boundaries --test legacy_public_api
cargo test --locked -p openjiuwen-core context_engine::
cargo test --locked -p openjiuwen-core session::checkpointer::
cargo test --locked -p openjiuwen-core foundation::llm::
cargo run --locked -p openjiuwen-harness --features test-support --example durable_react
