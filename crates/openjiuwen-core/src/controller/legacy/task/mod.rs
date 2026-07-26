//! Legacy task model. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.task.Task`.

pub mod task;

pub use task::{DependencyType, Task, TaskDependency, TaskInput, TaskResult, TaskStatus};
