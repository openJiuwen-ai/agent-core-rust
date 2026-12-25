//! Conventional `statusMessage` values for MCP Tasks `working` phase.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages`.
//!
//! All MCP Tasks servers share the same three messages by default. Applications
//! may override them globally via [`McpTaskStatusMessages::configure`] (e.g. at
//! bootstrap). Clients gate working progress on the transition away from the
//! configured queued message.

use std::sync::{OnceLock, RwLock};

struct StatusMessages {
    queued: String,
    active_running: String,
    active_resumed: String,
}

static STATUS_MESSAGES: OnceLock<RwLock<StatusMessages>> = OnceLock::new();

fn messages() -> &'static RwLock<StatusMessages> {
    STATUS_MESSAGES.get_or_init(|| {
        RwLock::new(StatusMessages {
            queued: McpTaskStatusMessages::DEFAULT_QUEUED.to_string(),
            active_running: McpTaskStatusMessages::DEFAULT_ACTIVE_RUNNING.to_string(),
            active_resumed: McpTaskStatusMessages::DEFAULT_ACTIVE_RESUMED.to_string(),
        })
    })
}

/// Conventional `statusMessage` values for MCP Tasks `working` phase.
///
/// Mirrors Java `McpTaskStatusMessages` (final utility class → unit struct of
/// associated functions / constants).
pub struct McpTaskStatusMessages;

impl McpTaskStatusMessages {
    pub const DEFAULT_QUEUED: &'static str = "任务已受理，正在准备执行环境";
    pub const DEFAULT_ACTIVE_RUNNING: &'static str = "任务正在执行中";
    pub const DEFAULT_ACTIVE_RESUMED: &'static str = "已收到用户补充，继续执行任务";

    /// 获取当前排队提示，此状态下抑制工作进度推送。
    pub fn queued_message() -> String {
        messages().read().unwrap().queued.clone()
    }

    /// 获取没有具体进度描述时使用的运行提示。
    pub fn active_running_message() -> String {
        messages().read().unwrap().active_running.clone()
    }

    /// 获取用户补充输入后恢复执行的提示。
    pub fn active_resumed_message() -> String {
        messages().read().unwrap().active_resumed.clone()
    }

    /// Override the shared working-phase messages for all MCP servers.
    ///
    /// Blank values are ignored so partial updates are supported - mirrors Java
    /// `McpTaskStatusMessages.configure`.
    pub fn configure(
        queued: Option<&str>,
        active_running: Option<&str>,
        active_resumed: Option<&str>,
    ) {
        configure(
            queued.unwrap_or_default(),
            active_running.unwrap_or_default(),
            active_resumed.unwrap_or_default(),
        );
    }

    /// Restore the built-in default Chinese messages - mirrors Java `resetToDefaults`.
    pub fn reset_to_defaults() {
        let mut m = messages().write().unwrap();
        m.queued = Self::DEFAULT_QUEUED.to_string();
        m.active_running = Self::DEFAULT_ACTIVE_RUNNING.to_string();
        m.active_resumed = Self::DEFAULT_ACTIVE_RESUMED.to_string();
    }

    /// 判断状态消息是否与当前排队提示完全一致。
    pub fn is_queued(status_message: &str) -> bool {
        messages().read().unwrap().queued == status_message
    }

    /// Whether a `working` task should trigger a working progress event.
    ///
    /// Legacy servers that omit the queued message continue to publish on the
    /// first observation - mirrors Java `shouldPublishWorkingProgress`.
    pub fn should_publish_working_progress(status_message: &str) -> bool {
        !Self::is_queued(status_message)
    }
}

// Java 允许只更新一部分提示。整批在同一个写锁内生效。
fn configure(queued: &str, active_running: &str, active_resumed: &str) {
    let mut m = messages().write().unwrap();
    if !is_java_blank(queued) {
        m.queued = java_trim(queued).into();
    }
    if !is_java_blank(active_running) {
        m.active_running = java_trim(active_running).into();
    }
    if !is_java_blank(active_resumed) {
        m.active_resumed = java_trim(active_resumed).into();
    }
}

/// Java `String.isBlank()` semantics: empty, or all chars are Unicode
/// whitespace (`Character.isWhitespace`).
fn is_java_blank(s: &str) -> bool {
    s.is_empty() || s.chars().all(char::is_whitespace)
}

/// Java `String.trim()` semantics: strip leading/trailing chars <= U+0020.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c| c <= '\u{0020}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn default_queued_gates_progress() {
        let _guard = TEST_LOCK.lock().unwrap();
        McpTaskStatusMessages::reset_to_defaults();
        assert!(McpTaskStatusMessages::is_queued(
            McpTaskStatusMessages::DEFAULT_QUEUED
        ));
        assert!(!McpTaskStatusMessages::should_publish_working_progress(
            McpTaskStatusMessages::DEFAULT_QUEUED
        ));
        assert!(McpTaskStatusMessages::should_publish_working_progress(
            "任务正在执行中"
        ));
    }

    #[test]
    fn configure_overrides() {
        let _guard = TEST_LOCK.lock().unwrap();
        McpTaskStatusMessages::reset_to_defaults();
        McpTaskStatusMessages::configure(Some("queued-custom"), None, None);
        assert_eq!(McpTaskStatusMessages::queued_message(), "queued-custom");
        assert!(!McpTaskStatusMessages::should_publish_working_progress(
            "queued-custom"
        ));
        McpTaskStatusMessages::reset_to_defaults();
    }

    #[test]
    fn configure_uses_java_trim_semantics() {
        let _guard = TEST_LOCK.lock().unwrap();
        McpTaskStatusMessages::reset_to_defaults();
        // ASCII space is trimmed by Java trim().
        McpTaskStatusMessages::configure(Some("  queued-custom  "), None, None);
        assert_eq!(McpTaskStatusMessages::queued_message(), "queued-custom");

        // Unicode whitespace is NOT trimmed by Java trim() (only <= U+0020 is),
        // so the stored value must keep it for exact parity.
        McpTaskStatusMessages::configure(Some("\u{2003}queued-unicode\u{2003}"), None, None);
        assert_eq!(
            McpTaskStatusMessages::queued_message(),
            "\u{2003}queued-unicode\u{2003}"
        );
        McpTaskStatusMessages::reset_to_defaults();
    }
}
