pub mod agent_session;
pub mod session_stream_ref_registry;
pub mod task_scoped_agent_session_api;

pub use session_stream_ref_registry::SessionStreamRefRegistry;
pub use task_scoped_agent_session_api::TaskScopedAgentSessionApi;

// First-class re-export: `SessionApi` is the minimal session interface consumed
// by the operator framework and controllers. Mirrors the pattern other modules
// expect (`crate::session::SessionApi`) without forcing callers to reach into
// the `session_api` submodule.
pub use session_api::SessionApi;

pub mod callback;
pub mod checkpointer;
pub mod config;
pub mod constants;
pub mod context_holder;
pub mod interaction;
pub mod internal;
pub mod node_session_api;
pub mod session;
pub mod session_api;
pub mod state;
pub mod state_traits;
pub mod store;
pub mod stream;
pub mod stream_emitter;
pub mod tracer;
pub mod utils;
