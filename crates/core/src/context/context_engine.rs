use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::model_context::{ModelContext, SharedProcessor};
use crate::context::context_engine_config::ContextEngineConfig;
use crate::context::processor::base::ContextProcessor;
use crate::context::processor::compressor::{
    CurrentRoundCompressor, CurrentRoundCompressorConfig, DialogueCompressor,
    DialogueCompressorConfig, FullCompactProcessor, FullCompactProcessorConfig,
    MicroCompactProcessor, MicroCompactProcessorConfig, RoundLevelCompressor,
    RoundLevelCompressorConfig,
};
use crate::context::processor::offloader::{
    MessageOffloader, MessageOffloaderConfig, MessageSummaryOffloader,
    MessageSummaryOffloaderConfig, ToolResultBudgetProcessor, ToolResultBudgetProcessorConfig,
};
use crate::context::schema::ProcessorSpec;
use crate::store::checkpoint::SessionSnapshot;
use crate::session::internal::BaseSession;

// ---------------------------------------------------------------------------
// Processor registry (mirrors Java ContextEngine.registerProcessor +
// PROCESSOR_FACTORY_MAP). A global type-name -> factory map; createContext
// resolves each ProcessorSpec through it to instantiate processors onto a
// ModelContext. Binding hosts (Java/JNI) register host-side processors here
// via a JNI-bridge factory; pure-rust callers register rust factories.
// ---------------------------------------------------------------------------

/// Factory: config JSON -> fresh processor instance. The config is
/// serde_json::Value so it crosses the JNI boundary cleanly (Java host
/// serializes its processor-config record to JSON).
pub type ProcessorFactory =
    Arc<dyn Fn(serde_json::Value) -> Box<dyn ContextProcessor + Send> + Send + Sync>;

static PROCESSOR_FACTORY_MAP: OnceLock<Mutex<HashMap<String, ProcessorFactory>>> = OnceLock::new();

