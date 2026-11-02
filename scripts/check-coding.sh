#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/check-coding-format.sh
cargo check --locked -p openjiuwen-harness --features test-support --all-targets -p openjiuwen-jni -p openjiuwen-napi -p openjiuwen-py
cargo test --locked -p openjiuwen-harness --features test-support
cargo test --locked -p openjiuwen-core agent_base::
cargo test --locked -p openjiuwen-core react_agent::
cargo test --locked -p openjiuwen-core controller_agent::
cargo test --locked -p openjiuwen-core context::
cargo test --locked -p openjiuwen-core session::checkpointer::
cargo test --locked -p openjiuwen-core foundation::llm::
cargo run --locked -p openjiuwen-harness --features test-support --example durable_react
