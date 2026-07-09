use std::collections::HashMap;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::context_engine::config::ContextEngineConfig;
use crate::context_engine::context::ModelContext;
use crate::session::checkpointer::SessionSnapshot;

/// Context engine — manages conversation context for agents.
///
/// Responsibilities:
/// - Create per-session ModelContext instances
/// - Save/restore context state (via the session's checkpointer)
/// - Provide context window management
pub struct ContextEngine {
    config: ContextEngineConfig,
    contexts: HashMap<String, ModelContext>,
}

impl ContextEngine {
    pub fn new(config: ContextEngineConfig) -> Self {
        Self {
            config,
            contexts: HashMap::new(),
        }
    }

    /// Create a new context for a session, or return existing one.
    pub fn create_context(&mut self, session_id: &str) -> ModelContext {
        if let Some(ctx) = self.contexts.get(session_id) {
            return ctx.clone();
        }

        let ctx = ModelContext::new(session_id, self.config.max_context_message_num);
        self.contexts.insert(session_id.to_string(), ctx.clone());
        ctx
    }

    /// Get an existing context.
    pub fn get_context(&self, session_id: &str) -> Option<&ModelContext> {
        self.contexts.get(session_id)
    }

    /// Write a (possibly mutated) context back into the engine.
    ///
    /// `create_context` returns a clone; ReAct loops mutate that clone locally
    /// (add_message, ...). Call this before `save_contexts` so the engine's
    /// copy reflects the loop's mutations — otherwise `save_contexts` would
    /// persist the stale pre-mutation messages.
    pub fn update_context(&mut self, session_id: &str, context: ModelContext) {
        self.contexts.insert(session_id.to_string(), context);
    }

    /// Recover a session's conversation history from its checkpointer into a
    /// fresh `ModelContext`.
    ///
    /// Called at ReAct loop start: if a prior snapshot exists, its messages
    /// are loaded into the context (bypassing max_messages truncation via
    /// `set_messages`). Returns `None` (and a fresh empty context) when no
    /// prior snapshot exists — a brand-new session.
    pub async fn recover_context(
        &mut self,
        session: &crate::session::session::Session,
    ) -> Result<ModelContext, BaseError> {
        let session_id = session.get_session_id();
        let max = self.config.max_context_message_num;

        // If the engine already has an in-memory context for this session
        // (same-process reuse), use it as the base — recover only overlays.
        let in_mem_count = self.contexts.get(session_id).map(|c| c.get_messages().len()).unwrap_or(0);
        let mut ctx = self.contexts.get(session_id).cloned().unwrap_or_else(|| {
            ModelContext::new(session_id, max)
        });
        log::debug!(
            "recover_context: session={} in_mem_ctx_msgs={} has_cp={}",
            session_id, in_mem_count, session.checkpointer().is_some()
        );

        let Some(cp) = session.checkpointer() else {
            log::debug!("recover_context: no checkpointer on session {} (fresh)", session_id);
            self.contexts.insert(session_id.to_string(), ctx.clone());
            return Ok(ctx);
        };

        match cp.recover(session_id).await {
            Ok(Some(snapshot)) => {
                log::debug!(
                    "recover_context: session={} recovered {} messages from checkpointer",
                    session_id, snapshot.messages.len()
                );
                ctx.set_messages(snapshot.messages);
            }
            Ok(None) => {
                log::debug!("recover_context: session {} (no prior snapshot)", session_id);
            }
            Err(e) => {
                return Err(build_error(
                    StatusCode::SessionError,
                    format!("checkpointer recover failed for session {}: {}", session_id, e.message()),
                ));
            }
        }

        self.contexts.insert(session_id.to_string(), ctx.clone());
        Ok(ctx)
    }

    /// Save context state — persist the session's messages via its checkpointer.
    ///
    /// Mirrors Python `ContextEngine.save_contexts(session)`. Builds a
    /// [`SessionSnapshot`] from the `ModelContext` messages and calls
    /// `checkpointer.save()`. No-op (but logs) if the session has no
    /// checkpointer — in that case contexts stay in-memory only.
    ///
    /// Errors from the checkpointer are returned (not swallowed) so the
    /// ReAct loop can decide whether to continue. A failed save must not
    /// silently drop conversation state.
    pub async fn save_contexts(&self, session: &crate::session::session::Session) -> Result<(), BaseError> {
        let session_id = session.get_session_id();
        let Some(cp) = session.checkpointer() else {
            log::debug!("save_contexts: no checkpointer on session {} (in-memory only)", session_id);
            return Ok(());
        };

        let messages = match self.contexts.get(session_id) {
            Some(ctx) => ctx.get_messages(),
            None => {
                log::debug!("save_contexts: no context for session {} (nothing to save)", session_id);
                return Ok(());
            }
        };
        log::debug!("save_contexts: session={} saving {} messages", session_id, messages.len());

        let snapshot = SessionSnapshot::from_messages(messages);
        cp.save(session_id, &snapshot).await.map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer save failed for session {}: {}", session_id, e.message()),
            )
        })?;
        Ok(())
    }

    /// Clear context for a session.
    pub fn clear_context(&mut self, session_id: &str) {
        self.contexts.remove(session_id);
    }
}

impl Clone for ContextEngine {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            contexts: self.contexts.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::config::ContextEngineConfig;
    use crate::foundation::llm::message::BaseMessage;

    #[test]
    fn context_engine_create_context() {
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        let ctx = engine.create_context("session-1");
        assert_eq!(ctx.session_id(), "session-1");
        assert!(ctx.get_messages().is_empty());
    }

    #[test]
    fn context_engine_create_context_returns_existing() {
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        let ctx1 = engine.create_context("s1");
        let ctx2 = engine.create_context("s1");
        assert_eq!(ctx1.session_id(), ctx2.session_id());
    }

    #[test]
    fn context_engine_clear_context() {
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        engine.create_context("s1");
        engine.clear_context("s1");
        assert!(engine.get_context("s1").is_none());
    }

    #[test]
    fn context_engine_clone() {
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        engine.create_context("s1");
        let cloned = engine.clone();
        assert!(cloned.get_context("s1").is_some());
    }
}
