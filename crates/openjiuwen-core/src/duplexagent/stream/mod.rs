//! Duplex-agent stream: fine-grained agent lifecycle events emitted during
//! streaming execution. Mirrors Java `com.openjiuwen.core.duplexagent.stream`.

// —— 2026-10-11（C15 门面收窄）：**组内平铺** ——
//
// 子文件/子目录一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩
// 的目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原
// `pub use` 就地改 `pub(crate) use`（crate 内旧路径照旧可用）。

// **保留** `agent_stream_session_support`（support 面子命名空间，不平铺）：消费方
// 本就按模块别名导入（jni `stream_support`、jiuwen-va
// `agent_stream_session_support::enable_agent_events`）⇒ 保留则相关导入零改动。
pub(crate) mod agent_stream_event;
pub(crate) mod agent_stream_event_emitter;
pub mod agent_stream_session_support;
pub(crate) mod agent_stream_event_type;

// —— 组内平铺 ——
pub use agent_stream_event::AgentStreamEvent;
pub use agent_stream_event_emitter::AgentStreamEventEmitter;
pub use agent_stream_event_type::AgentStreamEventType;
