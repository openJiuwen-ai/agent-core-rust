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
pub use crate::single_agent::base::BaseAgent;
pub use crate::single_agent::react_agent::ReActAgent;
pub use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
pub use crate::single_agent::agent_card::AgentCard;
pub use crate::single_agent::react_agent_config::ReActAgentConfig;

// —— 支撑类型（拍平，直接挂 agents:: 根）——
pub use crate::single_agent::ability::{Ability, normalize_python_like_json, parse_tool_args};
pub use crate::single_agent::ability_execution_error::AbilityExecutionError;
pub use crate::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
pub use crate::single_agent::agent_card::{AgentResult, Artifact, Part};
pub use crate::single_agent::controller_agent::ControllerAgent;
pub use crate::single_agent::interrupt::{
    InterruptRequest, ToolCallInterruptRequest, ToolInterruptEntry, ToolInterruptError,
    ToolInterruptionState,
};
pub use crate::single_agent::legacy::config::ConstrainConfig;
pub use crate::single_agent::prompt_builder::{PromptMode, PromptSection, SystemPromptBuilder};
// JNI 桥（openjiuwen-jni）实现 rail 回调时需要的写回通道，外部实际有消费方。
pub use crate::single_agent::rail_writeback::{
    call_id_from_inputs, stash_context_messages, stash_for_call, RailWriteback,
};

// —— 保留分组的两组 ——
pub mod rail {
    pub use crate::single_agent::rail::{
        fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
        AgentRef, InvokeInputs, ModelCallInputs, RailError, RailExecutor, RailOutcome,
        RetryRequest, SessionRef, ToolCallInputs,
    };
}
pub mod skills {
    pub use crate::single_agent::skills::{GitHubTree, Skill, SkillManager, SkillUtil};
}

// —— runtime 整组放行 ——
pub use crate::single_agent::runtime;
