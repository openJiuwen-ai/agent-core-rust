#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
rustfmt --edition 2021 --config skip_children=true --check \
  crates/openjiuwen-core/src/single_agent/runtime/{mod,store,executor,lease,react,budget}.rs \
  crates/openjiuwen-core/src/single_agent/react_agent.rs \
  crates/openjiuwen-core/src/single_agent/rail_writeback.rs \
  crates/openjiuwen-core/src/duplexagent/schema/react_round_context.rs \
  crates/openjiuwen-core/src/global_resource_registry.rs \
  crates/openjiuwen-core/src/multi_agent_bridge.rs \
  crates/openjiuwen-core/src/runner/agent_team_bridge.rs \
  crates/openjiuwen-core/src/session/agent_team.rs \
  crates/openjiuwen-core/src/multi_agent/{mod,config,team}.rs \
  crates/openjiuwen-core/src/multi_agent/schema/{mod,team_card}.rs \
  crates/openjiuwen-core/src/multi_agent/team_runtime/{mod,envelope,subscription_manager,message_router,message_bus,team_runtime,communicable_agent}.rs \
  crates/openjiuwen-core/src/multi_agent/teams/{mod,utils}.rs \
  crates/openjiuwen-core/src/multi_agent/teams/handoff/{mod,handoff_config,handoff_signal,handoff_request,interrupt,handoff_tool,handoff_orchestrator,container_agent,handoff_team}.rs \
  crates/openjiuwen-core/src/multi_agent/teams/hierarchical_tools/{mod,hierarchical_config,hierarchical_team}.rs \
  crates/openjiuwen-core/src/multi_agent/teams/hierarchical_msgbus/{mod,hierarchical_config,p2p_ability_manager,supervisor_agent,hierarchical_team}.rs \
  crates/openjiuwen-core/tests/arch_multi_agent_layers.rs \
  crates/openjiuwen-core/src/memory.rs \
  crates/openjiuwen-core/tests/arch_memory_layers.rs \
  crates/openjiuwen-core/src/memory/long_term_memory_contract.rs \
  crates/openjiuwen-core/src/memory/memory_events.rs \
  crates/openjiuwen-core/src/workflow/components/resource/long_term_memory.rs \
  crates/openjiuwen-core/src/memory/lite/{mod,workspace_view}.rs \
  crates/openjiuwen-core/src/memory/errors.rs \
  crates/openjiuwen-core/src/memory/long_term/{mod,config}.rs \
  crates/openjiuwen-core/src/memory/long_term/codec/{mod,aes_storage_codec}.rs \
  crates/openjiuwen-core/src/memory/long_term/common/{mod,memory_naming,distributed_lock,kv_prefix_registry}.rs \
  crates/openjiuwen-core/src/memory/long_term/manage/mod.rs \
  crates/openjiuwen-core/src/memory/long_term/manage/index/{mod,base_memory_manager,fragment_memory_manager,summary_manager,variable_manager,write_manager}.rs \
  crates/openjiuwen-core/src/memory/long_term/manage/search/{mod,search_manager}.rs \
  crates/openjiuwen-core/src/memory/long_term/manage/update/{mod,mem_update_checker}.rs \
  crates/openjiuwen-core/src/memory/long_term/manage/mem_model/{mod,memory_unit,data_id_manager,message_manager,db_model,sql_db_store,sql_message_store,user_mem_store,semantic_store,scope_user_mapping_manager,memory_meta_manager}.rs \
  crates/openjiuwen-core/src/memory/long_term/prompts/{mod,prompt_applier}.rs \
  crates/openjiuwen-core/src/memory/storage/{mod,vector_store,embedding,memory_index,db_store,message_store,reranker,testing}.rs \
  crates/openjiuwen-core/src/foundation/llm/{model,model_clients/client}.rs \
  crates/openjiuwen-core/src/foundation/tool/tool_card.rs \
  crates/openjiuwen-harness/src/{lib,factory,schema}.rs \
  crates/openjiuwen-harness/src/runtime/{mod,react}.rs \
  crates/openjiuwen-harness/src/rails/{mod,memory_recall,model_budget}.rs \
  crates/openjiuwen-harness/src/services/memory/{mod,reconcile}.rs \
  crates/openjiuwen-harness/src/subagents/{mod,scheduler}.rs \
  crates/openjiuwen-harness/src/profiles/coding/mod.rs \
  crates/openjiuwen-harness/src/testing/mod.rs \
  crates/openjiuwen-harness/tests/contracts/{assembly,react_runtime,memory_sources}.rs \
  crates/openjiuwen-harness/examples/durable_react.rs
