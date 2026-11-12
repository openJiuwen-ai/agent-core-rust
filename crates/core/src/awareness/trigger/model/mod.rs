//! 条件/动作/定义/运行记录模型（Java `com.openjiuwen.core.awareness.trigger.model`）。

mod action;
mod aggregate_policy;
mod calendar;
mod condition;
mod definition;
mod event;
mod routing;
mod run;

pub use action::{ActionPlanAction, AgentAction, RoutedAction, ToolAction, TriggerAction};
pub use aggregate_policy::{AggregateExecutionPolicy, AggregateStrategy};
pub use calendar::CalendarSchedule;
pub use condition::{SignalExecutionStrategy, SignalOperator, TimeScope, TriggerCondition};
pub use definition::{TriggerDefinition, TriggerDefinitionBuilder, TriggerDefinitionMetadata};
pub use event::{TriggerDeliveryEvent, TriggerEvent};
pub use routing::{
    ActionStep, ExecutionPlanSummary, FallbackReason, IntentSnapshot, ResourceRef, RiskContext,
};
pub use run::{TriggerRun, TriggerRunStatus};
