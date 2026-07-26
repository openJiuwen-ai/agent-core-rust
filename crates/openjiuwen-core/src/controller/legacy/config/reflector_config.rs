//! Config of the Reflector component. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.config.ReflectorConfig` - an empty
//! marker config.

/// Empty placeholder reflector config (Java class body is empty).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReflectorConfig;

impl ReflectorConfig {
    pub fn new() -> Self {
        Self
    }
}
