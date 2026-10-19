//! Duplex-agent UA (user-agent turn atomicity) support. Mirrors Java
//! `com.openjiuwen.core.duplexagent.ua`.

// —— 2026-10-11（C16 门面收窄）：**组内平铺** ——
//
// 子文件一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩ 的目标项，
// 实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原 `pub use` 就地改
// `pub(crate) use`（crate 内旧路径照旧可用）。
pub(crate) mod no_op_ua_commit_listener;
pub(crate) mod session_shared_context_buffer;
pub(crate) mod session_ua_gate;
pub(crate) mod ua_commit_helper;
pub(crate) mod ua_commit_listener;
pub(crate) mod ua_gate_listener;

// —— 组内平铺 ——（目标项只有 `commit_ta_pair` 一个）
pub use ua_commit_helper::commit_ta_pair;

// crate 内沿用（非对外项）
pub(crate) use no_op_ua_commit_listener::NoOpUaCommitListener;
pub(crate) use session_ua_gate::SessionUaGate;
pub(crate) use ua_commit_helper::{
    commit_background_completion_ta_pair, commit_background_completion_ua_pair,
    commit_ua_pair, commit_ua_pair_text, is_checkpoint_persist_enabled,
    set_checkpoint_persist_enabled,
};
pub(crate) use ua_commit_listener::UaCommitListener;
pub(crate) use ua_gate_listener::UaGateListener;
