//! Config of the Proactive Identifier component. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.config.ProactiveIdentifierConfig` -
//! an empty marker config.

/// Empty placeholder proactive-identifier config (Java class body is empty).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProactiveIdentifierConfig;

impl ProactiveIdentifierConfig {
    pub fn new() -> Self {
        Self
    }
}