fn factory_map() -> &'static Mutex<HashMap<String, ProcessorFactory>> {
    PROCESSOR_FACTORY_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a processor factory under processor_type (mirrors Java
/// ContextEngine.registerProcessor(type, clazz, factory)). Overwrites any
/// prior factory for the same type (Java map-put semantics).
pub fn register_processor(processor_type: &str, factory: ProcessorFactory) {
    let mut map = factory_map()
        .lock()
        .expect("processor factory map poisoned");
    map.insert(processor_type.to_string(), factory);
    log::debug!("register_processor: registered '{}'", processor_type);
}

/// Whether a processor is registered under processor_type. Mirrors the
/// Java getProcessorClass(type) != null already-registered check.
pub fn has_processor(processor_type: &str) -> bool {
    factory_map()
        .lock()
        .expect("processor factory map poisoned")
        .contains_key(processor_type)
}

/// Instantiate a processor from a ProcessorSpec via the registry.
///
/// Public so language bindings (the Python FFI layer) can build a concrete
/// processor instance for a registered type and drive its hooks directly;
/// in-crate callers go through [`ContextEngine`] instead.
pub fn create_processor(spec: &ProcessorSpec) -> Result<Box<dyn ContextProcessor + Send>, BaseError> {
    let factory = {
        let map = factory_map()
            .lock()
            .expect("processor factory map poisoned");
        map.get(&spec.processor_type).cloned().ok_or_else(|| {
            build_error(
                StatusCode::ContextEngineError,
                format!(
                    "create_processor: no processor registered for type '{}'",
                    spec.processor_type
                ),
            )
        })?
    };
    Ok(factory(spec.config.clone()))
}

/// Register all built-in rust processors into the global factory map (mirrors
/// Java `ContextEngine`'s static initializer, `ContextEngine.java:74-89`).
/// Idempotent + override-friendly: each type is registered only if no factory
/// is already registered for it, so a host that registers a custom factory
/// (e.g. a JNI-bridge processor holding a live `Model`) keeps its override.
/// Called from [`ContextEngine::new`].
///
/// The 5 LLM compressors (`CurrentRound`/`Dialogue`/`FullCompact`/`RoundLevel`/
/// `MessageSummaryOffloader`) build their `Model` lazily from the
/// `ModelClientConfig`/`ModelRequestConfig` carried in the deserialized config
/// (at instantiation time inside `Processor::new`, not at registration). When
/// the host supplies no model config they degrade to the no-LLM fallback path
/// (matching Java's null-client behavior). `RoundLevelCompressor`'s `Model`
/// field is `#[serde(skip)]` (`Model` isn't `Deserialize`), so it registers
/// with `model: None` via this factory; a host wanting LLM compression for it
/// registers a custom factory with a live `Arc<Model>`.
fn ensure_default_processors() {
    macro_rules! register_default {
        ($type:expr, $config:ty, $processor:ty) => {
            if !has_processor($type) {
                register_processor(
                    $type,
                    Arc::new(|cfg: serde_json::Value| {
                        let config = serde_json::from_value::<$config>(cfg).unwrap_or_default();
                        Box::new(<$processor>::new(config).unwrap_or_else(|e| {
                            log::warn!(
                                "ensure_default_processors: {} invalid config ({}), using default",
                                $type,
                                e
                            );
                            <$processor>::new(<$config>::default()).unwrap()
                        })) as Box<dyn ContextProcessor + Send>
                    }),
                );
            }
        };
    }
    register_default!(
        "CurrentRoundCompressor",
        CurrentRoundCompressorConfig,
        CurrentRoundCompressor
    );
    register_default!(
        "DialogueCompressor",
        DialogueCompressorConfig,
        DialogueCompressor
    );
    register_default!(
        "FullCompactProcessor",
        FullCompactProcessorConfig,
        FullCompactProcessor
    );
    register_default!(
        "MicroCompactProcessor",
        MicroCompactProcessorConfig,
        MicroCompactProcessor
    );
    register_default!("MessageOffloader", MessageOffloaderConfig, MessageOffloader);
    register_default!(
        "MessageSummaryOffloader",
        MessageSummaryOffloaderConfig,
        MessageSummaryOffloader
    );
    register_default!(
        "ToolResultBudgetProcessor",
        ToolResultBudgetProcessorConfig,
        ToolResultBudgetProcessor
    );
    register_default!(
        "RoundLevelCompressor",
        RoundLevelCompressorConfig,
        RoundLevelCompressor
    );
}

/// Context engine — manages conversation context for agents.
///
/// Responsibilities:
/// - Create per-session ModelContext instances
/// - Save/restore context state (via the session's checkpointer)
/// - Provide context window management
pub struct ContextEngine {
    config: ContextEngineConfig,
    contexts: HashMap<String, ModelContext>,
    /// Specs for processors to attach to each fresh context (mirrors Java
    /// ReActConfig.contextProcessors -> createContext(..., specs)).
    processor_specs: Vec<ProcessorSpec>,
}

impl ContextEngine {
    pub fn new(config: ContextEngineConfig) -> Self {
        ensure_default_processors();
        Self {
            config,
            contexts: HashMap::new(),
            processor_specs: Vec::new(),
        }
    }

    /// Set the processor specs to attach to subsequently-created contexts
    /// (mirrors Java ReActAgent.initContext passing config.getContextProcessors()
    /// into createContext). Callers (e.g. ReActAgent) set this from their
    /// config before the loop runs.
    pub fn set_processor_specs(&mut self, specs: Vec<ProcessorSpec>) {
        self.processor_specs = specs;
    }

    /// Instantiate a processor per registered spec. A spec whose type isn't
    /// registered is skipped with a warning (rather than failing the whole
    /// context creation) - matches Java's defensive behavior when a processor
    /// type is misconfigured.
    fn build_processors(&self) -> Vec<SharedProcessor> {
        let mut procs = Vec::with_capacity(self.processor_specs.len());
        for spec in &self.processor_specs {
            match create_processor(spec) {
                // SharedProcessor is `Arc<tokio::sync::Mutex<...>>` (processor
                // hooks are `async`, the guard is held across `.await`).
                Ok(p) => procs.push(Arc::new(tokio::sync::Mutex::new(p))),
                Err(e) => log::warn!(
                    "build_processors: failed to create '{}': {}",
                    spec.processor_type,
                    e.message()
                ),
            }
        }
        procs
    }

    /// Build a fresh ModelContext for session_id with the registered
    /// processors attached. Centralizes the fresh-creation path used by both
    /// create_context and recover_context.
    fn fresh_context(&self, session_id: &str) -> ModelContext {
        // Pass the full config so get_context_window/compress_context can read
        // window/round/token defaults. Inject the production default counter
        // (EstimateTokenCounter, ÷3) so the counter channel is live instead of
        // degrading token stats to 0.
        let mut ctx = ModelContext::with_config(
            session_id,
            self.config.clone(),
            Some(Arc::new(
                crate::context::token::EstimateTokenCounter,
            )),
        );
        ctx.set_processors(self.build_processors());
        ctx
    }

    /// Create a new context for a session, or return existing one.
    pub fn create_context(&mut self, session_id: &str) -> ModelContext {
        if let Some(ctx) = self.contexts.get(session_id) {
            return ctx.clone();
        }

        let ctx = self.fresh_context(session_id);
        self.contexts.insert(session_id.to_string(), ctx.clone());
        ctx
    }

    /// Get an existing context.
    pub fn get_context(&self, session_id: &str) -> Option<&ModelContext> {
        self.contexts.get(session_id)
    }

    pub(crate) fn get_context_mut(&mut self, session_id: &str) -> Option<&mut ModelContext> {
        self.contexts.get_mut(session_id)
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

        // If the engine already has an in-memory context for this session
        // (same-process reuse), use it as the base — recover only overlays.
        let in_mem_count = self
            .contexts
            .get(session_id)
            .map(|c| c.get_messages().len())
            .unwrap_or(0);
        let mut ctx = self
            .contexts
            .get(session_id)
            .cloned()
            .unwrap_or_else(|| self.fresh_context(session_id));
        log::debug!(
            "recover_context: session={} in_mem_ctx_msgs={} has_cp={}",
            session_id,
            in_mem_count,
            session.checkpointer().is_some()
        );

        let Some(cp) = session.checkpointer() else {
            log::debug!(
                "recover_context: no checkpointer on session {} (fresh)",
                session_id
            );
            self.contexts.insert(session_id.to_string(), ctx.clone());
            return Ok(ctx);
        };

        match cp.recover(session_id).await {
            Ok(Some(snapshot)) => {
                log::debug!(
                    "recover_context: session={} recovered {} messages from checkpointer",
                    session_id,
                    snapshot.messages.len()
                );
                ctx.set_messages(snapshot.messages);
            }
            Ok(None) => {
                log::debug!(
                    "recover_context: session {} (no prior snapshot)",
                    session_id
                );
            }
            Err(e) => {
                return Err(build_error(
                    StatusCode::SessionError,
                    format!(
                        "checkpointer recover failed for session {}: {}",
                        session_id,
                        e.message()
                    ),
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
    ///
    /// This overload takes a concrete `&Session` (the `react_agent` runner
    /// path). The duplexagent react loop holds an `AgentSessionApi` (not a
    /// `Session`); use [`Self::save_contexts_for_agent_session`] for that.
    pub async fn save_contexts(
        &self,
        session: &crate::session::session::Session,
    ) -> Result<(), BaseError> {
        let session_id = session.get_session_id();
        let Some(cp) = session.checkpointer() else {
            log::debug!(
                "save_contexts: no checkpointer on session {} (in-memory only)",
                session_id
            );
            return Ok(());
        };
        self.save_snapshot(session_id, cp).await
    }

    /// `ContextEngine.saveContexts(AgentSessionApi)` overload for the
    /// duplexagent react loop. Mirrors Java `ReactLoop`'s `finally` call
    /// `contextEngine.saveContexts(session, null)` where `session` is the
    /// `AgentSessionApi` held by the loop. Resolves the inner `AgentSession`
    /// (which impls `BaseSession: CheckpointSession`) to recover the session
    /// id + checkpointer, then delegates to [`Self::save_snapshot`].
    ///
    /// **API-gap rationale**: Rust's `save_contexts(&Session)` takes the
    /// concrete `Session` struct (java's `Session` is an interface both
    /// `Session` and `AgentSessionApi` implement); rust `AgentSessionApi`
    /// holds an `Arc<AgentSession>` — a sibling `BaseSession` impl, not a
    /// `Session`. This overload bridges the two without forcing a shared
    /// super-trait, preserving the java single-trunk save path.
    pub async fn save_contexts_for_agent_session(
        &self,
        session: &crate::session::agent_session::AgentSessionApi,
    ) -> Result<(), BaseError> {
        let inner = session.get_inner(); // Arc<AgentSession>
                                         // Clone the session id out of the borrow so `inner` can drop before
                                         // the await (AgentSession::session_id returns a &str into inner).
        let session_id = inner.session_id().to_string();
        let cp = match inner.checkpointer() {
            Some(cp) => cp.clone(),
            None => {
                log::debug!(
                    "save_contexts: no checkpointer on agent session {} (in-memory only)",
                    session_id
                );
                return Ok(());
            }
        };
        drop(inner); // release the borrow on AgentSessionApi's inner Arc
        self.save_snapshot(&session_id, cp).await
    }

    /// Shared save core: build a `SessionSnapshot` from the `ModelContext`
    /// for `session_id` and persist it via `cp.save`. No context → no-op.
    async fn save_snapshot(
        &self,
        session_id: &str,
        cp: crate::store::checkpoint::SharedCheckpointer,
    ) -> Result<(), BaseError> {
        let messages = match self.contexts.get(session_id) {
            Some(ctx) => ctx.get_messages(),
            None => {
                log::debug!(
                    "save_contexts: no context for session {} (nothing to save)",
                    session_id
                );
                return Ok(());
            }
        };
        log::debug!(
            "save_contexts: session={} saving {} messages",
            session_id,
            messages.len()
        );

        let snapshot = SessionSnapshot::from_messages(messages);
        cp.save(session_id, &snapshot).await.map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!(
                    "checkpointer save failed for session {}: {}",
                    session_id,
                    e.message()
                ),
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
            processor_specs: self.processor_specs.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::models::message::BaseMessage;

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

    #[test]
    fn register_and_lookup_processor() {
        use crate::context::processor::base::ContextProcessor;
        use crate::context::schema::ProcessorSpec;
        use std::sync::Arc;

        struct EchoProc;
        impl ContextProcessor for EchoProc {
            fn processor_type(&self) -> &str {
                "EchoProc"
            }
        }
        // Unique type name - the registry is process-global and shared
        // across tests running in parallel.
        let type_name = "test-echo-proc-2c";
        if !has_processor(type_name) {
            register_processor(
                type_name,
                Arc::new(|_cfg| Box::new(EchoProc) as Box<dyn ContextProcessor + Send>),
            );
        }
        assert!(has_processor(type_name));
        let spec = ProcessorSpec::new(type_name, serde_json::Value::Null);
        let proc = create_processor(&spec).expect("create_processor should succeed");
        assert_eq!(proc.processor_type(), "EchoProc");
    }

    #[test]
    fn ensure_default_processors_registers_builtins() {
        // ContextEngine::new triggers ensure_default_processors (idempotent).
        let _engine = ContextEngine::new(ContextEngineConfig::default());
        for ty in [
            "CurrentRoundCompressor",
            "DialogueCompressor",
            "FullCompactProcessor",
            "MicroCompactProcessor",
            "MessageOffloader",
            "MessageSummaryOffloader",
            "ToolResultBudgetProcessor",
            "RoundLevelCompressor",
        ] {
            assert!(
                has_processor(ty),
                "ensure_default_processors should register {}",
                ty
            );
        }
        // A built-in spec with a null config resolves through the factory to a
        // real processor (deserialize Null -> Config::default() -> Processor::new).
        let spec = ProcessorSpec::new("MicroCompactProcessor", serde_json::Value::Null);
        let proc = create_processor(&spec).expect("MicroCompactProcessor should resolve");
        assert_eq!(proc.processor_type(), "MicroCompactProcessor");
    }

    #[test]
    fn create_context_attaches_registered_processors() {
        use crate::context::processor::base::ContextProcessor;
        use crate::context::schema::ProcessorSpec;
        use std::sync::Arc;

        struct TaggingProc;
        impl ContextProcessor for TaggingProc {
            fn processor_type(&self) -> &str {
                "TaggingProc"
            }
        }
        let type_name = "test-tagging-proc-2c";
        if !has_processor(type_name) {
            register_processor(
                type_name,
                Arc::new(|_cfg| Box::new(TaggingProc) as Box<dyn ContextProcessor + Send>),
            );
        }
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        engine.set_processor_specs(vec![ProcessorSpec::new(type_name, serde_json::Value::Null)]);
        let ctx = engine.create_context("s1");
        assert_eq!(ctx.processors().len(), 1);
    }

    #[test]
    fn create_context_skips_unregistered_processor_type() {
        use crate::context::schema::ProcessorSpec;
        let config = ContextEngineConfig::default();
        let mut engine = ContextEngine::new(config);
        engine.set_processor_specs(vec![ProcessorSpec::new(
            "definitely-not-registered-2c",
            serde_json::Value::Null,
        )]);
        let ctx = engine.create_context("s1");
        // Unregistered type -> skipped (warning), 0 processors attached.
        assert_eq!(ctx.processors().len(), 0);
    }

    #[test]
    fn processor_spec_serde_roundtrip() {
        use crate::context::schema::ProcessorSpec;
        let spec = ProcessorSpec::new(
            "MicroCompactProcessor",
            serde_json::json!({"max_messages": 10}),
        );
        let json = serde_json::to_string(&spec).unwrap();
        let back: ProcessorSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(spec, back);
    }
}
