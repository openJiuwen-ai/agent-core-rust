//! Public agent facade — the curated entry point for `single_agent`.
//!
//! `single_agent` itself is crate-private (`mod single_agent;` in lib.rs);
//! everything below is the entire external surface.
//!
//! Conventions:
//! - Core agent types and most support types are flattened to `agents::`.
//! - Only `rail` and `skills` keep a grouped namespace (`agents::rail::*`).
//! - `runtime` is re-exported whole while the module is still evolving;
//!   narrow it once it stabilises.

// —— 核心 5 类（平铺）——
pub use crate::common::constants::{ControllerType, TaskType};
pub use crate::single_agent::base::BaseAgent;
#[cfg(feature = "llm_agent")]
pub use crate::single_agent::llm_agent::{create_llm_agent, LLMAgent};
#[cfg(feature = "llm_agent")]
pub use crate::single_agent::llm_agent_config::{
    create_llm_agent_config, LLMAgentConfig, LLMConstrainConfig, LLMPluginSchema, LLMWorkflowSchema,
};
#[cfg(feature = "llm_agent")]
pub use crate::single_agent::llm_agent_memory::LLMAgentMemory;
#[cfg(feature = "llm_agent")]
pub use crate::single_agent::llm_controller::{
    LLMAgentWorkflow, LLMController, LLMTask, LLMWorkflowOutput, TaskInterruptionState,
};
#[cfg(feature = "llm_agent")]
pub use crate::single_agent::rail::LLMAgentMemoryRail;
#[cfg(feature = "memory-longterm")]
pub use crate::single_agent::rail::ReActAgentMemoryRail;
pub use crate::single_agent::react_agent::ReActAgent;
// 随 `memory-external` 刀（§3.2 memory 组）：`MemoryRail` 的 provider 面即
// `crate::memory::external::MemoryProvider`，与 `rail/mod.rs` 的 `mod` 门控同行。
pub use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
pub use crate::single_agent::agent_card::AgentCard;
#[cfg(feature = "memory-external")]
pub use crate::single_agent::rail::MemoryRail;
pub use crate::single_agent::react_agent_config::ReActAgentConfig;

// —— 支撑类型（拍平，直接挂 agents:: 根）——
pub use crate::single_agent::ability::{normalize_python_like_json, parse_tool_args, Ability};
pub use crate::single_agent::ability_execution_error::AbilityExecutionError;
pub use crate::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
pub use crate::single_agent::agent_card::{AgentResult, Artifact, Part};
pub use crate::single_agent::controller_agent::ControllerAgent;
pub use crate::single_agent::interrupt::{
    InterruptRequest, ToolCallInterruptRequest, ToolInterruptEntry, ToolInterruptError,
    ToolInterruptionState,
};
pub use crate::single_agent::prompt_builder::{PromptMode, PromptSection, SystemPromptBuilder};
// JNI 桥（openjiuwen-jni）实现 rail 回调时需要的写回通道，外部实际有消费方。
// stash_inputs / stash_extra / *_force_finish 等是 rail 实现方的完整写回
// 通道（pending inputs/extra 在 manager execute 后统一 apply，模型调用级
// force-finish 在 railed model-call 路径 drain）——jiuwenva-host 的
// TokenTracking / ContextLength / 导航 rails 都在这条通道上。
pub use crate::single_agent::rail_writeback::{
    apply_model_call_force_finish, apply_pending_extra, apply_pending_inputs, call_id_from_inputs,
    stash_context_messages, stash_extra, stash_for_call, stash_inputs,
    stash_model_call_force_finish, take_parent_force_finish, RailWriteback,
};

// —— 保留分组的两组 ——
pub mod rail {
    #[cfg(feature = "llm_agent")]
    pub use crate::single_agent::rail::LLMAgentMemoryRail;
    #[cfg(feature = "memory-longterm")]
    pub use crate::single_agent::rail::ReActAgentMemoryRail;
    pub use crate::single_agent::rail::{
        fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
        AgentRef, ForceFinishRequest, InvocationContext, InvokeInputs, ModelCallInputs, RailError,
        RailExecutor, RailOutcome, RetryRequest, SessionRef, ToolCallInputs,
        ToolCallInputsWithMeta,
    };
}
pub mod skills {
    pub use crate::single_agent::skills::{GitHubTree, Skill, SkillManager, SkillUtil};
}

// —— runtime 整组放行 ——
pub use crate::single_agent::runtime;
