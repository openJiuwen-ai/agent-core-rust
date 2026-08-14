//! 迁移自 `TaskExecutorRegistryTest.java`。
//!
//! Rust 侧被测对象：`openjiuwen_core::controller::modules::task_executor::TaskExecutorRegistry`。
//! 注册回调签名固定为 `Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor>`，
//! 无法在不改生产代码的前提下对返回的 `Box<dyn TaskExecutor>` 做 `Any` 下转型，
//! 故通过两个测试 executor 的 `can_pause` 返回不同 `reason` 来区分类型，
//! 用数据指针地址比较验证"每次 get 都是新实例"。

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use futures::StreamExt;

use openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig;
use openjiuwen_core::context_engine::engine::ContextEngine;
use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::controller::modules::event_queue::EventQueue;
use openjiuwen_core::controller::modules::task_executor::{
    CancelCheckResult, PauseCheckResult, TaskExecutor, TaskExecutorDependencies,
    TaskExecutorRegistry,
};
use openjiuwen_core::controller::modules::task_manager::AsyncTaskManager;
use openjiuwen_core::controller::schema::controller_output::ControllerOutputChunk;
use openjiuwen_core::session::session::Session;
use openjiuwen_core::single_agent::ability::BaseAbilityManager;

/// 最小可用的 TaskExecutor 依赖（测试用一次性构造）。
fn make_deps() -> TaskExecutorDependencies {
    let config = ControllerConfig::default();
    TaskExecutorDependencies {
        config,
        ability_manager: Arc::new(Mutex::new(BaseAbilityManager::new())),
        context_engine: Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        ))),
        task_manager: Arc::new(AsyncTaskManager::new(ControllerConfig::default())),
        event_queue: Arc::new(EventQueue::new(ControllerConfig::default())),
    }
}

use tokio::sync::Mutex;

/// 简单测试 executor：`can_pause` 返回 reason = "simple"。
struct SimpleTaskExecutor {
    _deps: TaskExecutorDependencies,
}

/// 与 SimpleTaskExecutor 区分：`can_pause` 返回 reason = "trackable"。
struct TrackableTaskExecutor {
    _deps: TaskExecutorDependencies,
}

#[async_trait]
impl TaskExecutor for SimpleTaskExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        _session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        futures::stream::empty::<ControllerOutputChunk>().boxed()
    }

    async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
        PauseCheckResult::new(true, "simple")
    }

    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
        true
    }

    async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
        CancelCheckResult::new(true, "simple")
    }

    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
        true
    }
}

#[async_trait]
impl TaskExecutor for TrackableTaskExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        _session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        futures::stream::empty::<ControllerOutputChunk>().boxed()
    }

    async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
        PauseCheckResult::new(true, "trackable")
    }

    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
        true
    }

    async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
        CancelCheckResult::new(true, "trackable")
    }

    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
        true
    }
}

fn simple_builder() -> Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync> {
    Box::new(|deps| Box::new(SimpleTaskExecutor { _deps: deps }) as Box<dyn TaskExecutor>)
}

fn trackable_builder() -> Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync> {
    Box::new(|deps| Box::new(TrackableTaskExecutor { _deps: deps }) as Box<dyn TaskExecutor>)
}

/// 通过 `can_pause` 的 reason 区分 executor 类型（替代 Java `assertInstanceOf`）。
async fn reason(executor: &Box<dyn TaskExecutor>) -> String {
    executor.can_pause("t", "s").await.reason
}

/// 数据指针地址（用于验证"每次 get 都是新实例"，替代 Java `assertNotSame`）。
fn data_addr(executor: &Box<dyn TaskExecutor>) -> usize {
    &**executor as *const dyn TaskExecutor as *const () as usize
}

#[tokio::test]
async fn test_add_task_executor() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("test_type", simple_builder());
    let executor = registry.get_task_executor("test_type", make_deps()).unwrap();
    assert_eq!(reason(&executor).await, "simple");
}

#[tokio::test]
async fn test_remove_task_executor() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("test_type", simple_builder());
    let executor = registry.get_task_executor("test_type", make_deps()).unwrap();
    assert_eq!(reason(&executor).await, "simple");

    registry.remove_task_executor("test_type");
    let result = registry.get_task_executor("test_type", make_deps());
    assert!(result.is_err());
    assert!(result.err().unwrap().to_string().contains("task executor not found"));
}

#[tokio::test]
async fn test_get_task_executor() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("test_type", simple_builder());
    let executor = registry.get_task_executor("test_type", make_deps()).unwrap();
    assert_eq!(reason(&executor).await, "simple");
}

#[tokio::test]
async fn test_get_unregistered_task_executor() {
    let registry = TaskExecutorRegistry::new();
    let result = registry.get_task_executor("unregistered_type", make_deps());
    let err = result.err().unwrap();
    assert!(
        err.to_string().to_lowercase().contains("task executor not found"),
        "Should raise error for unregistered task type, got: {}",
        err
    );
}

#[tokio::test]
async fn test_multiple_executor_registration() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("type1", simple_builder());
    registry.add_task_executor("type2", trackable_builder());

    let executor1 = registry.get_task_executor("type1", make_deps()).unwrap();
    let executor2 = registry.get_task_executor("type2", make_deps()).unwrap();
    assert_eq!(reason(&executor1).await, "simple");
    assert_eq!(reason(&executor2).await, "trackable");
}

#[tokio::test]
async fn test_executor_instance_per_call() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("test_type", simple_builder());

    let executor1 = registry.get_task_executor("test_type", make_deps()).unwrap();
    let executor2 = registry.get_task_executor("test_type", make_deps()).unwrap();
    let executor3 = registry.get_task_executor("test_type", make_deps()).unwrap();

    // Each call should create a new instance (distinct heap allocations).
    assert_ne!(data_addr(&executor1), data_addr(&executor2));
    assert_ne!(data_addr(&executor2), data_addr(&executor3));
    assert_ne!(data_addr(&executor1), data_addr(&executor3));
}

#[tokio::test]
async fn test_overwrite_executor_registration() {
    let mut registry = TaskExecutorRegistry::new();
    registry.add_task_executor("test_type", simple_builder());
    let executor1 = registry.get_task_executor("test_type", make_deps()).unwrap();
    assert_eq!(reason(&executor1).await, "simple");

    // Overwrite with different type.
    registry.add_task_executor("test_type", trackable_builder());
    let executor2 = registry.get_task_executor("test_type", make_deps()).unwrap();
    assert_eq!(reason(&executor2).await, "trackable");
}

#[tokio::test]
async fn test_remove_non_existent_executor() {
    let mut registry = TaskExecutorRegistry::new();
    // Should not panic / error.
    registry.remove_task_executor("non_existent");
    assert!(true);
}