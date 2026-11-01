//! 抽象的具体类型接缝：`AgentRef` / `ModelContextRef`，以及 `SessionRef` 的
//! 原路径 re-export（契约本体在 `session::session_ref`）。

// ---------------------------------------------------------------------------
// Abstracted concrete references (C/D-tier seams)
// ---------------------------------------------------------------------------

/// Opaque agent reference. Java holds `Object agent`. Rust holds a trait
/// object the host agent implements; the rail subsystem never reaches into
/// it (it only forwards `fire_callback_event` via [`AgentCallbackFirer`]),
/// so the trait is intentionally near-empty.
pub trait AgentRef: Send + Sync {
    /// Downcast this agent reference to a [`DuplexHostAgent`], or `None` when
    /// the underlying agent is not a duplex host agent. Mirrors Java's
    /// `agent instanceof DuplexHostAgent host ? host : null`. The
    /// background-delegation publisher uses this to resolve the host's
    /// `DuplexControllerApi` from `ctx.agent`.
    ///
    /// 2026-10-10（`E3/C1`）：本方法是 `AgentRef` 上**唯一**让第 4 层
    /// `single_agent` 命名 `crate::duplexagent` 的地方——9 个调用点全在
    /// duplexagent 内（P5 起随 `pub mod duplexagent;` 整模块门控，无需各自 cfg），
    /// 并与 `DuplexHostAgent::as_agent_ref` 互为 Java `instanceof` 的两半。门在
    /// `duplex_agent` feature 之后：关掉这一刀时本方法连同其唯一 override 一起消失，
    /// 本层不再出现 `duplexagent` 的名字。默认开启，因此调用点零改动。
    #[cfg(feature = "duplex_agent")]
    fn as_duplex_host_agent(&self) -> Option<&dyn crate::duplexagent::base::DuplexHostAgent> {
        None
    }

    /// Downcast this agent reference to a [`BaseAgent`], or `None` when the
    /// underlying agent is not a `BaseAgent`. Mirrors Java's
    /// `agent instanceof BaseAgent`. The react loop uses this to resolve the
    /// before-invoke rail surface (`fireBeforeInvoke`) from the `AgentRef` it
    /// receives in `run` / `run_from_pending`.
    fn as_base_agent(&self) -> Option<&dyn crate::agent_base::base_agent::BaseAgent> {
        None
    }

    /// Returns `true` when the underlying agent is a plain controller agent.
    /// Mirrors Java's `agent instanceof ControllerAgent` branch in
    /// `InFlightDelegationRailSupport.resolveControllerConfig`.
    ///
    /// 2026-11-01：原 `as_controller_agent() -> Option<&ControllerAgent>` 会把
    /// `ControllerAgent`（第 4 层实现模块）的名字钉进基础契约，唯一调用点却
    /// 只判 `is_some`——改为布尔判定后，契约为零实现依赖（C02）。
    fn is_controller_agent(&self) -> bool {
        false
    }
}

/// `SessionRef` 契约已下沉 `session::session_ref`（2026-09-30，§5.6）：契约
/// 的 downcast 目标是 session 域类型，归属随目标；rail 侧原路径 re-export，
/// `AgentCallbackContext.session` / 门面 / jni 消费方路径不变。
pub use crate::session::SessionRef;

/// Opaque model-context reference. Java holds `ModelContext context`.
pub trait ModelContextRef: Send + Sync {
    /// Downcast to the concrete [`ModelContext`], or `None` for a foreign
    /// implementation. Same checked-downcast pattern as
    /// [`SessionRef::as_agent_session_api`]: rust has no `instanceof`, so the
    /// concrete type overrides this to return `Some(self)`.
    ///
    /// The JNI bridge needs it to snapshot the transcript into a Java
    /// `ModelContext` for rails that branch on `ctx.getContext()`.
    fn as_model_context(&self) -> Option<&crate::context::model_context::ModelContext> {
        None
    }
}

/// `ModelContext` is a valid model-context reference; the downcast override
/// lets `AgentCallbackContext.context` hold `&ModelContext` through the
/// `&dyn ModelContextRef` hole and still be read back.
impl crate::agent_base::rail::ModelContextRef for crate::context::model_context::ModelContext {
    fn as_model_context(&self) -> Option<&crate::context::model_context::ModelContext> {
        Some(self)
    }
}
