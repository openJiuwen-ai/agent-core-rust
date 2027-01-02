//! Conventional `statusMessage` values for MCP Tasks `working` phase.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages`.
//!
//! 静态助手保留进程级配置；双工客户端轮询使用各实例的独立策略。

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
    pub const DEFAULT_QUEUED: &'static str = "QUEUED";
    pub const DEFAULT_ACTIVE_RUNNING: &'static str = "ACTIVE_RUNNING";
    pub const DEFAULT_ACTIVE_RESUMED: &'static str = "ACTIVE_RESUMED";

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

    /// 仅配置静态助手使用的状态消息。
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

    /// 恢复内置状态标识。
    pub fn reset_to_defaults() {
        let mut m = messages().write().unwrap();
        m.queued = Self::DEFAULT_QUEUED.to_string();
        m.active_running = Self::DEFAULT_ACTIVE_RUNNING.to_string();
        m.active_resumed = Self::DEFAULT_ACTIVE_RESUMED.to_string();
    }

    /// 忽略首尾空白和大小写判断排队状态。
    pub fn is_queued(status_message: &str) -> bool {
        messages()
            .read()
            .unwrap()
            .queued
            .eq_ignore_ascii_case(status_message.trim())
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
        assert!(McpTaskStatusMessages::is_queued("  qUeUeD\n"));
        assert!(!McpTaskStatusMessages::should_publish_working_progress(
            McpTaskStatusMessages::DEFAULT_QUEUED
        ));
        assert!(McpTaskStatusMessages::should_publish_working_progress(
            "ACTIVE_RUNNING"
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
