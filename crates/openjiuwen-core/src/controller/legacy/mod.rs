//! Legacy controller subsystem. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.*`.
//!
//! This subtree ports the pre-modular controller: intent detection, the
//! task-routing [`IntentDetectionController`], the message-queue-backed
//! [`BaseController`], the legacy event/task models, the reasoner components
//! (intent detector / planner), and their configs/constants/utils.
//!
//! It is intentionally separate from the modern [`crate::controller::modules`]
//! controller. The legacy controller is retained for full java-capability
//! parity (the demo/extensions use the modern path, but the legacy capability
//! is sunk in rust regardless).

pub mod base_controller;
pub mod config;
pub mod constants;
pub mod event;
pub mod intent_detection_controller;
pub mod reasoner;
pub mod task;
pub mod utils;

pub use base_controller::{BaseController, GroupRouter, LegacyEventHandler};
pub use event::{
    Event, EventContent, EventContext, EventPriority, EventSource, EventType, SourceType,
};
pub use intent_detection_controller::{
    Intent, IntentDetectionController, IntentType, LegacyIntentDetector, RunningTaskInfo,
    TaskQueue,
};
pub use reasoner::{AgentReasoner, DefaultIntentDetector, DefaultPlanner, IntentDetector, Planner};
pub use task::{DependencyType, Task, TaskDependency, TaskInput, TaskResult, TaskStatus};
