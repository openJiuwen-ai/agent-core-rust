//! Conventional `statusMessage` values for MCP Tasks `working` phase.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages`.
//!
//! All MCP Tasks servers share the same three messages by default. Applications
//! may override them globally via [`configure`] (e.g. at bootstrap). Clients
//! gate working progress on the transition away from the configured queued
//! message.

use std::sync::{OnceLock, RwLock};

const DEFAULT_QUEUED: &str = "任务已受理，正在准备执行环境";
const DEFAULT_ACTIVE_RUNNING: &str = "任务正在执行中";
const DEFAULT_ACTIVE_RESUMED: &str = "已收到用户补充，继续执行任务";

struct StatusMessages {
    queued: String,
    active_running: String,
    active_resumed: String,
}

static STATUS_MESSAGES: OnceLock<RwLock<StatusMessages>> = OnceLock::new();

fn messages() -> &'static RwLock<StatusMessages> {
    STATUS_MESSAGES.get_or_init(|| {
        RwLock::new(StatusMessages {
            queued: DEFAULT_QUEUED.to_string(),
            active_running: DEFAULT_ACTIVE_RUNNING.to_string(),
            active_resumed: DEFAULT_ACTIVE_RESUMED.to_string(),
        })
    })
}

pub fn queued_message() -> String {
    messages().read().unwrap().queued.clone()
}

pub fn active_running_message() -> String {
    messages().read().unwrap().active_running.clone()
}

pub fn active_resumed_message() -> String {
    messages().read().unwrap().active_resumed.clone()
}

/// Override the shared working-phase messages for all MCP servers.
///
/// Blank values are ignored so partial updates are supported - mirrors Java
/// `McpTaskStatusMessages.configure`.
pub fn configure(queued: Option<&str>, active_running: Option<&str>, active_resumed: Option<&str>) {
    let mut m = messages().write().unwrap();
    if let Some(q) = queued {
        let q = q.trim();
        if !q.is_empty() {
            m.queued = q.to_string();
        }
    }
    if let Some(r) = active_running {
        let r = r.trim();
        if !r.is_empty() {
            m.active_running = r.to_string();
        }
    }
    if let Some(r) = active_resumed {
        let r = r.trim();
        if !r.is_empty() {
            m.active_resumed = r.to_string();
        }
    }
}

/// Restore the built-in default Chinese messages - mirrors Java `resetToDefaults`.
pub fn reset_to_defaults() {
    let mut m = messages().write().unwrap();
    m.queued = DEFAULT_QUEUED.to_string();
    m.active_running = DEFAULT_ACTIVE_RUNNING.to_string();
    m.active_resumed = DEFAULT_ACTIVE_RESUMED.to_string();
}

pub fn is_queued(status_message: &str) -> bool {
    messages().read().unwrap().queued == status_message
}

/// Whether a `working` task should trigger a working progress event.
///
/// Legacy servers that omit the queued message continue to publish on the
/// first observation - mirrors Java `shouldPublishWorkingProgress`.
pub fn should_publish_working_progress(status_message: &str) -> bool {
    !is_queued(status_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_queued_gates_progress() {
        reset_to_defaults();
        assert!(is_queued(DEFAULT_QUEUED));
        assert!(!should_publish_working_progress(DEFAULT_QUEUED));
        assert!(should_publish_working_progress("任务正在执行中"));
    }

    #[test]
    fn configure_overrides() {
        reset_to_defaults();
        configure(Some("queued-custom"), None, None);
        assert_eq!(queued_message(), "queued-custom");
        assert!(!should_publish_working_progress("queued-custom"));
        reset_to_defaults();
    }
}
