//! Legacy reasoner sub-module configurations. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.config`.
//!
//! Java models these as lombok `@Data @Builder` POJOs (with `@Builder.Default`
//! initializers) plus three empty marker configs (`PlannerConfig`,
//! `ProactiveIdentifierConfig`, `ReflectorConfig`). Rust uses plain structs
//! with [`Default`] impls matching the Java defaults; callers use struct-update
//! syntax (`IntentDetectionConfig { user_prompt: "..".into(), ..Default::default() }`)
//! as the idiomatic equivalent of the Java builder.

pub mod intent_detection_config;
pub mod planner_config;
pub mod proactive_identifier_config;
pub mod reasoner_config;
pub mod reflector_config;

pub use intent_detection_config::IntentDetectionConfig;
pub use planner_config::PlannerConfig;
pub use proactive_identifier_config::ProactiveIdentifierConfig;
pub use reasoner_config::ReasonerConfig;
pub use reflector_config::ReflectorConfig;
