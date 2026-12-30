//! Public agent facade — the curated entry point for the agent modules.
//!
//! 通用 Agent 契约、ReAct 和 Controller 类型从此门面导出。
//! 双工会话和语音入口保留在 `duplexagent`，共用这里的 BaseAgent 契约。
//!
//! Conventions:
//! - Core agent types and most support types are flattened to `agents::`.
//! - Only `rail` and `skills` keep a grouped namespace (`agents::rail::*`).
//! - `runtime` is re-exported whole while the module is still evolving;
//!   narrow it once it stabilises.

// —— 核心 5 类（平铺）——
pub use crate::agent_base::base_agent::{AgentFactory, BaseAgent};
#[cfg(feature = "memory-longterm")]
pub use crate::agent_base::rail::ReActAgentMemoryRail;
pub use crate::common::constants::{ControllerType, TaskType};
#[cfg(all(feature = "react_agent", feature = "controller"))]
pub use crate::react_agent::ReactTaskExecutor;
#[cfg(feature = "react_agent")]
pub use crate::react_agent::{IterationLimitAction, ReActAgent, ReActExecutionOptions};
// 随 `memory-external` 刀（§3.2 memory 组）：`MemoryRail` 的 provider 面即
// `crate::memory::external::MemoryProvider`，与 `agent_base/rail/mod.rs` 的 `mod`
// 门控同行。
pub use crate::agent_base::ability::{AbilityManager, BaseAbilityManager};
pub use crate::agent_base::agent_card::AgentCard;
#[cfg(feature = "memory-external")]
pub use crate::agent_base::rail::MemoryRail;
pub use crate::agent_base::react_config::ReActConfig;
/// 旧名别名（2026-11-01 C04b 改名）：`ReActAgentConfig` → [`ReActConfig`]。
/// 保留一个周期供仓外同步（下游 `jiuwen-va` 的 8 行由 V01 收口）。
#[deprecated(note = "renamed to ReActConfig")]
pub type ReActAgentConfig = ReActConfig;

// —— 支撑类型（拍平，直接挂 agents:: 根）——
pub use crate::agent_base::ability::{
    is_cancelled_error, normalize_python_like_json, parse_tool_args, Ability, ToolExecutionEntry,
    ToolExecutionOutcome, EXTRA_TOOL_DISPATCHED_KEY, EXTRA_TOOL_STAGE_KEY, RAIL_ERROR_KIND_ABORT,
    RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY, TOOL_DISPATCHED_KEY, TOOL_STAGE_CANCELLED,
    TOOL_STAGE_INPUT_CONVERSION, TOOL_STAGE_KEY, TOOL_STAGE_NOT_FOUND,
    TOOL_STAGE_RESULT_CONVERSION, TOOL_STAGE_VALIDATION,
};
pub use crate::agent_base::ability_execution_error::AbilityExecutionError;
pub use crate::agent_base::agent_callback_manager::{AgentCallback, AgentCallbackManager};
pub use crate::agent_base::agent_card::{AgentResult, Artifact, Part};
pub use crate::agent_base::interrupt::{
    InterruptRequest, ToolCallInterruptRequest, ToolInterruptEntry, ToolInterruptError,
    ToolInterruptionState,
};
pub use crate::agent_base::prompt_builder::{PromptMode, PromptSection, SystemPromptBuilder};
#[cfg(feature = "controller_agent")]
pub use crate::controller_agent::ControllerAgent;
// JNI 桥（openjiuwen-jni）实现 rail 回调时需要的写回通道，外部实际有消费方。
// stash_inputs / stash_extra / *_force_finish 等是 rail 实现方的完整写回
// 通道（pending inputs/extra 在 manager execute 后统一 apply，模型调用级
// force-finish 在 railed model-call 路径 drain）——jiuwenva-host 的
// TokenTracking / ContextLength / 导航 rails 都在这条通道上。
pub use crate::agent_base::rail_writeback::{
    apply_model_call_force_finish, apply_pending_extra, apply_pending_inputs, call_id_from_inputs,
    stash_context_messages, stash_extra, stash_for_call, stash_inputs,
    stash_model_call_force_finish, take_parent_force_finish, RailWriteback,
};

// —— 保留分组的两组 ——
pub mod rail {
    #[cfg(feature = "memory-longterm")]
    pub use crate::agent_base::rail::ReActAgentMemoryRail;
    pub use crate::agent_base::rail::{
        fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
        AgentRef, ForceFinishRequest, InvocationContext, InvokeInputs, ModelCallInputs, RailError,
        RailExecutor, RailOutcome, RetryRequest, SessionRef, ToolCallInputs,
        ToolCallInputsWithMeta, SHARED_MODEL_CONTEXT_KEY,
    };
}
#[cfg(feature = "skills")]
pub mod skills {
    pub use crate::skills::{GitHubTree, Skill, SkillManager, SkillUtil};
}

// —— runtime 整组放行（随 `react_agent` 刀） ——
#[cfg(feature = "react_agent")]
pub use crate::react_agent::runtime;

// —— 注册表（C06 三拆；模块声明恒在，条目逐组随刀） ——
pub mod agent_registry {
    #[cfg(feature = "controller_agent")]
    pub use crate::controller_agent::agent_registry::{
        get_controller_agent, register_controller_agent, remove_controller_agent,
    };
    #[cfg(feature = "react_agent")]
    pub use crate::react_agent::agent_registry::{
        get_react_agent, get_react_agent_instance, register_react_agent, remove_react_agent,
        take_react_agent, take_react_agent_if_matches, take_react_agent_instance,
    };

    /// 专用实例沿用原有流式接口，统一工厂则为每次调用创建独立句柄。
    #[cfg(feature = "a2a_server")]
    pub(crate) enum RegisteredAgent {
        Controller(std::sync::Arc<tokio::sync::Mutex<super::ControllerAgent>>),
        ReAct(std::sync::Arc<tokio::sync::Mutex<super::ReActAgent>>),
        Base(Box<dyn super::BaseAgent>),
    }

    /// 保持专用注册表的优先级，不新建设备或协议专属的双工实例表。
    #[cfg(feature = "a2a_server")]
    pub(crate) async fn resolve(id: &str) -> Option<RegisteredAgent> {
        if let Some(agent) = get_controller_agent(id) {
            return Some(RegisteredAgent::Controller(agent));
        }
        if let Some(agent) = get_react_agent(id) {
            return Some(RegisteredAgent::ReAct(agent));
        }
        let registry = crate::global_resource_registry::agents::global()?;
        let agent = registry.read().await.get_agent(id)?;
        Some(RegisteredAgent::Base(agent))
    }
}
