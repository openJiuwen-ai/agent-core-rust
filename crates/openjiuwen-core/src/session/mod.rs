// 子模块一律 crate 内可见：外部只走下面的摊平门面（§14），
// crate 内部 `crate::session::xxx::` 深路径不受影响。
pub(crate) mod agent_session;
pub(crate) mod callback;
pub(crate) mod checkpointer;
pub(crate) mod config;
pub(crate) mod constants;
pub(crate) mod context_holder;
pub(crate) mod interaction;
pub(crate) mod internal;
pub(crate) mod node_session_api;
pub(crate) mod session;
pub(crate) mod session_api;
pub(crate) mod session_stream_ref_registry;
pub(crate) mod state;
pub(crate) mod state_traits;
pub(crate) mod store;
pub(crate) mod stream;
pub(crate) mod stream_emitter;
pub(crate) mod task_scoped_agent_session_api;
pub(crate) mod tracer;
pub(crate) mod utils;

// —— 公开门面：session 对外只暴露下列条目（外部消费方 + 签名闭包）——

// 会话构造与实体（session::session 削减为 session::）
pub use self::session::{create_agent_session, Session};

// 流式
pub use stream::{OutputSchema, StreamMode, TraceSchema};

// 配置（Config 为 Session::config()/config_mut() 签名；AgentConfigMeta 为
// Config::agent_config()/set_agent_config()/get_callback_metadata() 签名）
pub use config::{AgentConfigMeta, Config};

// 会话 API（AgentCard 为 session 本地枚举：TaskScoped builder / with_envs_card_modes
// 签名；AgentSession 为 AgentSessionApi::get_inner 返回；TaskScopedAgentSessionApi
// 见 task_scoped_agent_session_api）
pub use agent_session::{AgentCard, AgentSession, AgentSessionApi, TaskScopedAgentSessionApi};

// checkpointer（jni 桥实现 Checkpointer / 调 set_default_checkpointer；
// SharedCheckpointer 为 set_default_checkpointer 参数与 Session::checkpointer 签名）
pub use checkpointer::{
    Checkpointer, SessionSnapshot, SharedCheckpointer, get_default_checkpointer,
    set_default_checkpointer,
};

// interact() 的返回类型
pub use interaction::AgentInterrupt;

// —— 既有摊平（保持不变）——
pub use session_api::SessionApi;
pub use session_stream_ref_registry::SessionStreamRefRegistry;
