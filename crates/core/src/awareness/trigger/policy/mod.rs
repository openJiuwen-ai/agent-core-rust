//! 权限与观测端口（Java `trigger.policy` 包：`PermissionPolicy` /
//! `TriggerObserver`）。
//!
//! 宿主注入面（design D8）：core 内默认实现
//! （`AllowAllPermissionPolicy` / `NoopTriggerObserver`）随 T16 顶层装配
//! 落地，本批只落端口。
//!
//! Java null 语义的映射：`PermissionPolicy.check(definition, resource, …)`
//! 的前两参可空（定义中途被删 → `definition = None`；非 `Tool` 动作 →
//! `resource = None`）→ `Option<&…>`；`OwnerContext.sessionId`（定义
//! 缺失时 worker 传 null）与 `Decision.reason` → `Option<String>`。
//! 两个端口的方法在 Java 均无可抛的 checked 异常 → 保持 infallible。

use crate::awareness::trigger::model::{
    ResourceRef, TriggerDefinition, TriggerRun, TriggerRunStatus,
};

/// 触发器权限策略端口（Java `PermissionPolicy` interface）。
///
/// worker 在派发前以「定义 + 已授权动作的资源引用 + 属主上下文」问询；
/// 拒绝 → run 直接落 `FAILED`（`denied: …`），不经网关。
pub trait PermissionPolicy: Send + Sync {
    /// 问询一次执行的授权。`definition` / `resource` 可空（见模块文档）。
    fn check(
        &self,
        definition: Option<&TriggerDefinition>,
        resource: Option<&ResourceRef>,
        owner_context: &OwnerContext,
    ) -> Decision;
}

/// 属主上下文（Java `PermissionPolicy.OwnerContext` record）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerContext {
    owner_id: String,
    device_id: String,
    /// Java 可空 String（worker 在定义缺失时传 null）。
    session_id: Option<String>,
}

impl OwnerContext {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(owner_id: &str, device_id: &str, session_id: Option<String>) -> Self {
        Self {
            owner_id: owner_id.to_owned(),
            device_id: device_id.to_owned(),
            session_id,
        }
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }
}

/// 授权决定（Java `PermissionPolicy.Decision` record）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    allowed: bool,
    /// Java 可空 String（`allow()` 为 null；拒绝时为拒绝码）。
    denial_code: Option<String>,
    /// Java 可空 String（补充理由，拒绝时可有可无）。
    reason: Option<String>,
}

impl Decision {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(allowed: bool, denial_code: Option<String>, reason: Option<String>) -> Self {
        Self {
            allowed,
            denial_code,
            reason,
        }
    }

    /// Java `Decision.allow()`。
    pub fn allow() -> Self {
        Self::new(true, None, None)
    }

    /// Java `Decision.deny(denialCode, reason)`——`reason` 可空。
    pub fn deny(denial_code: &str, reason: Option<&str>) -> Self {
        Self::new(
            false,
            Some(denial_code.to_owned()),
            reason.map(str::to_owned),
        )
    }

    pub fn allowed(&self) -> bool {
        self.allowed
    }

    pub fn denial_code(&self) -> Option<&str> {
        self.denial_code.as_deref()
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// 触发器观测端口（Java `TriggerObserver` interface）。
///
/// **事件在持久化之后发**（worker 的顺序保证，design §4.4：崩溃窗口内
/// 事件可能重放——照搬 Java 并在此注明）。
pub trait TriggerObserver: Send + Sync {
    /// 定义创建后。
    fn on_definition_created(&self, definition: &TriggerDefinition);

    /// 定义更新后。
    fn on_definition_updated(&self, definition: &TriggerDefinition);

    /// 未来的 run 创建可观测边界（Java javadoc：MVP 直接在 store 建 run、
    /// 观察者不可见，此钩子尚未被调用——预留）。
    fn on_run_created(&self, run: &TriggerRun);

    /// run 状态迁移后（`previous` 为迁移前状态）。
    fn on_run_status_changed(&self, run: &TriggerRun, previous: TriggerRunStatus);

    /// run 到达终态后。
    fn on_run_finished(&self, run: &TriggerRun);
}
