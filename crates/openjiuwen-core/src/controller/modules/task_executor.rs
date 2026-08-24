use async_trait::async_trait;
use futures::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::ControllerOutputChunk;
use crate::session::session::Session;
use crate::single_agent::ability::BaseAbilityManager;

/// Dependencies injected into every TaskExecutor instance.
pub struct TaskExecutorDependencies {
    pub config: ControllerConfig,
    pub ability_manager: Arc<Mutex<BaseAbilityManager>>,
    pub context_engine: Arc<Mutex<ContextEngine>>,
    pub task_manager: Arc<AsyncTaskManager>,
    pub event_queue: Arc<EventQueue>,
}

use tokio::sync::Mutex;

/// TaskExecutor trait — abstract interface for task execution.
///
/// Each task type (nav, pc, etc.) implements this trait to define
/// how tasks are executed, paused, and canceled.
/// Result of a pause-ability check (mirrors java
/// `TaskExecutor.PauseCheckResult` record).
#[derive(Debug, Clone)]
pub struct PauseCheckResult {
    pub can_pause: bool,
    pub reason: String,
}

impl PauseCheckResult {
    pub fn new(can_pause: bool, reason: impl Into<String>) -> Self {
        Self {
            can_pause,
            reason: reason.into(),
        }
    }
}

/// Result of a cancel-ability check (mirrors java
/// `TaskExecutor.CancelCheckResult` record).
#[derive(Debug, Clone)]
pub struct CancelCheckResult {
    pub can_cancel: bool,
    pub reason: String,
}

impl CancelCheckResult {
    pub fn new(can_cancel: bool, reason: impl Into<String>) -> Self {
        Self {
            can_cancel,
            reason: reason.into(),
        }
    }
}

#[async_trait]
pub trait TaskExecutor: Send + Sync {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>>;

    async fn can_pause(&self, task_id: &str, session_id: &str) -> PauseCheckResult;
    async fn pause(&self, task_id: &str, session_id: &str) -> bool;
    async fn can_cancel(&self, task_id: &str, session_id: &str) -> CancelCheckResult;
    async fn cancel(&self, task_id: &str, session_id: &str) -> bool;
}

/// Registry mapping task_type → builder function.
pub struct TaskExecutorRegistry {
    builders: HashMap<
        String,
        Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync>,
    >,
}

impl TaskExecutorRegistry {
    pub fn new() -> Self {
        Self {
            builders: HashMap::new(),
        }
    }

    pub fn add_task_executor(
        &mut self,
        task_type: &str,
        builder: Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync>,
    ) {
        self.builders.insert(task_type.to_string(), builder);
    }

    pub fn remove_task_executor(&mut self, task_type: &str) {
        self.builders.remove(task_type);
    }

    pub fn get_task_executor(
        &self,
        task_type: &str,
        deps: TaskExecutorDependencies,
    ) -> Result<Box<dyn TaskExecutor>, BaseError> {
        match self.builders.get(task_type) {
            Some(builder) => Ok(builder(deps)),
            None => Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("task executor not found for type {}", task_type),
            )),
        }
    }

    pub fn has_executor(&self, task_type: &str) -> bool {
        self.builders.contains_key(task_type)
    }
}
