//! Legacy reasoner sub-tree. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.reasoner`.
//!
//! Two contracts + three concrete impls:
//! - [`IntentDetector`] / [`Planner`] - the reasoner contracts (java interfaces).
//! - [`DefaultIntentDetector`] / [`DefaultPlanner`] - default impls (java
//!   concrete classes; mirrors of Python's `IntentDetector` / `Planner`).
//! - [`AgentReasoner`] - a minimal reasoner composing an `IntentDetector` +
//!   `Planner` + [`ReasonerConfig`] (java `@Data` POJO).

pub mod agent_reasoner;
pub mod default_intent_detector;
pub mod default_planner;
pub mod intent_detector;
pub mod planner;

pub use agent_reasoner::AgentReasoner;
pub use default_intent_detector::DefaultIntentDetector;
pub use default_planner::DefaultPlanner;
pub use intent_detector::IntentDetector;
pub use planner::Planner;
