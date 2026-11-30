use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::future::Future;
use std::mem::ManuallyDrop;
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use sha2::{Digest, Sha256};
use openjiuwen_core::plugin::{
    PluginHandle, PluginKind, PluginMeta, PluginStatus, ToolSearchVTable,
    PLUGIN_ABI_VERSION,
};
use crate::host_services::{
    BuiltinPlugin, BuiltinToolSearch, ModelPolicySnapshot, PluginEmbeddingProvider,
    PluginHostServices, CatalogPublicationContext,
};
use crate::net_exec::ExecutorHttpClient;

pub mod engine;
#[cfg(feature = "host-bridge")]
pub mod host_bridge;
pub mod host_services;
pub mod net_exec;
pub mod protocol;

use engine::config::{ToolleryConfig, ToolleryMode};
use engine::docs::{compute_source_hash, SkillManual, ToolManual, VerifiedProxyQuery};
use engine::pipeline::PipelineInputs;
#[cfg(test)]
use engine::runtime::assemble_runtime_with_persistence;
use engine::runtime::{
    assemble_runtime_from_backend, prepare_embedding_backend,
    ToolleryResourceHub, ToolleryResourceSnapshot, ToolleryRuntime,
};
use engine::tool_domains::ToolDomains;
use engine::types::{SkillDescriptor, SkillScope, ToolDescriptor, ToolleryDecision};
use protocol::{
    CapabilityKindWire, CapabilityRefWire, CapabilitySnapshotWire, GeneratedProxyCatalogWire,
    ToolSearchOp, ToolSearchRequest, ToolSearchResponse, ToolleryApplyPlan, ToolleryDiagnostic,
    TOOL_SEARCH_SCHEMA_VERSION,
};

const PLUGIN_NAME: &[u8] = b"toollery\0";
const PLUGIN_VERSION: &[u8] = b"0.1.0\0";
const PROXY_CATALOG_SCHEMA_VERSION: u32 = 1;
const QUERIES_PER_ENTITY: usize = 3;
const GENERATION_RECIPE_VERSION: &str = "proxy-v5";

// Direct synchronous refresh calls have a deadline too; only the Rust
// publication capability can additionally propagate the owning session's cancellation.
fn publication_context() -> CatalogPublicationContext {
    CatalogPublicationContext::new(std::time::Instant::now() + std::time::Duration::from_secs(5), Arc::new(|| false))
}

static TOOL_SEARCH_VTABLE: ToolSearchVTable = ToolSearchVTable {
    tool_search: ext_tool_search,
};

struct EngineState {
    runtime: ManuallyDrop<tokio::runtime::Runtime>,
    sessions: Mutex<HashMap<String, SessionState>>,
    public_http_client: RwLock<Option<ExecutorHttpClient>>,
    catalog_stores: Mutex<HashMap<PathBuf, Arc<SharedCatalogStore>>>,
    host_embedding_provider: RwLock<Option<Arc<dyn PluginEmbeddingProvider>>>,
    #[cfg(any(test, feature = "test-support"))]
    embedding_backend: Option<Arc<dyn engine::index::EmbeddingBackend>>,
}

#[derive(Clone)]
struct SessionState {
    runtime: Option<Arc<ToolleryRuntime>>,
    capabilities: SharedCapabilities,
    catalog_hub: Option<Arc<SessionCatalogHub>>,
    catalog_ready: Arc<AtomicBool>,
    forced_mode_override: Option<ToolleryMode>,
}

type SharedCapabilities = Arc<RwLock<Option<CapabilitySnapshotWire>>>;

struct CapabilityAllowSets<'a> {
    skills: HashSet<&'a str>,
    skill_source_hashes: HashMap<&'a str, String>,
}

impl<'a> CapabilityAllowSets<'a> {
    fn from_snapshot(snapshot: &'a CapabilitySnapshotWire) -> Self {
        Self {
            skills: snapshot.visible_skills.iter().map(String::as_str).collect(),
            skill_source_hashes: snapshot
                .catalog
                .skills
                .iter()
                .map(|skill| (skill.name.as_str(), capability_source_hash(skill)))
                .collect(),
        }
    }

    fn allows_skill(&self, skill: &SkillManual) -> bool {
        self.allows_skill_name(skill)
            && self
                .skill_source_hashes
                .get(skill.skill_name.as_str())
                .is_some_and(|source_hash| source_hash == &skill.source_hash)
            && skill.manual_version == GENERATION_RECIPE_VERSION
    }

    fn allows_skill_name(&self, skill: &SkillManual) -> bool {
        // Skill metadata may name functions dispatched through a registered
        // top-level tool such as `invoke`, rather than top-level tools
        // themselves. Keep those dependencies for best-effort gate closure,
        // but never use them to suppress an otherwise visible skill.
        self.skills.contains(skill.skill_name.as_str())
    }
}

impl EngineState {
    fn new() -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .ok()?;
        Some(Self {
            runtime: ManuallyDrop::new(runtime),
            sessions: Mutex::new(HashMap::new()),
            public_http_client: RwLock::new(None),
            catalog_stores: Mutex::new(HashMap::new()),
            host_embedding_provider: RwLock::new(None),
            #[cfg(any(test, feature = "test-support"))]
            embedding_backend: None,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    fn new_with_embedding_backend(
        backend: Arc<dyn engine::index::EmbeddingBackend>,
    ) -> Option<Self> {
        let mut state = Self::new()?;
        state.embedding_backend = Some(backend);
        Some(state)
    }

    fn catalog_store(&self, persistence_root: &Path) -> Result<Arc<SharedCatalogStore>, String> {
        let mut stores = self
            .catalog_stores
            .lock()
            .map_err(|_| "shared capability catalog registry lock poisoned".to_string())?;
        if let Some(store) = stores.get(persistence_root) {
            return Ok(store.clone());
        }
        let store = Arc::new(SharedCatalogStore::open(persistence_root.to_path_buf())?);
        stores.insert(persistence_root.to_path_buf(), store.clone());
        Ok(store)
    }

    fn bind_host_services(&self, services: &PluginHostServices) -> Result<(), String> {
        let mut client = self
            .public_http_client
            .write()
            .map_err(|_| "toollery public HTTP capability lock poisoned".to_string())?;
        let mut provider = self
            .host_embedding_provider
            .write()
            .map_err(|_| "host embedding provider lock poisoned".to_string())?;
        *client = services.public_http_client();
        *provider = services.embedding();
        Ok(())
    }

    fn handle(&self, input: &str) -> ToolSearchResponse {
        let request: ToolSearchRequest = match serde_json::from_str(input) {
            Ok(request) => request,
            Err(error) => {
                return ToolSearchResponse::error(format!("invalid request JSON: {error}"))
            }
        };
        if request.schema_version != TOOL_SEARCH_SCHEMA_VERSION {
            return ToolSearchResponse::error(format!(
                "unsupported schema_version: {}",
                request.schema_version
            ));
        }
        match request.op {
            ToolSearchOp::InitSession => self.init_session(request),
            ToolSearchOp::RefreshCatalog => self.refresh_catalog(request),
            ToolSearchOp::Decide => self.decide(request),
            ToolSearchOp::SetMode => self.set_mode(request),
            ToolSearchOp::GetMode => self.get_mode(request),
            ToolSearchOp::DropSession => self.drop_session(request),
        }
    }

    fn block_on_runtime_thread<T, Fut, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
    {
        let handle = self.runtime.handle().clone();
        thread::Builder::new()
            .name("toollery-runtime".to_string())
            .spawn(move || Ok(handle.block_on(f())))
            .map_err(|e| format!("failed to spawn toollery runtime thread: {e}"))?
            .join()
            .map_err(|_| "toollery runtime thread panicked".to_string())?
    }

    fn init_session(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        let workspace = request
            .workspace_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let persistence_dir = request
            .persistence_dir
            .clone()
            .unwrap_or_else(|| workspace.clone());
        let sanitized_config = sanitized_config(request.config);
        let config = sanitized_config.config;
        let capabilities = Arc::new(RwLock::new(request.capabilities));
        let catalog_ready = Arc::new(AtomicBool::new(false));
        let mode_override = sanitized_config
            .forced_mode_override
            .or_else(|| request.mode_override.map(Into::into));
        if mode_override == Some(ToolleryMode::Disabled) {
            if let Ok(mut sessions) = self.sessions.lock() {
                sessions.insert(
                    request.session_id,
                    SessionState {
                        runtime: None,
                        capabilities,
                        catalog_hub: None,
                        catalog_ready,
                        forced_mode_override: Some(ToolleryMode::Disabled),
                    },
                );
                return ToolSearchResponse::ok(ToolleryMode::Disabled, None, None);
            }
            return ToolSearchResponse::error("session registry lock poisoned");
        }
        let public_http_client = match self.public_http_client.read() {
            Ok(client) => client.clone(),
            Err(_) => {
                return ToolSearchResponse::error(
                    "toollery public HTTP capability lock poisoned",
                )
            }
        };
        let host_embedding_provider = match self.host_embedding_provider.read() {
            Ok(provider) => provider.clone(),
            Err(_) => return ToolSearchResponse::error("host embedding provider lock poisoned"),
        };

        let backend = {
            #[cfg(any(test, feature = "test-support"))]
            let injected = self.embedding_backend.clone();
            #[cfg(not(any(test, feature = "test-support")))]
            let injected: Option<Arc<dyn engine::index::EmbeddingBackend>> = None;
            match injected {
                Some(backend) => backend,
                None => match prepare_embedding_backend(&config, public_http_client, host_embedding_provider) {
                    Ok(backend) => backend,
                    Err(error) => return ToolSearchResponse::error(error.to_string()),
                },
            }
        };
        let domains = request.tool_domains.unwrap_or_else(ToolDomains::all);
        let catalog_store = match self.catalog_store(&persistence_dir) {
            Ok(store) => store,
            Err(error) => return ToolSearchResponse::error(error),
        };
        let catalog_hub = Arc::new(SessionCatalogHub::new(
            capabilities.clone(),
            domains,
            catalog_store,
        ));
        if let Err(error) = catalog_hub.ensure_metadata_catalog() {
            return ToolSearchResponse::error(error);
        }
        let missing = catalog_hub.visible_missing_capabilities();
        catalog_ready.store(
            catalog_hub
                .visible_missing_metadata_capabilities()
                .is_empty(),
            Ordering::Release,
        );
        let hub: Arc<dyn ToolleryResourceHub> = catalog_hub.clone();

        let runtime = match self.block_on_runtime_thread(move || async move {
            assemble_runtime_from_backend(
                config, hub, workspace, Some(persistence_dir), backend,
            )
        }) {
            Ok(Ok(Some(runtime))) => runtime,
            Ok(Ok(None)) => return ToolSearchResponse::error("toollery runtime not initialized"),
            Ok(Err(error)) => return ToolSearchResponse::error(error.to_string()),
            Err(error) => return ToolSearchResponse::error(error),
        };
        let runtime = Arc::new(runtime);
        if let Some(mode) = mode_override {
            runtime.set_mode_override(Some(mode));
        }
        let mode = runtime.effective_mode();
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(
                request.session_id,
                SessionState {
                    runtime: Some(runtime),
                    capabilities,
                    catalog_hub: Some(catalog_hub),
                    catalog_ready,
                    forced_mode_override: sanitized_config.forced_mode_override,
                },
            );
            ToolSearchResponse::ok(mode, None, None).with_missing_capabilities(missing)
        } else {
            ToolSearchResponse::error("session registry lock poisoned")
        }
    }

    fn refresh_catalog(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        self.refresh_catalog_controlled(request, &publication_context())
    }

    fn refresh_catalog_controlled(&self, request: ToolSearchRequest, control: &CatalogPublicationContext) -> ToolSearchResponse {
        let sessions = match control.acquire("session registry", || self.sessions.try_lock()) {
            Ok(sessions) => sessions,
            Err(error) => return ToolSearchResponse::error(error),
        };
        let state = sessions.get(&request.session_id).cloned();
        drop(sessions);
        let Some(state) = state else { return ToolSearchResponse::error("toollery session not initialized"); };
        let Some(runtime) = state.runtime else { return ToolSearchResponse::ok(ToolleryMode::Disabled, None, None); };
        let Some(catalog_hub) = state.catalog_hub else { return ToolSearchResponse::error("session capability catalog is unavailable"); };
        let Some(generated) = request.generated_proxy_catalog else {
            return ToolSearchResponse::error("refresh_catalog missing generated_proxy_catalog");
        };
        if let Err(error) = catalog_hub.publish_generated_controlled(generated, control) {
            return ToolSearchResponse::error(error);
        }
        let missing = catalog_hub.visible_missing_capabilities();
        state.catalog_ready.store(
            catalog_hub
                .visible_missing_metadata_capabilities()
                .is_empty(),
            Ordering::Release,
        );
        runtime.trigger_catalog_refresh();
        ToolSearchResponse::ok(runtime.effective_mode(), None, None)
            .with_missing_capabilities(missing)
    }

    fn decide(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        let session_id = request.session_id.clone();
        let mut response = self.decide_inner(request);
        // Pinning must not depend on embedding/index readiness. Only metadata
        // authorized by this request's current capability snapshot may be pinned.
        if response.ok && response.mode == protocol::ToolleryModeWire::GateTest {
            if let Ok(state) = self.session_state(&session_id) {
                if let (Some(runtime), Some(snapshot)) = (
                    state.runtime.as_ref(), capabilities_snapshot(&state.capabilities),
                ) {
                    response.always_on_skills = runtime.config.always_on_skills.iter()
                        .filter(|name| snapshot.visible_skills.contains(name)
                            && snapshot.catalog.skills.iter().any(|skill| skill.name == **name))
                        .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                }
            }
        }
        response
    }

    fn decide_inner(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        let Some(query) = request.query else {
            return ToolSearchResponse::error("decide request missing query");
        };
        let state = match self.session_state(&request.session_id) {
            Ok(state) => state,
            Err(response) => return response,
        };
        replace_capabilities_and_refresh_readiness(&state, request.capabilities);
        let Some(runtime) = state.runtime else {
            let diagnostic = disabled_session_diagnostic();
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(ToolleryMode::Disabled, diagnostic);
        };
        let mode = runtime.effective_mode();
        if mode == ToolleryMode::Disabled {
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                vec!["mode_disabled".to_string()],
            ));
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        if capabilities_snapshot(&state.capabilities).is_none() {
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                vec!["capabilities_missing".to_string()],
            ));
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        if !state.catalog_ready.load(Ordering::Acquire) {
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                vec!["proxy_generation_pending".to_string()],
            ));
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        if !runtime.ensure_current_catalog_index() {
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                vec!["index_not_ready".to_string()],
            ));
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        let runtime_for_decision = runtime.clone();
        let decision = match self.block_on_runtime_thread(move || async move {
            let mut decision = runtime_for_decision
                .pipeline
                .run_dry(PipelineInputs { query })
                .await;
            decision.mode = mode;
            decision
        }) {
            Ok(decision) => decision,
            Err(error) => return ToolSearchResponse::error(error),
        };
        if should_skip_toollery_decision(&decision.debug.fallback_reasons) {
            let should_retry_refresh = decision
                .debug
                .fallback_reasons
                .iter()
                .any(|reason| reason == "index_not_ready");
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                decision.debug.fallback_reasons.clone(),
            ));
            log_toollery_diagnostic(&diagnostic);
            if should_retry_refresh {
                runtime.trigger_refresh_retry();
            }
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        if !runtime.ensure_current_catalog_index() {
            let diagnostic = self.runtime.block_on(toollery_diagnostic(
                &runtime,
                vec!["index_not_ready".to_string()],
            ));
            log_toollery_diagnostic(&diagnostic);
            return ToolSearchResponse::ok_with_diagnostic(mode, diagnostic);
        }
        let apply = if mode == ToolleryMode::GateTest {
            let mut skills = derive_gate_skills(&decision);
            filter_gate_skills_by_capabilities(&mut skills, capabilities_snapshot(&state.capabilities).as_ref());
            Some(ToolleryApplyPlan {
                skill_filter: skills.into_iter().collect(),
                active_tools: capabilities_snapshot(&state.capabilities)
                    .map(|capabilities| capabilities.active_tools).unwrap_or_default(),
                restore_after_prompt: true,
            })
        } else {
            None
        };
        let decision = match serde_json::to_value(decision) {
            Ok(value) => value,
            Err(error) => {
                return ToolSearchResponse::error(format!("serialize decision failed: {error}"));
            }
        };
        ToolSearchResponse::ok(mode, Some(decision), apply)
    }

    fn set_mode(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        let state = match self.session_state(&request.session_id) {
            Ok(state) => state,
            Err(response) => return response,
        };
        let mode_override = state
            .forced_mode_override
            .or_else(|| request.mode_override.map(Into::into));
        let Some(runtime) = state.runtime else {
            return ToolSearchResponse::ok(ToolleryMode::Disabled, None, None);
        };
        runtime.set_mode_override(mode_override);
        ToolSearchResponse::ok(runtime.effective_mode(), None, None)
    }

    fn get_mode(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        let state = match self.session_state(&request.session_id) {
            Ok(state) => state,
            Err(response) => return response,
        };
        let Some(runtime) = state.runtime else {
            return ToolSearchResponse::ok(ToolleryMode::Disabled, None, None);
        };
        ToolSearchResponse::ok(runtime.effective_mode(), None, None)
    }

    fn drop_session(&self, request: ToolSearchRequest) -> ToolSearchResponse {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(&request.session_id);
        }
        ToolSearchResponse::ok(ToolleryMode::Disabled, None, None)
    }

    fn session_state(&self, session_id: &str) -> Result<SessionState, ToolSearchResponse> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| ToolSearchResponse::error("session registry lock poisoned"))?;
        sessions
            .get(session_id)
            .cloned()
            .ok_or_else(|| ToolSearchResponse::error("toollery session not initialized"))
    }
}

impl Drop for EngineState {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.clear();
        }
        // Toollery is often owned by an async runtime; normal Runtime::drop can panic there.
        unsafe {
            ManuallyDrop::take(&mut self.runtime).shutdown_background();
        }
    }
}

#[cfg(test)]
mod runtime_bridge_tests {
    use super::EngineState;
    use std::sync::Arc;

    #[tokio::test(flavor = "multi_thread")]
    async fn runtime_bridge_can_run_from_tokio_worker() {
        let state = Arc::new(EngineState::new().expect("toollery runtime should initialize"));
        let value = state
            .block_on_runtime_thread(|| async { 42 })
            .expect("runtime bridge must not panic inside a Tokio worker");

        assert_eq!(value, 42);
        tokio::task::spawn_blocking(move || drop(state))
            .await
            .expect("runtime drop should complete on blocking thread");
    }
}

pub struct ToolleryBuiltin {
    state: EngineState,
}

impl ToolleryBuiltin {
    pub fn new() -> Option<Self> {
        EngineState::new().map(|state| Self { state })
    }
}

impl BuiltinPlugin for ToolleryBuiltin {
    fn name(&self) -> &str {
        "toollery"
    }

    fn kind(&self) -> PluginKind {
        PluginKind::ToolSearch
    }

    fn init(
        &self,
        _session_id: &str,
        _model_policy: &ModelPolicySnapshot,
        _user_data_root: &Path,
    ) -> Result<(), String> {
        Ok(())
    }

    fn bind_host_services(&self, services: &PluginHostServices) -> Result<(), String> {
        self.state.bind_host_services(services)
    }

    fn as_tool_search(&self) -> Option<&dyn BuiltinToolSearch> {
        Some(self)
    }
}

impl BuiltinToolSearch for ToolleryBuiltin {
    fn supports_catalog_publication(&self) -> bool { true }
    fn publish_catalog(&self, query: &str, control: &CatalogPublicationContext) -> Result<String, String> {
        control.check()?;
        let request: ToolSearchRequest = serde_json::from_str(query).map_err(|error| error.to_string())?;
        if request.schema_version != TOOL_SEARCH_SCHEMA_VERSION || request.op != ToolSearchOp::RefreshCatalog {
            return Err("controlled publication requires a current-schema refresh_catalog request".into());
        }
        serde_json::to_string(&self.state.refresh_catalog_controlled(request, control)).map_err(|error| error.to_string())
    }
    fn tool_search(&self, query: &str) -> Result<String, String> {
        serde_json::to_string(&self.state.handle(query))
            .map_err(|error| format!("response serialization failed: {error}"))
    }
}

struct DisabledToolleryBuiltin {
    reason: &'static str,
}

impl BuiltinPlugin for DisabledToolleryBuiltin {
    fn name(&self) -> &str {
        "toollery"
    }

    fn kind(&self) -> PluginKind {
        PluginKind::ToolSearch
    }

    fn init(
        &self,
        _session_id: &str,
        _model_policy: &ModelPolicySnapshot,
        _user_data_root: &Path,
    ) -> Result<(), String> {
        Ok(())
    }

    fn as_tool_search(&self) -> Option<&dyn BuiltinToolSearch> {
        Some(self)
    }
}

impl BuiltinToolSearch for DisabledToolleryBuiltin {
    fn tool_search(&self, _query: &str) -> Result<String, String> {
        serde_json::to_string(&ToolSearchResponse::error(format!(
            "toollery builtin unavailable: {}",
            self.reason
        )))
        .map_err(|error| format!("response serialization failed: {error}"))
    }
}

pub fn create_toollery_builtin() -> Arc<dyn BuiltinPlugin> {
    match ToolleryBuiltin::new() {
        Some(plugin) => Arc::new(plugin),
        None => {
            tracing::warn!("failed to initialize Toollery builtin tokio runtime; builtin disabled");
            Arc::new(DisabledToolleryBuiltin {
                reason: "tokio runtime initialization failed",
            })
        }
    }
}

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn create_toollery_test_builtin() -> Option<Arc<dyn BuiltinPlugin>> {
    struct Backend;
    fn embedding(text: &str) -> Vec<f32> {
        let text = text.to_ascii_lowercase();
        if text.contains("quarterly") || text.contains("bar chart") {
            vec![1.0, 0.0, 0.0]
        } else if text.contains("calendar") || text.contains("itinerary") {
            vec![0.0, 1.0, 0.0]
        } else {
            vec![0.0, 0.0, 1.0]
        }
    }
    #[async_trait::async_trait]
    #[rustfmt::skip]
    impl engine::index::EmbeddingBackend for Backend {
        fn id(&self) -> &str { "test-v1" }
        async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> { Ok(embedding(text)) }
        async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> { Ok(texts.iter().map(|text| embedding(text)).collect()) }
    }
    EngineState::new_with_embedding_backend(Arc::new(Backend))
        .map(|state| Arc::new(ToolleryBuiltin { state }) as Arc<dyn BuiltinPlugin>)
}

fn replace_capabilities_and_refresh_readiness(
    state: &SessionState,
    next: Option<CapabilitySnapshotWire>,
) {
    if let Ok(mut guard) = state.capabilities.write() {
        *guard = next;
    }
    let metadata_changed = state
        .catalog_hub
        .as_ref()
        .and_then(|catalog_hub| catalog_hub.ensure_metadata_catalog().ok())
        .unwrap_or(false);
    if metadata_changed {
        if let Some(runtime) = state.runtime.as_ref() {
            runtime.trigger_catalog_refresh();
        }
    }
    let ready = capabilities_snapshot(&state.capabilities).is_some()
        && state.catalog_hub.as_ref().is_some_and(|catalog_hub| {
            catalog_hub
                .visible_missing_metadata_capabilities()
                .is_empty()
        });
    state.catalog_ready.store(ready, Ordering::Release);
}

fn capabilities_snapshot(capabilities: &SharedCapabilities) -> Option<CapabilitySnapshotWire> {
    capabilities.read().ok().and_then(|guard| guard.clone())
}

fn should_skip_toollery_decision(fallback_reasons: &[String]) -> bool {
    fallback_reasons
        .iter()
        .any(|reason| reason == "index_not_ready" || reason.starts_with("embedding_fallback:"))
}

async fn toollery_diagnostic(
    runtime: &ToolleryRuntime,
    skip_reason: Vec<String>,
) -> ToolleryDiagnostic {
    let tool_manual_count = runtime.resource_hub.list_tool_manuals_for_index().len();
    let skill_manual_count = runtime.resource_hub.list_skill_manuals_for_index().len();
    let skip_reason: Vec<String> = skip_reason
        .into_iter()
        .map(sanitize_diagnostic_reason)
        .collect();
    let refresh = runtime.index_service.refresh_status().await;
    let error_kind = skip_reason.iter().find_map(|reason| {
        if reason == "index_not_ready" {
            Some("index_not_ready".to_string())
        } else if reason.starts_with("embedding_fallback:") {
            Some("embedding_fallback".to_string())
        } else if !reason.is_empty() {
            Some(reason.clone())
        } else {
            None
        }
    });
    ToolleryDiagnostic {
        skip_reason,
        index_ready: runtime.pipeline.index_ready(),
        manual_count: tool_manual_count + skill_manual_count,
        proxy_doc_count: runtime.pipeline.proxy_doc_count().await,
        embedding_auth_configured: runtime
            .config
            .embedding
            .api_key
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        error_kind,
        refresh_in_progress: refresh.in_progress,
        refresh_attempt_count: refresh.attempt_count,
        refresh_trigger: refresh.last_trigger,
        refresh_error_kind: refresh.last_error_kind,
        refresh_error: refresh.last_error,
        refresh_tool_manual_count: refresh.last_tool_manual_count,
        refresh_skill_manual_count: refresh.last_skill_manual_count,
        refresh_candidate_proxy_doc_count: refresh.last_candidate_proxy_doc_count,
        refresh_proxy_doc_count: refresh.last_proxy_doc_count,
        refresh_started_at_ms: refresh.last_started_at_ms,
        refresh_finished_at_ms: refresh.last_finished_at_ms,
    }
}

fn disabled_session_diagnostic() -> ToolleryDiagnostic {
    ToolleryDiagnostic {
        skip_reason: vec!["mode_disabled".to_string()],
        index_ready: false,
        manual_count: 0,
        proxy_doc_count: 0,
        embedding_auth_configured: false,
        error_kind: Some("mode_disabled".to_string()),
        refresh_in_progress: false,
        refresh_attempt_count: 0,
        refresh_trigger: None,
        refresh_error_kind: None,
        refresh_error: None,
        refresh_tool_manual_count: 0,
        refresh_skill_manual_count: 0,
        refresh_candidate_proxy_doc_count: 0,
        refresh_proxy_doc_count: None,
        refresh_started_at_ms: None,
        refresh_finished_at_ms: None,
    }
}

fn sanitize_diagnostic_reason(reason: String) -> String {
    const MAX_REASON_LEN: usize = 512;
    let mut reason = reason.replace('\n', " ").replace('\r', " ");
    for marker in ["api_key", "apikey", "api key", "authorization", "bearer"] {
        reason = replace_ascii_case_insensitive(&reason, marker, "[redacted-field]");
    }
    reason = redact_secret_like_tokens(&reason);
    if reason.len() > MAX_REASON_LEN {
        reason.truncate(MAX_REASON_LEN);
        reason.push_str("...");
    }
    reason
}

fn replace_ascii_case_insensitive(input: &str, needle: &str, replacement: &str) -> String {
    let lower_input = input.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(offset) = lower_input[cursor..].find(&lower_needle) {
        let start = cursor + offset;
        output.push_str(&input[cursor..start]);
        output.push_str(replacement);
        cursor = start + needle.len();
    }
    output.push_str(&input[cursor..]);
    output
}

fn redact_secret_like_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        if starts_with_secret_prefix(bytes, cursor) {
            output.push_str("[redacted-secret]");
            cursor += 3;
            while cursor < bytes.len() && is_secret_token_byte(bytes[cursor]) {
                cursor += 1;
            }
        } else {
            let ch = input[cursor..]
                .chars()
                .next()
                .expect("cursor should stay on a char boundary");
            output.push(ch);
            cursor += ch.len_utf8();
        }
    }
    output
}

fn starts_with_secret_prefix(bytes: &[u8], cursor: usize) -> bool {
    cursor + 3 <= bytes.len()
        && bytes[cursor].eq_ignore_ascii_case(&b's')
        && bytes[cursor + 1].eq_ignore_ascii_case(&b'k')
        && bytes[cursor + 2] == b'-'
        && (cursor == 0 || !is_secret_token_byte(bytes[cursor - 1]))
}

fn is_secret_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn log_toollery_diagnostic(diagnostic: &ToolleryDiagnostic) {
    tracing::warn!(
        skip_reason = ?diagnostic.skip_reason,
        index_ready = diagnostic.index_ready,
        manual_count = diagnostic.manual_count,
        proxy_doc_count = diagnostic.proxy_doc_count,
        embedding_auth_configured = diagnostic.embedding_auth_configured,
        error_kind = diagnostic.error_kind.as_deref().unwrap_or("none"),
        refresh_in_progress = diagnostic.refresh_in_progress,
        refresh_attempt_count = diagnostic.refresh_attempt_count,
        refresh_trigger = diagnostic.refresh_trigger.as_deref().unwrap_or("none"),
        refresh_error_kind = diagnostic.refresh_error_kind.as_deref().unwrap_or("none"),
        refresh_error = diagnostic.refresh_error.as_deref().unwrap_or("none"),
        refresh_candidate_proxy_doc_count = diagnostic.refresh_candidate_proxy_doc_count,
        "toollery decision skipped"
    );
}

struct SanitizedToolleryConfig {
    config: ToolleryConfig,
    forced_mode_override: Option<ToolleryMode>,
}

fn sanitized_config(config: Option<ToolleryConfig>) -> SanitizedToolleryConfig {
    let mut config = config.unwrap_or_default();
    let mut forced_mode_override = None;
    if config.mode == ToolleryMode::Disabled {
        config.mode = ToolleryMode::DryRun;
        forced_mode_override = Some(ToolleryMode::Disabled);
    }
    if config.embedding.kind == engine::config::EmbeddingBackendKind::Remote
        && (config.embedding.base_url.trim().is_empty()
            || config
                .embedding
                .api_key
                .as_deref()
                .map_or(true, |key| key.trim().is_empty()))
    {
        config.embedding.api_key = None;
        forced_mode_override = Some(ToolleryMode::Disabled);
    }
    SanitizedToolleryConfig {
        config,
        forced_mode_override,
    }
}

#[derive(Clone, Default, serde::Serialize)]
struct SessionCatalogData {
    tool_manuals: Vec<ToolManual>,
    skill_manuals: Vec<SkillManual>,
    #[serde(skip)]
    obsolete_tools_on_disk: bool,
}

const INVALID_CATALOG_REVISION: u64 = u64::MAX;

fn catalog_content_revision(data: &SessionCatalogData) -> Result<u64, String> {
    let serialized = serde_json::to_vec(data)
        .map_err(|error| format!("failed to fingerprint shared proxy catalog: {error}"))?;
    let digest = Sha256::digest(serialized);
    let mut prefix = [0_u8; std::mem::size_of::<u64>()];
    prefix.copy_from_slice(&digest[..std::mem::size_of::<u64>()]);
    let revision = u64::from_be_bytes(prefix);
    Ok(if revision == INVALID_CATALOG_REVISION {
        INVALID_CATALOG_REVISION - 1
    } else {
        revision
    })
}

#[rustfmt::skip]
fn read_shared_catalog(root: &Path) -> Result<SessionCatalogData, String> {
    match engine::persistence::read_proxy_catalog(&engine::persistence::proxy_catalog_path(root))
        .map_err(|error| format!("failed to read shared proxy catalog: {error}"))?
    {
        None => Ok(SessionCatalogData::default()),
        Some(catalog) if catalog.schema_version != PROXY_CATALOG_SCHEMA_VERSION =>
            Err(format!("unsupported shared proxy catalog schema_version: {}", catalog.schema_version)),
        Some(catalog) if catalog.generation_recipe_version != GENERATION_RECIPE_VERSION => Ok(SessionCatalogData::default()),
        Some(catalog) => Ok(SessionCatalogData {
            obsolete_tools_on_disk: !catalog.tool_manuals.is_empty(),
            tool_manuals: Vec::new(), skill_manuals: catalog.skill_manuals,
        }),
    }
}

/// Generated capability assets shared by every session using the same
/// persistence root.
struct SharedCatalogStore {
    persistence_root: PathBuf,
    data: RwLock<SessionCatalogData>,
    index_refresh_lock: Arc<tokio::sync::Mutex<()>>,
    indexes: Mutex<HashMap<String, Arc<engine::index::ToolleryIndexService>>>,
}

impl SharedCatalogStore {
    fn open(persistence_root: PathBuf) -> Result<Self, String> {
        let data = read_shared_catalog(&persistence_root)?;
        Ok(Self {
            persistence_root,
            data: RwLock::new(data),
            index_refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            indexes: Mutex::new(HashMap::new()),
        })
    }

    fn index_service(
        &self,
        backend: Arc<dyn engine::index::EmbeddingBackend>,
    ) -> anyhow::Result<Arc<engine::index::ToolleryIndexService>> {
        let backend_id = backend.id().to_string();
        let runtime_cache_key = backend.runtime_cache_key();
        let mut indexes = self
            .indexes
            .lock()
            .map_err(|_| anyhow::anyhow!("shared embedding index registry lock poisoned"))?;
        Ok(indexes
            .entry(runtime_cache_key)
            .or_insert_with(|| {
                Arc::new(engine::index::ToolleryIndexService::new(
                    backend,
                    Box::new(engine::backends::flat_index::FlatVectorIndex::new(
                        &backend_id,
                    )),
                ))
            })
            .clone())
    }

    fn snapshot(&self) -> Result<SessionCatalogData, String> {
        self.data
            .read()
            .map(|data| data.clone())
            .map_err(|_| "shared capability catalog lock poisoned".to_string())
    }

    #[cfg(test)]
    fn merge_and_publish(&self, tools: Vec<ToolManual>, skills: Vec<SkillManual>) -> Result<(), String> {
        self.merge_and_publish_controlled(tools, skills, &publication_context())
    }

    fn merge_and_publish_controlled(
        &self, tool_manuals: Vec<ToolManual>, skill_manuals: Vec<SkillManual>, control: &CatalogPublicationContext,
    ) -> Result<(), String> {
        let _persistence_guard = control.wait(|| engine::persistence::try_lock_persistence(&self.persistence_root)
            .map_err(|error| format!("failed to lock shared proxy catalog: {error}")))?;
        let mut data = control.acquire("shared capability catalog", || self.data.try_write())?;
        let mut next = read_shared_catalog(&self.persistence_root)?;
        control.check()?;
        for manual in tool_manuals {
            upsert_tool_manual(&mut next.tool_manuals, manual);
        }
        for manual in skill_manuals {
            upsert_skill_manual(&mut next.skill_manuals, manual);
        }
        let path = engine::persistence::proxy_catalog_path(&self.persistence_root);
        let persisted = engine::persistence::PersistedProxyCatalog {
            schema_version: PROXY_CATALOG_SCHEMA_VERSION,
            generation_recipe_version: GENERATION_RECIPE_VERSION.to_string(),
            tool_manuals: next.tool_manuals.clone(),
            skill_manuals: next.skill_manuals.clone(),
        };
        engine::persistence::write_proxy_catalog_controlled(&path, &persisted, control)
            .map_err(|error| format!("failed to persist shared proxy catalog: {error}"))?;
        *data = next;
        Ok(())
    }

    fn merge_metadata_if_absent(
        &self,
        tool_manuals: Vec<ToolManual>,
        skill_manuals: Vec<SkillManual>,
        control: Option<&CatalogPublicationContext>,
    ) -> Result<bool, String> {
        if let Some(control) = control { control.check()?; }
        let Some(_persistence_guard) =
            engine::persistence::try_lock_persistence(&self.persistence_root)
                .map_err(|error| format!("failed to lock shared proxy catalog: {error}"))?
        else {
            return Ok(false);
        };
        let mut data = match control {
            Some(control) => control.acquire("shared capability catalog", || self.data.try_write())?,
            None => self.data.write().map_err(|_| "shared capability catalog lock poisoned".to_string())?,
        };
        let mut next = read_shared_catalog(&self.persistence_root)?;
        let mut changed = next.obsolete_tools_on_disk;
        for manual in tool_manuals {
            let exists = next.tool_manuals.iter().any(|existing| {
                existing.tool_name == manual.tool_name
                    && existing.source_hash == manual.source_hash
                    && existing.manual_version == manual.manual_version
            });
            if !exists {
                upsert_tool_manual(&mut next.tool_manuals, manual);
                changed = true;
            }
        }
        for manual in skill_manuals {
            let exists = next.skill_manuals.iter().any(|existing| {
                existing.skill_name == manual.skill_name
                    && existing.source_hash == manual.source_hash
                    && existing.manual_version == manual.manual_version
            });
            if !exists {
                upsert_skill_manual(&mut next.skill_manuals, manual);
                changed = true;
            }
        }
        if changed {
            let path = engine::persistence::proxy_catalog_path(&self.persistence_root);
            let persisted = engine::persistence::PersistedProxyCatalog {
                schema_version: PROXY_CATALOG_SCHEMA_VERSION,
                generation_recipe_version: GENERATION_RECIPE_VERSION.to_string(),
                tool_manuals: next.tool_manuals.clone(),
                skill_manuals: next.skill_manuals.clone(),
            };
            match control {
                Some(control) => engine::persistence::write_proxy_catalog_controlled(&path, &persisted, control),
                None => engine::persistence::write_proxy_catalog(&path, &persisted),
            }.map_err(|error| format!("failed to persist shared proxy catalog: {error}"))?;
        }
        *data = next;
        Ok(changed)
    }

    fn revision(&self) -> u64 {
        read_shared_catalog(&self.persistence_root)
            .and_then(|data| catalog_content_revision(&data))
            .unwrap_or(INVALID_CATALOG_REVISION)
    }

    fn index_snapshot(&self) -> Result<ToolleryResourceSnapshot, String> {
        let next = read_shared_catalog(&self.persistence_root)?;
        let catalog_revision = catalog_content_revision(&next)?;
        let mut data = self
            .data
            .write()
            .map_err(|_| "shared capability catalog lock poisoned".to_string())?;
        *data = next;
        Ok(ToolleryResourceSnapshot {
            tool_manuals: data.tool_manuals.clone(),
            skill_manuals: data.skill_manuals.clone(),
            catalog_revision,
        })
    }
}

/// Session view over the shared generated capability asset store. Fixed
/// manuals are intentionally not consulted on this production path.
struct SessionCatalogHub {
    capabilities: SharedCapabilities,
    store: Arc<SharedCatalogStore>,
}

impl SessionCatalogHub {
    fn new(
        capabilities: SharedCapabilities,
        _tool_domains: ToolDomains,
        store: Arc<SharedCatalogStore>,
    ) -> Self {
        Self {
            capabilities,
            store,
        }
    }

    #[cfg(test)]
    fn missing_capabilities(&self) -> Vec<CapabilityRefWire> {
        let Some(capabilities) = capabilities_snapshot(&self.capabilities) else {
            return Vec::new();
        };
        self.missing_from_snapshot(&capabilities, false, true)
    }

    fn visible_missing_capabilities(&self) -> Vec<CapabilityRefWire> {
        let Some(capabilities) = capabilities_snapshot(&self.capabilities) else {
            return Vec::new();
        };
        self.missing_from_snapshot(&capabilities, true, true)
    }

    fn visible_missing_metadata_capabilities(&self) -> Vec<CapabilityRefWire> {
        let Some(capabilities) = capabilities_snapshot(&self.capabilities) else {
            return Vec::new();
        };
        self.missing_from_snapshot(&capabilities, true, false)
    }

    fn missing_from_snapshot(
        &self,
        capabilities: &CapabilitySnapshotWire,
        visible_only: bool,
        require_provider_queries: bool,
    ) -> Vec<CapabilityRefWire> {
        let Ok(data) = self.store.snapshot() else {
            return capability_refs(capabilities, visible_only);
        };
        let visible_skills: HashSet<&str> = capabilities
            .visible_skills
            .iter()
            .map(String::as_str)
            .collect();
        let mut missing = Vec::new();
        for skill in &capabilities.catalog.skills {
            if visible_only && !visible_skills.contains(skill.name.as_str()) {
                continue;
            }
            let source_hash = capability_source_hash(skill);
            if !data.skill_manuals.iter().any(|manual| {
                manual.skill_name == skill.name
                    && manual.source_hash == source_hash
                    && manual.manual_version == GENERATION_RECIPE_VERSION
                    && (!require_provider_queries
                        || has_provider_generated_queries(&manual.verified_proxy_queries))
            }) {
                missing.push(CapabilityRefWire {
                    entity_kind: CapabilityKindWire::Skill,
                    entity_name: skill.name.clone(),
                });
            }
        }
        missing
    }

    fn ensure_metadata_catalog(&self) -> Result<bool, String> {
        let Some(capabilities) = capabilities_snapshot(&self.capabilities) else { return Ok(false); };
        self.publish_metadata(&capabilities, None)
    }

    fn publish_metadata(&self, capabilities: &CapabilitySnapshotWire, control: Option<&CatalogPublicationContext>) -> Result<bool, String> {
        let skills: Vec<_> = capabilities.catalog.skills.iter()
            .map(|skill| metadata_skill_manual(skill, capability_source_hash(skill))).collect();
        self.store.merge_metadata_if_absent(Vec::new(), skills, control)
    }

    #[cfg(test)]
    fn publish_generated(&self, generated: GeneratedProxyCatalogWire) -> Result<(), String> {
        self.publish_generated_controlled(generated, &publication_context())
    }

    fn publish_generated_controlled(&self, generated: GeneratedProxyCatalogWire, control: &CatalogPublicationContext) -> Result<(), String> {
        let capabilities = control.acquire("session capability snapshot", || self.capabilities.try_read())?
            .clone().ok_or_else(|| "session capability snapshot is missing".to_string())?;
        if generated.capability_fingerprint != capabilities.capability_fingerprint {
            return Err(
                "generated proxy catalog fingerprint does not match session capabilities"
                    .to_string(),
            );
        }

        let mut generated_by_key = HashMap::new();
        for entity in generated.entities {
            let key = (entity.entity_kind, entity.entity_name.clone());
            if generated_by_key.insert(key, entity.queries).is_some() {
                return Err("generated proxy catalog contains a duplicate entity".to_string());
            }
        }

        if generated.metadata_only {
            if generated_by_key.values().any(|queries| !queries.is_empty()) {
                return Err(
                    "metadata-only proxy catalog must not contain generated queries".to_string(),
                );
            }
            let known: HashSet<_> = capability_refs(&capabilities, false).into_iter()
                .map(|capability| (capability.entity_kind, capability.entity_name)).collect();
            let contains_unknown = generated_by_key.keys().any(|key| !known.contains(key));
            if contains_unknown {
                return Err(
                    "generated proxy catalog contains entities absent from session capabilities"
                        .to_string(),
                );
            }
            self.publish_metadata(&capabilities, Some(control))?;
            return Ok(());
        }

        let mut skill_manuals = Vec::new();
        for skill in &capabilities.catalog.skills {
            let Some(queries) =
                generated_by_key.remove(&(CapabilityKindWire::Skill, skill.name.clone()))
            else {
                continue;
            };
            let source_hash = capability_source_hash(skill);
            let manual = SkillManual {
                skill_name: skill.name.clone(),
                description: skill.description.clone(),
                when_to_use: skill.when_to_use.clone(),
                triggers: skill.triggers.clone(),
                runs_on: skill.runs_on.clone(),
                depends_on_tools: skill.depends_on_tools.clone(),
                scope: skill_scope(&skill.runs_on),
                verified_proxy_queries: verified_queries(
                    "skill",
                    &skill.name,
                    &source_hash,
                    queries,
                )?,
                manual_version: GENERATION_RECIPE_VERSION.to_string(),
                source_hash,
            };
            skill_manuals.push(manual);
        }
        if !generated_by_key.is_empty() {
            return Err(
                "generated proxy catalog contains entities absent from session capabilities"
                    .to_string(),
            );
        }

        self.store.merge_and_publish_controlled(Vec::new(), skill_manuals, control)
    }
}

impl ToolleryResourceHub for SessionCatalogHub {
    fn list_tool_descriptors(&self) -> Vec<ToolDescriptor> {
        Vec::new()
    }

    fn list_skill_descriptors(&self) -> Vec<SkillDescriptor> {
        let capabilities = capabilities_snapshot(&self.capabilities);
        let allow = capabilities
            .as_ref()
            .map(CapabilityAllowSets::from_snapshot);
        self.store
            .data
            .read()
            .map(|data| {
                data.skill_manuals
                    .iter()
                    .filter(|manual| {
                        allow
                            .as_ref()
                            .is_none_or(|allow| allow.allows_skill(manual))
                    })
                    .cloned()
                    .map(skill_descriptor_from_manual)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn list_tool_manuals_for_index(&self) -> Vec<ToolManual> {
        Vec::new()
    }

    fn list_skill_manuals_for_index(&self) -> Vec<SkillManual> {
        self.store
            .data
            .read()
            .map(|data| data.skill_manuals.clone())
            .unwrap_or_default()
    }

    fn index_snapshot(&self) -> Result<ToolleryResourceSnapshot, String> {
        self.store.index_snapshot()
    }

    fn catalog_revision(&self) -> u64 {
        self.store.revision()
    }

    fn index_refresh_lock(&self) -> Option<Arc<tokio::sync::Mutex<()>>> {
        Some(self.store.index_refresh_lock.clone())
    }

    fn shared_index_service(
        &self,
        backend: Arc<dyn engine::index::EmbeddingBackend>,
    ) -> anyhow::Result<Arc<engine::index::ToolleryIndexService>> {
        self.store.index_service(backend)
    }

    fn tool_domains_snapshot(&self) -> ToolDomains {
        // The session capability snapshot is already the post-gating active
        // surface. Do not re-interpret tool names through Toollery's legacy
        // built-in-domain table, which would drop app-defined tools.
        ToolDomains::all()
    }
}

fn capability_refs(
    capabilities: &CapabilitySnapshotWire,
    visible_only: bool,
) -> Vec<CapabilityRefWire> {
    let visible_skills: HashSet<&str> = capabilities
        .visible_skills
        .iter()
        .map(String::as_str)
        .collect();
    capabilities
        .catalog
        .skills
        .iter()
        .filter(|skill| !visible_only || visible_skills.contains(skill.name.as_str()))
        .map(|skill| CapabilityRefWire {
            entity_kind: CapabilityKindWire::Skill,
            entity_name: skill.name.clone(),
        })
        .collect()
}

fn capability_source_hash<T: serde::Serialize>(capability: &T) -> String {
    serde_json::to_vec(capability)
        .map(|bytes| compute_source_hash(&bytes))
        .unwrap_or_default()
}

fn has_provider_generated_queries(queries: &[VerifiedProxyQuery]) -> bool {
    queries
        .iter()
        .any(|query| query.passed_round_trip && !query.proxy_id.ends_with(":metadata"))
}

fn metadata_proxy_query(
    kind: &str,
    name: &str,
    source_hash: &str,
    slot: &str,
    text: String,
) -> VerifiedProxyQuery {
    const MAX_METADATA_PROXY_CHARS: usize = 4096;
    let query_text = text.chars().take(MAX_METADATA_PROXY_CHARS).collect();
    VerifiedProxyQuery {
        proxy_id: format!("{kind}:{name}:{GENERATION_RECIPE_VERSION}:{source_hash}:{slot}:metadata"),
        query_text,
        verification_score: 1.0,
        passed_round_trip: true,
    }
}

fn semantic_summary(name: &str, description: &str) -> String {
    let description = description.trim();
    if description.is_empty() {
        name.to_string()
    } else {
        format!("{name}: {description}")
    }
}

fn metadata_queries<'a>(kind: &str, name: &str, description: &str, source_hash: &str, extra: impl IntoIterator<Item = (String, &'a str)>) -> Vec<VerifiedProxyQuery> {
    let mut queries = vec![metadata_proxy_query(kind, name, source_hash, "summary", semantic_summary(name, description))];
    queries.extend(extra.into_iter().filter_map(|(slot, text)| {
        let text = text.trim();
        (!text.is_empty()).then(|| metadata_proxy_query(kind, name, source_hash, &slot, text.to_string()))
    }));
    queries
}

fn metadata_skill_manual(skill: &protocol::SkillCapabilityWire, source_hash: String) -> SkillManual {
    let extra = skill.when_to_use.as_deref().map(|text| ("when-to-use".to_string(), text)).into_iter()
        .chain(skill.triggers.iter().map(String::as_str).map(str::trim).filter(|text| !text.is_empty())
            .enumerate().map(|(index, text)| (format!("trigger-{index}"), text)));
    SkillManual {
        skill_name: skill.name.clone(),
        description: skill.description.clone(),
        when_to_use: skill.when_to_use.clone(),
        triggers: skill.triggers.clone(),
        runs_on: skill.runs_on.clone(),
        depends_on_tools: skill.depends_on_tools.clone(),
        scope: skill_scope(&skill.runs_on),
        verified_proxy_queries: metadata_queries("skill", &skill.name, &skill.description, &source_hash, extra),
        manual_version: GENERATION_RECIPE_VERSION.to_string(),
        source_hash,
    }
}

fn upsert_tool_manual(manuals: &mut Vec<ToolManual>, manual: ToolManual) {
    manuals.retain(|existing| {
        existing.tool_name != manual.tool_name
            || existing.source_hash != manual.source_hash
            || existing.manual_version != manual.manual_version
    });
    manuals.push(manual);
    manuals.sort_by(|left, right| {
        left.tool_name
            .cmp(&right.tool_name)
            .then_with(|| left.source_hash.cmp(&right.source_hash))
            .then_with(|| left.manual_version.cmp(&right.manual_version))
    });
}

fn upsert_skill_manual(manuals: &mut Vec<SkillManual>, manual: SkillManual) {
    manuals.retain(|existing| {
        existing.skill_name != manual.skill_name
            || existing.source_hash != manual.source_hash
            || existing.manual_version != manual.manual_version
    });
    manuals.push(manual);
    manuals.sort_by(|left, right| {
        left.skill_name
            .cmp(&right.skill_name)
            .then_with(|| left.source_hash.cmp(&right.source_hash))
            .then_with(|| left.manual_version.cmp(&right.manual_version))
    });
}

fn verified_queries(
    kind: &str,
    name: &str,
    source_hash: &str,
    queries: Vec<String>,
) -> Result<Vec<VerifiedProxyQuery>, String> {
    let mut seen = HashSet::new();
    let queries = queries
        .into_iter()
        .map(|query| query.trim().to_string())
        .filter(|query| !query.is_empty())
        .filter(|query| seen.insert(query.to_lowercase()))
        .collect::<Vec<_>>();
    if queries.len() != QUERIES_PER_ENTITY {
        return Err(format!(
            "generated proxy query count out of range for {kind}:{name}: {}",
            queries.len()
        ));
    }
    Ok(queries
        .into_iter()
        .enumerate()
        .map(|(index, query_text)| VerifiedProxyQuery {
            proxy_id: format!("{kind}:{name}:{GENERATION_RECIPE_VERSION}:{source_hash}:q{index}"),
            query_text,
            verification_score: 1.0,
            passed_round_trip: true,
        })
        .collect())
}

fn skill_scope(runs_on: &[String]) -> SkillScope {
    if runs_on.iter().any(|value| value == "cloud") {
        SkillScope::Cloud
    } else if runs_on.is_empty() {
        SkillScope::Unknown
    } else {
        SkillScope::Local
    }
}

#[cfg(test)]
struct ManualResourceHub {
    manuals_dir: PathBuf,
    tool_domains: ToolDomains,
    capabilities: SharedCapabilities,
}

#[cfg(test)]
impl ManualResourceHub {
    fn new(
        manuals_dir: Option<PathBuf>,
        tool_domains: ToolDomains,
        capabilities: SharedCapabilities,
    ) -> Self {
        let manuals_dir = manuals_dir.unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("toollery")
                .join("manuals")
        });
        Self {
            manuals_dir,
            tool_domains,
            capabilities,
        }
    }

    fn read_skill_manuals(&self) -> Vec<SkillManual> {
        load_manuals_from_subdir(&self.manuals_dir.join("skills"))
    }

    fn capabilities_snapshot(&self) -> Option<CapabilitySnapshotWire> {
        capabilities_snapshot(&self.capabilities)
    }

    fn skill_allowed_by_capabilities(
        allow: Option<&CapabilityAllowSets<'_>>,
        skill: &SkillManual,
    ) -> bool {
        allow
            .map(|allow| allow.allows_skill_name(skill))
            .unwrap_or(true)
    }
}

#[cfg(test)]
impl ToolleryResourceHub for ManualResourceHub {
    fn list_tool_descriptors(&self) -> Vec<ToolDescriptor> {
        Vec::new()
    }

    fn list_skill_descriptors(&self) -> Vec<SkillDescriptor> {
        let capabilities = self.capabilities_snapshot();
        let allow = capabilities
            .as_ref()
            .map(CapabilityAllowSets::from_snapshot);
        self.read_skill_manuals()
            .into_iter()
            .filter(|s| Self::skill_allowed_by_capabilities(allow.as_ref(), s))
            .map(skill_descriptor_from_manual)
            .collect()
    }

    fn list_tool_manuals_for_index(&self) -> Vec<ToolManual> {
        Vec::new()
    }

    fn list_skill_manuals_for_index(&self) -> Vec<SkillManual> {
        self.read_skill_manuals()
    }

    fn tool_domains_snapshot(&self) -> ToolDomains {
        self.tool_domains
    }
}

fn skill_descriptor_from_manual(s: SkillManual) -> SkillDescriptor {
    SkillDescriptor {
        name: s.skill_name,
        description: s.description,
        when_to_use: s.when_to_use,
        triggers: s.triggers,
        runs_on: s.runs_on,
        depends_on_tools: s.depends_on_tools,
        scope: s.scope,
        disable_model_invocation: false,
        source_hash: s.source_hash,
        manual_version: s.manual_version,
    }
}

#[cfg(test)]
fn load_manuals_from_subdir<T: serde::de::DeserializeOwned>(dir: &Path) -> Vec<T> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map_or(true, |e| e != "json") {
            continue;
        }
        if let Ok(contents) = std::fs::read_to_string(&path) {
            if let Ok(manual) = serde_json::from_str::<T>(&contents) {
                out.push(manual);
            }
        }
    }
    out
}

fn derive_gate_skills(decision: &ToolleryDecision) -> HashSet<String> {
    decision
        .shortlist
        .ranked_skills
        .iter()
        .map(|s| s.name.clone())
        .chain(decision.baseline.skills.iter().cloned())
        .collect()
}

fn filter_gate_skills_by_capabilities(
    gated_skill_names: &mut HashSet<String>,
    capabilities: Option<&CapabilitySnapshotWire>,
) {
    let Some(capabilities) = capabilities else {
        return;
    };
    let allowed_skills: HashSet<&str> = capabilities
        .visible_skills
        .iter()
        .map(String::as_str)
        .collect();
    gated_skill_names.retain(|skill| allowed_skills.contains(skill.as_str()));
}

fn string_to_c(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

unsafe fn c_to_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

unsafe fn instance<'a>(p: *mut c_void) -> Option<&'a EngineState> {
    if p.is_null() {
        None
    } else {
        Some(&*(p as *const EngineState))
    }
}

extern "C" fn ext_tool_search(
    instance_ptr: *mut c_void,
    input: *const c_char,
    out: *mut *mut c_char,
) -> c_int {
    if out.is_null() {
        return PluginStatus::InvalidArgument as c_int;
    }
    unsafe { *out = std::ptr::null_mut() };
    let Some(state) = (unsafe { instance(instance_ptr) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let Some(input_str) = (unsafe { c_to_str(input) }) else {
        return PluginStatus::InvalidArgument as c_int;
    };
    let response = state.handle(input_str);
    let json = match serde_json::to_string(&response) {
        Ok(json) => json,
        Err(error) => serde_json::to_string(&ToolSearchResponse::error(format!(
            "response serialization failed: {error}"
        )))
        .unwrap_or_else(|_| "{\"schema_version\":1,\"ok\":false,\"mode\":\"Disabled\",\"error\":\"response serialization failed\"}".to_string()),
    };
    let ptr = string_to_c(json);
    if ptr.is_null() {
        return PluginStatus::InternalError as c_int;
    }
    unsafe { *out = ptr };
    PluginStatus::Ok as c_int
}

extern "C" fn ext_free_string(s: *mut c_char) {
    if s.is_null() {
        return;
    }
    unsafe {
        let _ = CString::from_raw(s);
    }
}

extern "C" fn ext_destroy(handle: *mut PluginHandle) {
    if handle.is_null() {
        return;
    }
    unsafe {
        let h = Box::from_raw(handle);
        if !h.instance.is_null() {
            let _ = Box::from_raw(h.instance as *mut EngineState);
        }
    }
}

#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle {
    let Some(state) = EngineState::new() else {
        return std::ptr::null_mut();
    };
    let instance_ptr = Box::into_raw(Box::new(state)) as *mut c_void;

    let handle = Box::new(PluginHandle {
        meta: PluginMeta {
            abi_version: PLUGIN_ABI_VERSION,
            kind: PluginKind::ToolSearch as u32,
            name: PLUGIN_NAME.as_ptr() as *const c_char,
            version: PLUGIN_VERSION.as_ptr() as *const c_char,
        },
        instance: instance_ptr,
        vtable: &TOOL_SEARCH_VTABLE as *const ToolSearchVTable as *const c_void,
        free_string: ext_free_string,
        destroy: ext_destroy,
    });

    Box::into_raw(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::types::{QueryEmbeddingInput, SkillScope};
    use protocol::{
        CapabilityCatalogWire, GeneratedEntityProxyQueriesWire, SkillCapabilityWire,
        ToolCapabilityWire, ToolSearchOp, TOOL_SEARCH_SCHEMA_VERSION,
    };

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn managed_test_client() -> ExecutorHttpClient {
        let _ = rustls::crypto::CryptoProvider::install_default(rustls_rustcrypto::provider());
        ExecutorHttpClient::unmanaged(reqwest::Client::new())
    }

    fn engine_state_with_managed_http() -> EngineState {
        let state = EngineState::new().expect("toollery runtime");
        state
            .bind_host_services(
                &PluginHostServices::default().with_public_http_client(managed_test_client()),
            )
            .expect("bind managed HTTP capability");
        state
    }

    struct DeterministicEmbeddingBackend;

    #[async_trait::async_trait]
    impl engine::index::EmbeddingBackend for DeterministicEmbeddingBackend {
        fn id(&self) -> &str {
            "deterministic-test-v1"
        }

        async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> {
            Ok(if text.contains("alpha") { vec![1.0, 0.0] } else { vec![0.0, 1.0] })
        }

        async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            let mut vectors = Vec::new();
            for text in texts { vectors.push(self.embed_query(text).await?); }
            Ok(vectors)
        }
    }

    struct CountingEmbeddingBackend {
        batch_calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl engine::index::EmbeddingBackend for CountingEmbeddingBackend {
        fn id(&self) -> &str { "counting-test-v1" }

        async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> {
            DeterministicEmbeddingBackend.embed_query(text).await
        }

        async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            self.batch_calls.fetch_add(1, Ordering::SeqCst);
            DeterministicEmbeddingBackend.embed_batch(texts).await
        }
    }

    #[test]
    #[rustfmt::skip]
    fn shared_index_registry_replaces_remote_request_identity_after_key_rotation() {
        let persistence = tempfile::tempdir().unwrap();
        let store = SharedCatalogStore::open(persistence.path().into()).unwrap();
        let mut first_config = engine::config::EmbeddingConfig::default();
        first_config.api_key = Some("first-key".into());
        let mut rotated_config = first_config.clone();
        rotated_config.api_key = Some("rotated-key".into());
        let index_for = |config| store.index_service(Arc::new(
            engine::backends::remote::RemoteEmbeddingBackend::new(managed_test_client(), config),
        )).unwrap();
        let first = index_for(&first_config);
        let rotated = index_for(&rotated_config);
        assert!(!Arc::ptr_eq(&first, &rotated), "a rotated credential must replace the request backend");
        assert_eq!(first.backend_id(), rotated.backend_id());
    }

    #[test]
    #[rustfmt::skip]
    fn skill_only_catalog_migrates_tool_docs_and_ignores_tool_metadata_changes() {
        let persistence = tempfile::tempdir().unwrap();
        let path = engine::persistence::proxy_catalog_path(persistence.path());
        let skill = skill_capability("power-battery", "查询电池电量");
        let manual = metadata_skill_manual(&skill, capability_source_hash(&skill));
        engine::persistence::write_proxy_catalog(&path, &engine::persistence::PersistedProxyCatalog {
            schema_version: PROXY_CATALOG_SCHEMA_VERSION,
            generation_recipe_version: GENERATION_RECIPE_VERSION.into(),
            tool_manuals: vec![test_tool_manual("cron")],
            skill_manuals: vec![manual.clone()],
        }).unwrap();
        let capabilities = Arc::new(RwLock::new(Some(capability_snapshot("skills-only",
            vec![tool_capability("cron", "time one")], vec![skill]))));
        let store = Arc::new(SharedCatalogStore::open(persistence.path().into()).unwrap());
        let hub = SessionCatalogHub::new(capabilities.clone(), ToolDomains::all(), store);
        hub.ensure_metadata_catalog().unwrap();
        let revision = hub.catalog_revision();
        capabilities.write().unwrap().as_mut().unwrap().catalog.tools[0].description = "time two".into();
        hub.ensure_metadata_catalog().unwrap();
        assert_eq!(hub.catalog_revision(), revision);
        assert!(hub.list_tool_manuals_for_index().is_empty());
        assert!(hub.visible_missing_capabilities().iter().all(|cap| cap.entity_kind == CapabilityKindWire::Skill));
        let persisted = engine::persistence::read_proxy_catalog(&path).unwrap().unwrap();
        assert!(persisted.tool_manuals.is_empty());
        assert_eq!(serde_json::to_value(&persisted.skill_manuals).unwrap(), serde_json::json!([manual]));
    }

    #[test]
    #[rustfmt::skip]
    fn metadata_seed_does_not_wait_for_busy_persistence_lock() {
        let persistence = tempfile::tempdir().unwrap();
        let held_lock = engine::persistence::lock_persistence(persistence.path()).unwrap();
        let store = Arc::new(SharedCatalogStore::open(persistence.path().into()).unwrap());
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || sender.send(
            store.merge_metadata_if_absent(Vec::new(), Vec::new(), None)).unwrap());
        let result = receiver.recv_timeout(std::time::Duration::from_millis(100));
        drop(held_lock);
        worker.join().unwrap();
        assert!(matches!(result, Ok(Ok(false))), "metadata seed must fail-open while persistence is busy");
    }

    #[test]
    #[rustfmt::skip]
    fn catalog_publication_exits_while_persistence_is_locked_without_late_commit() {
        for cancel_during_wait in [true, false] {
            let persistence = tempfile::tempdir().unwrap();
            let store = Arc::new(SharedCatalogStore::open(persistence.path().into()).unwrap());
            let held = engine::persistence::lock_persistence(persistence.path()).unwrap();
            let cancelled = Arc::new(AtomicBool::new(false));
            let (entered, waiting) = std::sync::mpsc::channel();
            let (finished, receiver) = std::sync::mpsc::channel();
            let worker = std::thread::spawn({ let store = store.clone(); let cancelled = cancelled.clone(); move || {
                let probes = std::sync::atomic::AtomicUsize::new(0);
                let duration = std::time::Duration::from_millis(if cancel_during_wait { 1000 } else { 30 });
                let control = CatalogPublicationContext::new(std::time::Instant::now() + duration, Arc::new(move || {
                    if probes.fetch_add(1, Ordering::SeqCst) == 1 { entered.send(()).unwrap(); }
                    cancelled.load(Ordering::Acquire)
                }));
                finished.send(store.merge_and_publish_controlled(vec![test_tool_manual("late")], vec![], &control)).unwrap();
            }});
            let entered = waiting.recv_timeout(std::time::Duration::from_secs(1));
            if cancel_during_wait { cancelled.store(true, Ordering::Release); }
            let result = receiver.recv_timeout(std::time::Duration::from_millis(200));
            drop(held); worker.join().unwrap();
            assert!(entered.is_ok(), "publication must actually wait for the held persistence lock");
            let expected = if cancel_during_wait { "catalog publication cancelled" } else { "catalog publication deadline exceeded" };
            assert_eq!(result.unwrap().unwrap_err(), expected);
            assert!(!engine::persistence::proxy_catalog_path(persistence.path()).exists(), "cancelled/expired publication must not commit later");
        }
    }

    #[test]
    fn poisoned_shared_index_registry_does_not_panic() {
        let persistence = tempfile::tempdir().unwrap();
        let store = SharedCatalogStore::open(persistence.path().into()).unwrap();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = store.indexes.lock().unwrap();
            panic!("poison index registry for test");
        }));
        let error = match store.index_service(Arc::new(DeterministicEmbeddingBackend)) {
            Ok(_) => panic!("poisoned registry must fail explicitly"), Err(error) => error,
        };
        assert_eq!(error.to_string(), "shared embedding index registry lock poisoned");
    }

    struct EnvVarGuard {
        key: &'static str,
        previous: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl EnvVarGuard {
        fn set(key: &'static str, value: Option<&str>) -> Self {
            let lock = ENV_LOCK.lock().unwrap();
            let previous = std::env::var_os(key);
            if let Some(value) = value {
                std::env::set_var(key, value);
            } else {
                std::env::remove_var(key);
            }
            Self {
                key,
                previous,
                _lock: lock,
            }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            if let Some(previous) = &self.previous {
                std::env::set_var(self.key, previous);
            } else {
                std::env::remove_var(self.key);
            }
        }
    }

    fn test_tool_manual(name: &str) -> ToolManual {
        ToolManual {
            tool_name: name.to_string(),
            domain: None,
            restricted: false,
            prompt_snippet: None,
            guidelines: vec![],
            verified_proxy_queries: vec![],
            manual_version: "1".to_string(),
            source_hash: name.to_string(),
        }
    }

    fn test_skill_manual(name: &str, depends_on_tools: Vec<String>) -> SkillManual {
        SkillManual {
            skill_name: name.to_string(),
            description: format!("{name} description"),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".to_string()],
            depends_on_tools,
            scope: SkillScope::Local,
            verified_proxy_queries: vec![],
            manual_version: "1".to_string(),
            source_hash: name.to_string(),
        }
    }

    fn write_manual<T: serde::Serialize>(path: &Path, manual: &T) {
        std::fs::write(path, serde_json::to_string(manual).unwrap()).unwrap();
    }

    #[rustfmt::skip]
    fn tool_capability(name: &str, description: &str) -> ToolCapabilityWire {
        ToolCapabilityWire {
            name: name.into(), description: description.into(), parameters: serde_json::json!({"type":"object"}),
            domain: None, prompt_snippet: None, guidelines: vec![], allow_direct_invocation: true,
        }
    }

    #[rustfmt::skip]
    fn skill_capability(name: &str, description: &str) -> SkillCapabilityWire {
        SkillCapabilityWire {
            name: name.into(), description: description.into(), when_to_use: None, when_not: None,
            runs_on: vec!["pc".into()], triggers: vec![], depends_on_tools: vec![],
        }
    }

    #[rustfmt::skip]
    fn capability_snapshot(
        fingerprint: &str, tools: Vec<ToolCapabilityWire>, skills: Vec<SkillCapabilityWire>,
    ) -> CapabilitySnapshotWire {
        CapabilitySnapshotWire {
            active_tools: tools.iter().map(|tool| tool.name.clone()).collect(),
            visible_skills: skills.iter().map(|skill| skill.name.clone()).collect(),
            agent_role: "main".into(), parent_session_id: None, device_type: "desktop".into(),
            runs_on: vec!["pc".into()], capability_fingerprint: fingerprint.into(),
            catalog: CapabilityCatalogWire { tools, skills },
        }
    }

    #[rustfmt::skip]
    fn session_catalog_hub(snapshot: CapabilitySnapshotWire) -> (tempfile::TempDir, SessionCatalogHub) {
        let persistence = tempfile::tempdir().expect("persistence");
        let store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).expect("catalog store"));
        let hub = SessionCatalogHub::new(
            Arc::new(RwLock::new(Some(snapshot))), ToolDomains::all(), store,
        );
        (persistence, hub)
    }

    #[rustfmt::skip]
    fn gatetest_config() -> ToolleryConfig {
        let mut config = ToolleryConfig::default();
        config.mode = ToolleryMode::GateTest; config.persist_index = false; config.proxy_score_floor = 0.0;
        config.embedding.base_url = "https://embedding.example.com/v1".into();
        config.embedding.api_key = Some("test-only-key".into());
        config
    }

    #[rustfmt::skip]
    fn init_request(session_id: &str, workspace: &Path, persistence: &Path, capabilities: CapabilitySnapshotWire) -> ToolSearchRequest {
        ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION, op: ToolSearchOp::InitSession, session_id: session_id.into(),
            workspace_dir: Some(workspace.into()), manuals_dir: None, persistence_dir: Some(persistence.into()),
            config: Some(gatetest_config()), mode_override: Some(protocol::ToolleryModeWire::GateTest),
            tool_domains: Some(ToolDomains::all()), query: None, capabilities: Some(capabilities), generated_proxy_catalog: None,
        }
    }

    #[rustfmt::skip]
    fn generated_entity(kind: CapabilityKindWire, name: &str, queries: &[&str]) -> GeneratedEntityProxyQueriesWire {
        GeneratedEntityProxyQueriesWire {
            entity_kind: kind, entity_name: name.into(),
            queries: queries.iter().map(|query| (*query).to_string()).collect(),
        }
    }

    #[rustfmt::skip]
    fn generated_catalog(
        fingerprint: &str, metadata_only: bool, entities: Vec<GeneratedEntityProxyQueriesWire>,
    ) -> GeneratedProxyCatalogWire {
        GeneratedProxyCatalogWire { capability_fingerprint: fingerprint.into(), metadata_only, entities }
    }

    #[test]
    fn manual_resource_hub_keeps_visible_skill_descriptors_despite_missing_dependency_tools() {
        let dir = tempfile::tempdir().unwrap();
        let skills_dir = dir.path().join("skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        write_manual(
            &skills_dir.join("alpha.json"),
            &test_skill_manual("alpha", vec!["load_skill".to_string()]),
        );
        write_manual(
            &skills_dir.join("beta.json"),
            &test_skill_manual("beta", vec!["setSettingSwitch".to_string()]),
        );

        let capabilities = Arc::new(RwLock::new(Some(CapabilitySnapshotWire {
            active_tools: vec!["load_skill".to_string()],
            visible_skills: vec!["alpha".to_string(), "beta".to_string()],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: "fixture".to_string(),
            catalog: Default::default(),
        })));
        let hub = ManualResourceHub::new(
            Some(dir.path().to_path_buf()),
            ToolDomains::all(),
            capabilities,
        );

        let mut descriptor_skills: Vec<_> = hub
            .list_skill_descriptors()
            .into_iter()
            .map(|skill| skill.name)
            .collect();
        descriptor_skills.sort();
        assert!(hub.list_tool_descriptors().is_empty());
        assert_eq!(descriptor_skills, vec!["alpha", "beta"]);

        let mut index_skills: Vec<_> = hub
            .list_skill_manuals_for_index()
            .into_iter()
            .map(|skill| skill.skill_name)
            .collect();
        index_skills.sort();
        assert!(hub.list_tool_manuals_for_index().is_empty());
        assert_eq!(index_skills, vec!["alpha", "beta"]);
    }

    #[test]
    fn session_catalog_hub_publishes_only_generated_skill_queries() {
        let capabilities = Arc::new(RwLock::new(Some(CapabilitySnapshotWire {
            active_tools: vec!["exec".to_string(), "web_search".to_string()],
            visible_skills: vec!["device-actions".to_string()],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: "catalog-v1".to_string(),
            catalog: CapabilityCatalogWire {
                tools: vec![
                    ToolCapabilityWire {
                        name: "exec".to_string(),
                        description: "execute a command".to_string(),
                        parameters: serde_json::json!({"type": "object"}),
                        domain: Some("device".to_string()),
                        prompt_snippet: None,
                        guidelines: vec![],
                        allow_direct_invocation: true,
                    },
                    ToolCapabilityWire {
                        name: "web_search".to_string(),
                        description: "search the web".to_string(),
                        parameters: serde_json::json!({"type": "object"}),
                        domain: Some("web".to_string()),
                        prompt_snippet: None,
                        guidelines: vec![],
                        allow_direct_invocation: true,
                    },
                ],
                skills: vec![SkillCapabilityWire {
                    name: "device-actions".to_string(),
                    description: "device actions".to_string(),
                    when_to_use: Some("device action requests".to_string()),
                    when_not: None,
                    runs_on: vec!["pc".to_string()],
                    triggers: vec!["run command".to_string()],
                    depends_on_tools: vec!["exec".to_string()],
                }],
            },
        })));
        let persistence = tempfile::tempdir().unwrap();
        let store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let hub = SessionCatalogHub::new(capabilities, ToolDomains::all(), store);
        let queries = |kind: CapabilityKindWire, name: &str| GeneratedEntityProxyQueriesWire {
            entity_kind: kind,
            entity_name: name.to_string(),
            queries: vec![
                format!("{name} query one"),
                format!("{name} query two"),
                format!("{name} query three"),
            ],
        };

        hub.publish_generated(GeneratedProxyCatalogWire {
            capability_fingerprint: "catalog-v1".to_string(),
            metadata_only: false,
            entities: vec![
                queries(CapabilityKindWire::Skill, "device-actions"),
            ],
        })
        .unwrap();

        assert!(hub.list_tool_manuals_for_index().is_empty());
        let skills = hub.list_skill_manuals_for_index();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].depends_on_tools, vec!["exec"]);
        assert_eq!(skills[0].verified_proxy_queries.len(), 3);
    }

    #[test]
    #[rustfmt::skip]
    fn session_catalog_hub_seeds_searchable_metadata_before_provider_generation() {
        let mut tool = tool_capability("weather_lookup", "查询城市天气预报");
        tool.parameters = serde_json::json!({"type":"object","properties":{"city":{"type":"string","description":"需要查询天气的城市"}}});
        tool.domain = Some("weather".into());
        tool.prompt_snippet = Some("Use for weather questions".into());
        tool.guidelines = vec!["Ask for a city when missing".into()];
        let mut skill = skill_capability("trip-planning", "规划多日旅行行程");
        skill.when_to_use = Some("用户需要旅行计划".into());
        skill.when_not = Some("只查询单个航班时不要使用".into());
        skill.runs_on = vec!["phone".into()];
        skill.triggers = vec!["帮我规划旅行".into()];
        skill.depends_on_tools = vec!["weather_lookup".into()];
        let (_persistence, hub) = session_catalog_hub(capability_snapshot("metadata-v1", vec![tool], vec![skill]));

        hub.ensure_metadata_catalog().expect("metadata baseline should publish");

        assert!(hub.visible_missing_metadata_capabilities().is_empty());
        assert_eq!(hub.visible_missing_capabilities().len(), 1);

        assert!(hub.list_tool_manuals_for_index().is_empty());
        let skills = hub.list_skill_manuals_for_index();
        assert_eq!(skills.len(), 1);
        let skill_docs = engine::docs::build_proxy_docs_from_skill_manual(&skills[0]);
        let skill_texts = skill_docs.iter().map(|doc| doc.query_text.as_str()).collect::<Vec<_>>();
        assert_eq!(
            skill_texts,
            vec!["trip-planning: 规划多日旅行行程", "用户需要旅行计划", "帮我规划旅行"]
        );
        assert!(skill_docs.iter().all(|doc| doc.proxy_id.ends_with(":metadata")));
        assert!(skill_texts.iter().all(|text| {
            !text.contains("只查询单个航班时不要使用") && !text.contains("weather_lookup")
                && !text.contains("phone") && !text.contains("kind:")
        }));
    }

    #[test]
    #[rustfmt::skip]
    fn metadata_only_refresh_accepts_empty_generated_queries() {
        let (_persistence, hub) = session_catalog_hub(capability_snapshot(
            "metadata-fallback-v1", vec![], vec![skill_capability("echo", "echo a value")],
        ));

        let generated = generated_catalog(
            "metadata-fallback-v1", true,
            vec![generated_entity(CapabilityKindWire::Skill, "echo", &[])],
        );
        let probes = std::sync::atomic::AtomicUsize::new(0);
        let control = CatalogPublicationContext::new(std::time::Instant::now() + std::time::Duration::from_secs(1),
            Arc::new(move || probes.fetch_add(1, Ordering::SeqCst) >= 2));
        assert!(hub.publish_generated_controlled(generated.clone(), &control).is_err(), "metadata-only publication must honor cancellation after acquiring the snapshot");
        assert!(hub.store.snapshot().unwrap().skill_manuals.is_empty());
        hub.publish_generated(generated).expect("metadata-only fallback should publish");

        assert!(hub.visible_missing_metadata_capabilities().is_empty());
        assert_eq!(hub.list_skill_manuals_for_index().len(), 1);
    }

    #[test]
    #[rustfmt::skip]
    fn metadata_seed_never_downgrades_an_existing_generated_manual() {
        let persistence = tempfile::tempdir().expect("persistence");
        let store = SharedCatalogStore::open(persistence.path().to_path_buf()).expect("catalog store");
        let mut generated = test_skill_manual("echo", vec![]);
        generated.source_hash = "same-source".into(); generated.manual_version = GENERATION_RECIPE_VERSION.into();
        generated.verified_proxy_queries = ["one", "two", "three"]
            .into_iter().enumerate().map(|(index, query)| VerifiedProxyQuery {
                proxy_id: format!("skill:echo:{index}"), query_text: query.into(),
                verification_score: 1.0, passed_round_trip: true,
            }).collect();
        store.merge_and_publish(vec![], vec![generated]).expect("generated manual");

        let mut metadata = test_skill_manual("echo", vec![]);
        metadata.source_hash = "same-source".into(); metadata.manual_version = GENERATION_RECIPE_VERSION.into();
        metadata.verified_proxy_queries = vec![metadata_proxy_query(
            "skill", "echo", "same-source", "summary", "kind: tool\nname: echo".into(),
        )];
        assert!(!store.merge_metadata_if_absent(vec![], vec![metadata], None).expect("metadata merge"));

        let snapshot = store.snapshot().expect("snapshot");
        assert_eq!(snapshot.skill_manuals.len(), 1);
        assert_eq!(snapshot.skill_manuals[0].verified_proxy_queries.len(), 3);
        assert!(has_provider_generated_queries(&snapshot.skill_manuals[0].verified_proxy_queries));
    }

    #[test]
    fn should_keep_always_on_skills_outside_recall_top_k() {
        struct OverlappingEmbedding;
        #[async_trait::async_trait]
        impl engine::index::EmbeddingBackend for OverlappingEmbedding {
            fn id(&self) -> &str { "overlapping-pinned-test" }
            async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> {
                Ok(if text.contains("alpha") { vec![0.6, 0.8] } else { vec![0.0, 1.0] })
            }
            async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
                let mut vectors = Vec::new();
                for text in texts { vectors.push(self.embed_query(text).await?); }
                Ok(vectors)
            }
        }
        // Both candidates must have positive cosine similarity: the flat index
        // intentionally discards zero-similarity documents before ranking.
        let state = EngineState::new_with_embedding_backend(Arc::new(OverlappingEmbedding)).unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let persistence = tempfile::tempdir().unwrap();
        let mut capabilities = capability_snapshot("pinned-recall", vec![], vec![
            skill_capability("alpha", "alpha tasks"),
            skill_capability("beta", "beta tasks"),
            skill_capability("secret", "secret tasks"),
        ]);
        capabilities.visible_skills = vec!["alpha".into(), "beta".into()];
        let mut init = init_request("pinned-recall", workspace.path(), persistence.path(), capabilities);
        let mut config = serde_json::to_value(init.config.as_ref().unwrap()).unwrap();
        config["always_on_skills"] = serde_json::json!(["beta", "secret", "missing", "beta"]);
        config["skill_top_k"] = serde_json::json!(1);
        config["proxy_score_floor"] = serde_json::json!(0.0);
        init.config = Some(serde_json::from_value(config).unwrap());
        assert!(state.handle(&serde_json::to_string(&init).unwrap()).ok);
        let runtime = state.session_state("pinned-recall").unwrap().runtime.unwrap();
        state.runtime.block_on(runtime.index_service.wait_for_catalog_revision(runtime.resource_hub.catalog_revision()));
        // beta would rank first, but must not consume the one retrieval slot.
        let request = ToolSearchRequest { op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("beta")), ..init.clone() };
        let response = state.handle(&serde_json::to_string(&request).unwrap());
        let wire = serde_json::to_value(&response).unwrap();
        assert_eq!(wire["always_on_skills"], serde_json::json!(["beta"]));
        let selected: HashSet<_> = response.apply.unwrap().skill_filter.into_iter().collect();
        assert_eq!(selected, HashSet::from(["alpha".to_string(), "beta".to_string()]));
        assert_eq!(wire["decision"]["baseline"]["skills"], serde_json::json!(["beta"]));
        for (top_k, floor) in [(0, 0.0), (1, 1.1)] {
            let config = init.config.as_mut().unwrap();
            config.skill_top_k = top_k;
            config.proxy_score_floor = floor;
            assert!(state.handle(&serde_json::to_string(&init).unwrap()).ok);
            let runtime = state.session_state("pinned-recall").unwrap().runtime.unwrap();
            state.runtime.block_on(runtime.index_service.wait_for_catalog_revision(runtime.resource_hub.catalog_revision()));
            let request = ToolSearchRequest { op: ToolSearchOp::Decide,
                query: Some(QueryEmbeddingInput::for_main_agent("alpha")), ..init.clone() };
            let response = state.handle(&serde_json::to_string(&request).unwrap());
            assert_eq!(response.apply.unwrap().skill_filter, vec!["beta"],
                "pin must survive zero top-k and a floor that rejects every retrieval hit");
        }
    }

    #[test]
    fn should_publish_pins_while_index_is_pending_and_clear_them_outside_gate_test() {
        struct UnavailableEmbedding;
        #[async_trait::async_trait]
        impl engine::index::EmbeddingBackend for UnavailableEmbedding {
            fn id(&self) -> &str { "unavailable-pinned-test" }
            async fn embed_query(&self, _: &str) -> anyhow::Result<Vec<f32>> {
                anyhow::bail!("test embedding unavailable")
            }
            async fn embed_batch(&self, _: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
                anyhow::bail!("test embedding unavailable")
            }
        }
        let state = EngineState::new_with_embedding_backend(Arc::new(UnavailableEmbedding)).unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let persistence = tempfile::tempdir().unwrap();
        let mut init = init_request("pin-pending", workspace.path(), persistence.path(),
            capability_snapshot("pin-pending", vec![], vec![skill_capability("alpha", "alpha tasks")]));
        init.config.as_mut().unwrap().always_on_skills = vec!["alpha".into()];
        assert!(state.handle(&serde_json::to_string(&init).unwrap()).ok);
        let mut request = ToolSearchRequest { op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("unrelated")), ..init.clone() };
        request.capabilities = None;
        // Missing capabilities cannot authorize any pins.
        let missing = state.handle(&serde_json::to_string(&request).unwrap());
        assert!(missing.always_on_skills.is_empty());
        request.capabilities = init.capabilities.clone();
        let pending = state.handle(&serde_json::to_string(&request).unwrap());
        assert_eq!(pending.always_on_skills, vec!["alpha"]);
        assert!(pending.apply.is_none());
        assert!(pending.diagnostic.is_some(), "unavailable embedding must keep retrieval unapplied");
        for mode in [protocol::ToolleryModeWire::DryRun, protocol::ToolleryModeWire::Disabled] {
            let set_mode = ToolSearchRequest { op: ToolSearchOp::SetMode, mode_override: Some(mode), ..init.clone() };
            assert!(state.handle(&serde_json::to_string(&set_mode).unwrap()).ok);
            let response = state.handle(&serde_json::to_string(&request).unwrap());
            assert!(response.always_on_skills.is_empty());
            assert!(response.apply.is_none());
        }
    }

    #[test]
    fn gatetest_returns_only_current_recall_without_previous_set_merge() {
        let state = EngineState::new_with_embedding_backend(Arc::new(DeterministicEmbeddingBackend)).unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let persistence = tempfile::tempdir().unwrap();
        let mut alpha = skill_capability("alpha", "alpha tasks");
        alpha.depends_on_tools = vec!["setSettingSwitch".into()];
        let mut restricted = tool_capability("restricted", "not a direct retrieval candidate");
        restricted.allow_direct_invocation = false;
        let capabilities = capability_snapshot("round-recall",
            vec![tool_capability("invoke", "invoke a skill function"), restricted],
            vec![alpha, skill_capability("beta", "beta tasks")]);
        let mut init = init_request("round-recall", workspace.path(), persistence.path(), capabilities);
        init.config.as_mut().unwrap().proxy_score_floor = 0.6;
        let response = state.handle(&serde_json::to_string(&init).unwrap());
        assert!(response.ok);
        assert_eq!(response.missing_capabilities.len(), 2);
        let runtime = state.session_state("round-recall").unwrap().runtime.unwrap();
        state.runtime.block_on(runtime.index_service.wait_for_catalog_revision(runtime.resource_hub.catalog_revision()));
        let skills = runtime.resource_hub.list_skill_descriptors();
        assert_eq!(skills.len(), 2);
        assert_eq!(skills.iter().find(|skill| skill.name == "alpha").unwrap().depends_on_tools, vec!["setSettingSwitch"]);
        for skill in ["alpha", "beta"] {
            let request = ToolSearchRequest { op: ToolSearchOp::Decide,
                query: Some(QueryEmbeddingInput::for_main_agent(skill)), ..init.clone() };
            let response = state.handle(&serde_json::to_string(&request).unwrap());
            assert!(response.ok);
            assert!(response.diagnostic.is_none());
            let apply = response.apply.unwrap();
            assert_eq!(apply.skill_filter, vec![skill.to_string()]);
            assert_eq!(apply.active_tools, vec!["invoke", "restricted"]);
        }
    }

    #[test]
    #[rustfmt::skip]
    fn live_catalog_refresh_survives_initial_refresh_race_and_enables_later_decision() {
        let state = EngineState::new_with_embedding_backend(Arc::new(DeterministicEmbeddingBackend)).expect("engine state");
        let workspace = tempfile::tempdir().expect("workspace");
        let persistence = tempfile::tempdir().expect("persistence");
        let mut capabilities = capability_snapshot("live-v1", vec![
            tool_capability("echo", "echo a value"), tool_capability("inactive", "must remain outside this session"),
        ], vec![skill_capability("echo", "echo a value")]);
        capabilities.active_tools = vec!["echo".into()];
        let init = init_request("live-refresh", workspace.path(), persistence.path(), capabilities.clone());
        let response = state.handle(&serde_json::to_string(&init).expect("init JSON"));
        assert!(response.ok);
        assert_eq!(
            response.missing_capabilities,
            vec![CapabilityRefWire {
                entity_kind: CapabilityKindWire::Skill,
                entity_name: "echo".to_string(),
            }]
        );

        let runtime = state
            .session_state("live-refresh")
            .expect("session")
            .runtime
            .expect("runtime");
        state.runtime.block_on(async {
            runtime.index_service.wait_for_completed_attempt("initial", 0).await;
            assert!(runtime.index_service.try_begin_refresh(
                "test-initial-barrier", 0, 0, 0, std::time::Duration::ZERO,
            ).await);
        });

        let refresh = ToolSearchRequest {
            op: ToolSearchOp::RefreshCatalog,
            capabilities: Some(capabilities.clone()),
            generated_proxy_catalog: Some(generated_catalog(
                "live-v1", false,
                vec![generated_entity(CapabilityKindWire::Skill, "echo", &["echo this", "repeat this", "say it back"])],
            )),
            ..init.clone()
        };
        let refresh_response =
            state.handle(&serde_json::to_string(&refresh).expect("refresh JSON"));
        assert!(refresh_response.ok);
        assert!(refresh_response.missing_capabilities.is_empty());

        let decide = ToolSearchRequest {
            op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("echo this")),
            capabilities: Some(capabilities),
            generated_proxy_catalog: None,
            ..init
        };
        let during_refresh = state.handle(&serde_json::to_string(&decide).expect("decide JSON"));
        assert!(during_refresh.ok);
        assert!(during_refresh.apply.is_none());
        let during_refresh_diagnostic = during_refresh.diagnostic.expect("not-ready diagnostic");
        assert!(!during_refresh_diagnostic.index_ready);
        assert!(during_refresh_diagnostic.refresh_in_progress);

        state.runtime.block_on(async {
            let held_attempt = runtime.index_service.refresh_status().await.attempt_count;
            runtime.index_service.finish_refresh_ok(0).await;
            runtime
                .index_service
                .wait_for_completed_attempt("catalog_refresh", held_attempt)
                .await;
        });
        let ready = state.handle(&serde_json::to_string(&decide).expect("ready decide JSON"));
        assert!(ready.ok);
        assert!(
            ready.apply.is_some(),
            "GateTest apply plan missing: {ready:?}"
        );
        let apply = ready.apply.expect("GateTest apply plan");
        assert_eq!(apply.active_tools, vec!["echo"]);
        assert!(apply.restore_after_prompt);
    }

    #[test]
    #[rustfmt::skip]
    fn shared_catalog_publication_is_immediately_visible_to_other_session_shared_index() {
        let batch_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let state = EngineState::new_with_embedding_backend(Arc::new(CountingEmbeddingBackend { batch_calls: batch_calls.clone() })).expect("engine state");
        let persistence = tempfile::tempdir().expect("persistence");
        let workspace_a = tempfile::tempdir().expect("workspace A");
        let workspace_b = tempfile::tempdir().expect("workspace B");
        let workspace_c = tempfile::tempdir().expect("workspace C");
        let capabilities = capability_snapshot("shared-live-v1", vec![tool_capability("echo", "echo a value")], vec![skill_capability("echo", "echo a value")]);
        let init = |session_id: &str, workspace: &Path| init_request(session_id, workspace, persistence.path(), capabilities.clone());
        let init_a = init("shared-a", workspace_a.path());
        let init_b = init("shared-b", workspace_b.path());
        assert!(
            state
                .handle(&serde_json::to_string(&init_a).expect("init A JSON"))
                .ok
        );
        assert!(
            state
                .handle(&serde_json::to_string(&init_b).expect("init B JSON"))
                .ok
        );

        let runtime_a = state.session_state("shared-a").expect("session A").runtime.expect("runtime A");
        let runtime_b = state.session_state("shared-b").expect("session B").runtime.expect("runtime B");
        assert!(Arc::ptr_eq(&runtime_a.index_service, &runtime_b.index_service),
            "sessions under one persistence root must reuse one in-memory embedding index");
        let initial_revision = runtime_a.resource_hub.catalog_revision();
        state.runtime.block_on(runtime_a.index_service.wait_for_catalog_revision(initial_revision));

        let refresh = ToolSearchRequest {
            op: ToolSearchOp::RefreshCatalog,
            generated_proxy_catalog: Some(generated_catalog(
                "shared-live-v1", false,
                vec![generated_entity(CapabilityKindWire::Skill, "echo", &["echo this", "repeat this", "say it back"])],
            )),
            ..init_a.clone()
        };
        assert!(state.handle(&serde_json::to_string(&refresh).expect("refresh JSON")).ok);
        let published_revision = runtime_a.resource_hub.catalog_revision();
        assert_ne!(published_revision, initial_revision);
        state.runtime.block_on(runtime_a.index_service.wait_for_catalog_revision(published_revision));
        assert_eq!(batch_calls.load(Ordering::SeqCst), 2);

        let init_c = init("shared-c", workspace_c.path());
        assert!(state.handle(&serde_json::to_string(&init_c).expect("init C JSON")).ok);
        let runtime_c = state.session_state("shared-c").expect("session C").runtime.expect("runtime C");
        assert!(Arc::ptr_eq(&runtime_a.index_service, &runtime_c.index_service));
        assert_eq!(batch_calls.load(Ordering::SeqCst), 2,
            "opening a session after the shared index is ready must not embed the catalog again");

        let decide_b = ToolSearchRequest {
            op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("echo this")),
            ..init_b
        };
        let refreshed = state.handle(&serde_json::to_string(&decide_b).expect("decide B JSON"));
        assert!(refreshed.ok);
        assert_eq!(refreshed.apply.expect("session B should use the shared refreshed index immediately").active_tools, vec!["echo"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[rustfmt::skip]
    async fn shared_catalog_revision_invalidates_an_index_owned_by_another_process() {
        let persistence = tempfile::tempdir().expect("persistence");
        let workspace = tempfile::tempdir().expect("workspace");
        let capabilities = capability_snapshot(
            "cross-process-v1", vec![tool_capability("echo", "echo a value")], vec![skill_capability("echo", "echo a value")],
        );
        let reader_store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).expect("reader store"));
        let writer_store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).expect("writer store"));
        let reader_hub = Arc::new(SessionCatalogHub::new(
            Arc::new(RwLock::new(Some(capabilities.clone()))), ToolDomains::all(), reader_store,
        ));
        let writer_hub = SessionCatalogHub::new(
            Arc::new(RwLock::new(Some(capabilities))), ToolDomains::all(), writer_store,
        );
        let mut config = ToolleryConfig::default();
        config.mode = ToolleryMode::GateTest; config.persist_index = false;
        let runtime = assemble_runtime_from_backend(
            config, reader_hub.clone(), workspace.path().to_path_buf(), Some(persistence.path().to_path_buf()),
            Arc::new(DeterministicEmbeddingBackend),
        ).expect("runtime").expect("enabled runtime");
        let initial_revision = reader_hub.catalog_revision();
        runtime.index_service.wait_for_catalog_revision(initial_revision).await;

        writer_hub.publish_generated(generated_catalog(
            "cross-process-v1", false,
            vec![generated_entity(CapabilityKindWire::Skill, "echo", &["echo this", "repeat this", "say it back"])],
        )).expect("publish from writer process");

        assert!(!runtime.ensure_current_catalog_index(), "reader must invalidate the old persisted catalog index");
        let published_revision = reader_hub.catalog_revision();
        assert_ne!(published_revision, initial_revision);
        assert_eq!(published_revision, writer_hub.catalog_revision());
        runtime.index_service.wait_for_catalog_revision(published_revision).await;
        assert!(runtime.ensure_current_catalog_index());
        assert_eq!(reader_hub.list_skill_manuals_for_index().len(), 1);
    }

    #[test]
    fn session_catalog_hub_rejects_generated_tool_queries() {
        let capabilities = Arc::new(RwLock::new(Some(CapabilitySnapshotWire {
            active_tools: vec![
                "exec".to_string(),
                "invoke".to_string(),
                "fusion_search".to_string(),
            ],
            visible_skills: vec![],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: "active-tools-v1".to_string(),
            catalog: CapabilityCatalogWire {
                tools: ["exec", "invoke", "fusion_search"]
                    .into_iter()
                    .map(|name| ToolCapabilityWire {
                        name: name.to_string(),
                        description: format!("{name} description"),
                        parameters: serde_json::json!({"type": "object"}),
                        domain: None,
                        prompt_snippet: None,
                        guidelines: vec![],
                        allow_direct_invocation: true,
                    })
                    .collect(),
                skills: vec![],
            },
        })));
        let persistence = tempfile::tempdir().unwrap();
        let store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let hub = SessionCatalogHub::new(capabilities, ToolDomains::none(), store);
        let queries = |name: &str| GeneratedEntityProxyQueriesWire {
            entity_kind: CapabilityKindWire::Tool,
            entity_name: name.to_string(),
            queries: (1..=3)
                .map(|index| format!("{name} query {index}"))
                .collect(),
        };
        let error = hub.publish_generated(GeneratedProxyCatalogWire {
            capability_fingerprint: "active-tools-v1".to_string(),
            metadata_only: false,
            entities: vec![queries("exec"), queries("invoke"), queries("fusion_search")],
        })
        .unwrap_err();
        assert!(error.contains("absent from session capabilities"));
        assert!(hub.list_tool_descriptors().is_empty());
        assert!(hub.list_tool_manuals_for_index().is_empty());
        assert!(hub.index_snapshot().unwrap().tool_manuals.is_empty());
    }

    #[test]
    fn shared_catalog_reuses_visible_assets_and_reports_only_stale_or_missing_entities() {
        let persistence = tempfile::tempdir().unwrap();
        let snapshot = CapabilitySnapshotWire {
            active_tools: vec!["web_search".to_string()],
            visible_skills: vec!["web_search".to_string()],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: "catalog-v1".to_string(),
            catalog: CapabilityCatalogWire {
                tools: vec![],
                skills: vec![skill_capability("exec", "execute a workflow"), skill_capability("web_search", "search the web")],
            },
        };
        let capabilities = Arc::new(RwLock::new(Some(snapshot.clone())));
        let store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let hub = SessionCatalogHub::new(capabilities, ToolDomains::all(), store);

        assert_eq!(hub.missing_capabilities().len(), 2);
        assert_eq!(
            hub.visible_missing_capabilities(),
            vec![CapabilityRefWire {
                entity_kind: CapabilityKindWire::Skill,
                entity_name: "web_search".to_string(),
            }]
        );
        hub.publish_generated(generated_catalog(
            "catalog-v1", false,
            vec![generated_entity(CapabilityKindWire::Skill, "web_search", &["search one", "search two", "search three"])],
        ))
        .unwrap();
        assert!(hub.visible_missing_capabilities().is_empty());
        assert_eq!(hub.missing_capabilities().len(), 1);
        assert_eq!(hub.missing_capabilities()[0].entity_name, "exec");

        let restored_store =
            Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let restored_capabilities = Arc::new(RwLock::new(Some(snapshot.clone())));
        let restored = SessionCatalogHub::new(
            restored_capabilities.clone(),
            ToolDomains::all(),
            restored_store,
        );
        assert!(restored.visible_missing_capabilities().is_empty());
        assert_eq!(restored.missing_capabilities().len(), 1);

        let mut changed = snapshot;
        changed.catalog.skills[1].description = "search current web sources".to_string();
        *restored_capabilities.write().unwrap() = Some(changed);
        assert_eq!(
            restored.visible_missing_capabilities()[0].entity_name,
            "web_search"
        );
    }

    #[test]
    fn shared_catalog_keeps_same_named_capability_versions_for_live_sessions() {
        let persistence = tempfile::tempdir().unwrap();
        let first_store =
            Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let second_store =
            Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let snapshot = |description: &str, fingerprint: &str| CapabilitySnapshotWire {
            active_tools: vec!["shared_skill".to_string()],
            visible_skills: vec!["shared_skill".to_string()],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: fingerprint.to_string(),
            catalog: CapabilityCatalogWire {
                tools: vec![],
                skills: vec![skill_capability("shared_skill", description)],
            },
        };
        let first_capabilities = Arc::new(RwLock::new(Some(snapshot(
            "first session behavior",
            "first-v1",
        ))));
        let second_capabilities = Arc::new(RwLock::new(Some(snapshot(
            "second session behavior",
            "second-v1",
        ))));
        let first = SessionCatalogHub::new(first_capabilities, ToolDomains::all(), first_store);
        let second = SessionCatalogHub::new(second_capabilities, ToolDomains::all(), second_store);

        first
            .publish_generated(generated_catalog(
                "first-v1", false,
                vec![generated_entity(CapabilityKindWire::Skill, "shared_skill", &[
                    "first session query 1", "first session query 2", "first session query 3",
                ])],
            ))
            .unwrap();
        second
            .publish_generated(generated_catalog(
                "second-v1", false,
                vec![generated_entity(CapabilityKindWire::Skill, "shared_skill", &[
                    "second session query 1", "second session query 2", "second session query 3",
                ])],
            ))
            .unwrap();

        assert!(
            first.visible_missing_capabilities().is_empty(),
            "publishing a same-named capability variant must not invalidate the first session"
        );
        assert!(
            second.visible_missing_capabilities().is_empty(),
            "the second session variant must remain available"
        );
        let restored = SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap();
        assert_eq!(restored.snapshot().unwrap().skill_manuals.len(), 2);
    }

    #[test]
    fn session_catalog_hub_rejects_stale_generation_fingerprint() {
        let capabilities = Arc::new(RwLock::new(Some(CapabilitySnapshotWire {
            active_tools: vec![],
            visible_skills: vec![],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: "current".to_string(),
            catalog: Default::default(),
        })));
        let persistence = tempfile::tempdir().unwrap();
        let store = Arc::new(SharedCatalogStore::open(persistence.path().to_path_buf()).unwrap());
        let hub = SessionCatalogHub::new(capabilities, ToolDomains::all(), store);

        let error = hub
            .publish_generated(generated_catalog("stale", false, vec![]))
            .unwrap_err();

        assert!(error.contains("fingerprint"));
        assert!(hub.list_tool_manuals_for_index().is_empty());
        assert!(hub.list_skill_manuals_for_index().is_empty());
    }

    #[test]
    fn refresh_catalog_rejects_generation_from_replaced_session_snapshot() {
        let state =
            EngineState::new_with_embedding_backend(Arc::new(DeterministicEmbeddingBackend))
                .expect("engine state");
        let workspace = tempfile::tempdir().expect("workspace");
        let persistence = tempfile::tempdir().expect("persistence");
        let mut config = ToolleryConfig::default();
        config.persist_index = false;
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.api_key = Some("test-only-key".to_string());
        let capability = |name: &str, fingerprint: &str| CapabilitySnapshotWire {
            active_tools: vec![name.to_string()],
            visible_skills: vec![name.to_string()],
            agent_role: "main".to_string(),
            parent_session_id: None,
            device_type: "desktop".to_string(),
            runs_on: vec!["pc".to_string()],
            capability_fingerprint: fingerprint.to_string(),
            catalog: CapabilityCatalogWire {
                tools: vec![],
                skills: vec![skill_capability(name, &format!("{name} description"))],
            },
        };
        let current = capability("current_tool", "current-v2");
        let init = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "reinitialized-session".to_string(),
            workspace_dir: Some(workspace.path().to_path_buf()),
            manuals_dir: None,
            persistence_dir: Some(persistence.path().to_path_buf()),
            config: Some(config),
            mode_override: None,
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: Some(current.clone()),
            generated_proxy_catalog: None,
        };
        let init_response = state.handle(&serde_json::to_string(&init).expect("init JSON"));
        assert!(init_response.ok);

        let stale = capability("stale_tool", "stale-v1");
        let refresh = ToolSearchRequest {
            op: ToolSearchOp::RefreshCatalog,
            capabilities: Some(stale),
            generated_proxy_catalog: Some(generated_catalog(
                "stale-v1", false,
                vec![generated_entity(CapabilityKindWire::Skill, "stale_tool", &[
                    "stale query 1", "stale query 2", "stale query 3",
                ])],
            )),
            ..init
        };
        let refresh_response =
            state.handle(&serde_json::to_string(&refresh).expect("refresh JSON"));

        assert!(!refresh_response.ok);
        assert!(refresh_response
            .error
            .as_deref()
            .is_some_and(|error| error.contains("fingerprint")));
        let session = state
            .session_state("reinitialized-session")
            .expect("session state");
        assert_eq!(
            capabilities_snapshot(&session.capabilities)
                .expect("current capability snapshot")
                .capability_fingerprint,
            "current-v2"
        );
        assert!(session.catalog_ready.load(Ordering::Acquire));
        let manuals = session
            .catalog_hub
            .expect("catalog hub")
            .list_skill_manuals_for_index();
        assert_eq!(manuals.len(), 1);
        assert_eq!(manuals[0].skill_name, "current_tool");
    }

    #[test]
    fn disabled_mode_does_not_return_decision() {
        let state = EngineState::new().unwrap();
        let req = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "s1".to_string(),
            workspace_dir: Some(PathBuf::from(".")),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(ToolleryConfig::default()),
            mode_override: Some(protocol::ToolleryModeWire::Disabled),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };
        assert!(state.handle(&serde_json::to_string(&req).unwrap()).ok);
        let req = ToolSearchRequest {
            op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("search files")),
            ..req
        };
        let resp = state.handle(&serde_json::to_string(&req).unwrap());
        assert!(resp.ok);
        assert!(resp.decision.is_none());
        assert!(resp.apply.is_none());
        let diagnostic = resp.diagnostic.expect("diagnostic");
        assert_eq!(diagnostic.skip_reason, vec!["mode_disabled"]);
        assert_eq!(diagnostic.error_kind.as_deref(), Some("mode_disabled"));
        assert!(!diagnostic.skip_reason.join(" ").contains("api_key"));
    }

    #[test]
    fn explicit_embedding_without_api_key_forces_disabled_and_does_not_use_env() {
        let _guard = EnvVarGuard::set("DASHSCOPE_API_KEY", Some("sk-env-should-not-be-used"));
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.model = "custom-embedding".to_string();
        config.embedding.api_key = None;

        let sanitized = sanitized_config(Some(config));

        assert_eq!(sanitized.forced_mode_override, Some(ToolleryMode::Disabled));
        assert_eq!(sanitized.config.mode, ToolleryMode::GateTest);
        assert_eq!(
            sanitized.config.embedding.base_url,
            "https://embedding.example.com/v1"
        );
        assert_eq!(sanitized.config.embedding.model, "custom-embedding");
        assert!(sanitized.config.embedding.api_key.is_none());
    }

    #[test]
    fn remote_embedding_without_base_url_forces_disabled() {
        let mut config = ToolleryConfig::default();
        config.embedding.base_url.clear();
        config.embedding.api_key = Some("explicit-key".to_string());

        let sanitized = sanitized_config(Some(config));

        assert_eq!(sanitized.forced_mode_override, Some(ToolleryMode::Disabled));
        assert_eq!(sanitized.config.mode, ToolleryMode::GateTest);
    }

    #[test]
    fn explicit_host_embedding_does_not_require_remote_api_key() {
        let mut config = ToolleryConfig::default();
        config.embedding.kind = engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("huawei-label-analyzer".to_string());
        config.embedding.backend_id = Some("doc-embedding-v1".to_string());
        config.embedding.dimension = Some(2);
        config.embedding.api_key = None;

        let sanitized = sanitized_config(Some(config));

        assert_eq!(sanitized.forced_mode_override, None);
        assert_eq!(sanitized.config.mode, ToolleryMode::GateTest);
    }

    struct PreflightEmbeddingProvider;

    impl PluginEmbeddingProvider for PreflightEmbeddingProvider {
        fn embed(&self, request: crate::host_services::PluginEmbeddingRequest) -> crate::host_services::PluginEmbeddingFuture<'_> {
            Box::pin(async move {
                Ok(crate::host_services::PluginEmbeddingResponse {
                    schema_version: 1, provider_id: "private-provider-id".into(),
                    backend_id: "private-backend-id".into(), vectors: vec![vec![1.0, 0.0]; request.texts.len()],
                })
            })
        }
    }

    #[test]
    fn host_embedding_without_registered_provider_returns_safe_configuration_error() {
        let state = EngineState::new().unwrap();
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("not-created");
        let mut config = ToolleryConfig::default();
        config.embedding.kind = engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("private-provider-id".to_string());
        config.embedding.backend_id = Some("private-backend-id".to_string());
        config.embedding.dimension = Some(2);
        let request = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "host-provider-missing".to_string(),
            workspace_dir: Some(data.clone()),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };

        let response = state.handle(&serde_json::to_string(&request).unwrap());

        assert!(!response.ok);
        assert!(!data.exists(), "known missing provider must fail before creating catalog artifacts");
        assert!(state.catalog_stores.lock().unwrap().is_empty());
        assert_eq!(
            response.error.as_deref(),
            Some("toollery configuration error: Host embedding provider is not registered")
        );
        let serialized = serde_json::to_string(&response).unwrap();
        assert!(!serialized.contains("private-provider-id"));
        assert!(!serialized.contains("private-backend-id"));
        assert!(state.session_state("host-provider-missing").is_err());
        for _ in 0..3 {
            assert!(!state.handle(&serde_json::to_string(&request).unwrap()).ok);
        }
        assert!(!data.exists());
        state.bind_host_services(&PluginHostServices::default().with_embedding(Arc::new(PreflightEmbeddingProvider))).unwrap();
        let registered = state.handle(&serde_json::to_string(&request).unwrap());
        assert!(registered.ok, "{:?}", registered.error);
        state.bind_host_services(&PluginHostServices::default()).unwrap();
        let revoked = state.handle(&serde_json::to_string(&request).unwrap());
        assert_eq!(revoked.error.as_deref(), Some("toollery configuration error: Host embedding provider is not registered"));

    }

    #[test]
    fn host_embedding_with_invalid_batch_size_returns_safe_configuration_error() {
        let state = EngineState::new().unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.kind = engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("private-provider-id".to_string());
        config.embedding.backend_id = Some("private-backend-id".to_string());
        config.embedding.dimension = Some(2);
        config.embedding.max_batch_size = Some(257);
        let request = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "host-batch-size-invalid".to_string(),
            workspace_dir: Some(PathBuf::from(".")),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };

        let response = state.handle(&serde_json::to_string(&request).unwrap());

        assert!(!response.ok);
        assert_eq!(
            response.error.as_deref(),
            Some(
                "toollery configuration error: Host embedding max_batch_size must be between 1 and 256"
            )
        );
        let serialized = serde_json::to_string(&response).unwrap();
        assert!(!serialized.contains("private-provider-id"));
        assert!(!serialized.contains("private-backend-id"));
        assert!(state.session_state("host-batch-size-invalid").is_err());
    }

    #[test]
    fn host_embedding_with_invalid_identity_returns_safe_configuration_error() {
        let state = EngineState::new().unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.kind = engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("   ".to_string());
        config.embedding.backend_id = Some("private-backend-id".to_string());
        config.embedding.dimension = Some(2);
        let request = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "host-identity-invalid".to_string(),
            workspace_dir: Some(PathBuf::from(".")),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };

        let response = state.handle(&serde_json::to_string(&request).unwrap());

        assert!(!response.ok);
        assert_eq!(
            response.error.as_deref(),
            Some(
                "toollery configuration error: Host embedding requires non-empty provider_id and backend_id plus a non-zero dimension"
            )
        );
        let serialized = serde_json::to_string(&response).unwrap();
        assert!(!serialized.contains("private-backend-id"));
        assert!(state.session_state("host-identity-invalid").is_err());
    }

    #[test]
    fn explicit_blank_embedding_api_key_forces_disabled() {
        let _guard = EnvVarGuard::set("DASHSCOPE_API_KEY", Some("sk-env-should-not-be-used"));
        let mut config = ToolleryConfig::default();
        config.embedding.api_key = Some("   ".to_string());

        let sanitized = sanitized_config(Some(config));

        assert_eq!(sanitized.forced_mode_override, Some(ToolleryMode::Disabled));
        assert!(sanitized.config.embedding.api_key.is_none());
    }

    #[test]
    fn explicit_empty_embedding_api_key_keeps_session_disabled_after_set_mode() {
        let state = EngineState::new().unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.model = "custom-embedding".to_string();
        config.embedding.api_key = None;
        let init_req = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "s-empty-key".to_string(),
            workspace_dir: Some(PathBuf::from(".")),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };
        let init_resp = state.handle(&serde_json::to_string(&init_req).unwrap());
        assert!(init_resp.ok);
        assert_eq!(init_resp.mode, protocol::ToolleryModeWire::Disabled);
        let session = state
            .session_state("s-empty-key")
            .expect("disabled session should be registered");
        assert!(session.runtime.is_none());

        let set_mode_req = ToolSearchRequest {
            op: ToolSearchOp::SetMode,
            config: None,
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            ..init_req
        };
        let set_mode_resp = state.handle(&serde_json::to_string(&set_mode_req).unwrap());
        assert!(set_mode_resp.ok);
        assert_eq!(set_mode_resp.mode, protocol::ToolleryModeWire::Disabled);
    }

    #[test]
    fn legacy_default_config_does_not_use_dashscope_fallback() {
        let _guard = EnvVarGuard::set("DASHSCOPE_API_KEY", Some("sk-env-fallback"));

        let sanitized = sanitized_config(None);

        assert_eq!(sanitized.forced_mode_override, Some(ToolleryMode::Disabled));
        assert!(sanitized.config.embedding.api_key.is_none());
    }

    #[test]
    fn decide_without_capabilities_skips_toollery_recall() {
        let state = engine_state_with_managed_http();
        let workspace = tempfile::tempdir().unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.api_key = Some("sk-test".to_string());
        let req = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "s1".to_string(),
            workspace_dir: Some(workspace.path().to_path_buf()),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: Some(CapabilitySnapshotWire {
                active_tools: vec!["load_skill".to_string()],
                visible_skills: vec!["alpha".to_string()],
                agent_role: "main".to_string(),
                parent_session_id: None,
                device_type: "desktop".to_string(),
                runs_on: vec!["desktop".to_string()],
                capability_fingerprint: "fixture".to_string(),
                catalog: Default::default(),
            }),
            generated_proxy_catalog: None,
        };
        assert!(state.handle(&serde_json::to_string(&req).unwrap()).ok);
        let req = ToolSearchRequest {
            op: ToolSearchOp::Decide,
            query: Some(QueryEmbeddingInput::for_main_agent("search files")),
            capabilities: None,
            ..req
        };
        let resp = state.handle(&serde_json::to_string(&req).unwrap());
        assert!(resp.ok);
        assert_eq!(resp.mode, protocol::ToolleryModeWire::DryRun);
        assert!(resp.decision.is_none());
        assert!(resp.apply.is_none());
        let diagnostic = resp.diagnostic.expect("diagnostic");
        assert_eq!(diagnostic.skip_reason, vec!["capabilities_missing"]);
        assert_eq!(
            diagnostic.error_kind.as_deref(),
            Some("capabilities_missing")
        );
    }

    #[test]
    fn remote_embedding_requires_host_managed_http_capability() {
        let state = EngineState::new().unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.api_key = Some("sk-test".to_string());
        let request = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "missing-managed-http".to_string(),
            workspace_dir: Some(PathBuf::from(".")),
            manuals_dir: None,
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: None,
            generated_proxy_catalog: None,
        };

        let response = state.handle(&serde_json::to_string(&request).unwrap());

        assert!(!response.ok);
        assert_eq!(
            response.error.as_deref(),
            Some("toollery remote embedding requires host-managed HTTP capability")
        );
    }

    #[test]
    fn recall_unavailable_fallbacks_skip_toollery_decision() {
        assert!(should_skip_toollery_decision(&[
            "index_not_ready".to_string()
        ]));
        assert!(should_skip_toollery_decision(&[
            "embedding_fallback: invalid embedding api key".to_string()
        ]));
        assert!(!should_skip_toollery_decision(&[
            "some_other_fallback".to_string()
        ]));
    }

    #[test]
    fn diagnostic_reason_is_bounded_and_redacted() {
        let reason = sanitize_diagnostic_reason(format!(
            "embedding_fallback: authorization bearer api_key {}",
            "x".repeat(700)
        ));
        assert!(reason.contains("[redacted-field]"));
        assert!(reason.len() <= 515);
        assert!(!reason.contains("api_key"));
        assert!(!reason.contains("authorization"));
        assert!(!reason.contains("bearer"));
    }

    #[test]
    fn diagnostic_reason_redacts_provider_secret_error_body() {
        let state = EngineState::new().unwrap();
        let manuals = tempfile::tempdir().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(manuals.path().join("tools")).unwrap();
        std::fs::create_dir_all(manuals.path().join("skills")).unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.api_key = Some("sk-test".to_string());
        let hub = Arc::new(ManualResourceHub::new(
            Some(manuals.path().to_path_buf()),
            ToolDomains::all(),
            Arc::new(RwLock::new(None)),
        ));
        let runtime = state.runtime.block_on(async {
            let runtime = assemble_runtime_with_persistence(
                config,
                managed_test_client(),
                hub,
                workspace.path().to_path_buf(),
                Some(workspace.path().join("toollery-index")),
            )
            .expect("runtime assembly")
            .expect("runtime");
            runtime.index_service.finish_refresh_ok(1).await;
            runtime
        });

        let diagnostic = state.runtime.block_on(toollery_diagnostic(
            &runtime,
            vec!["embedding_fallback: Incorrect API key provided: sk-test-secret".to_string()],
        ));
        let text = serde_json::to_string(&diagnostic).unwrap();

        assert!(text.contains("embedding_fallback"));
        assert!(!text.contains("Incorrect API key"));
        assert!(!text.contains("sk-test-secret"));
    }

    #[test]
    fn diagnostic_includes_refresh_failure_state() {
        let state = engine_state_with_managed_http();
        let workspace = tempfile::tempdir().unwrap();
        let manuals = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(manuals.path().join("tools")).unwrap();
        std::fs::create_dir_all(manuals.path().join("skills")).unwrap();
        let mut config = ToolleryConfig::default();
        config.embedding.base_url = "https://embedding.example.com/v1".to_string();
        config.embedding.api_key = Some("sk-test".to_string());
        let req = ToolSearchRequest {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            op: ToolSearchOp::InitSession,
            session_id: "s-refresh".to_string(),
            workspace_dir: Some(workspace.path().to_path_buf()),
            manuals_dir: Some(manuals.path().to_path_buf()),
            persistence_dir: None,
            config: Some(config),
            mode_override: Some(protocol::ToolleryModeWire::DryRun),
            tool_domains: Some(ToolDomains::all()),
            query: None,
            capabilities: Some(CapabilitySnapshotWire {
                active_tools: vec!["load_skill".to_string()],
                visible_skills: vec!["alpha".to_string()],
                agent_role: "main".to_string(),
                parent_session_id: None,
                device_type: "desktop".to_string(),
                runs_on: vec!["desktop".to_string()],
                capability_fingerprint: "fixture".to_string(),
                catalog: Default::default(),
            }),
            generated_proxy_catalog: None,
        };
        assert!(state.handle(&serde_json::to_string(&req).unwrap()).ok);
        let runtime = state
            .session_state("s-refresh")
            .expect("session state")
            .runtime
            .expect("runtime");
        state.runtime.block_on(async {
            for _ in 0..50 {
                let status = runtime.index_service.refresh_status().await;
                if status.attempt_count > 0 && !status.in_progress {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert!(
                runtime
                    .index_service
                    .try_begin_refresh("initial", 0, 1, 2, std::time::Duration::ZERO)
                    .await
            );
            runtime
                .index_service
                .finish_refresh_error(&anyhow::anyhow!(
                    "embedding API returned 401: Incorrect API key provided: sk-test-secret"
                ))
                .await;
        });

        let diagnostic = state.runtime.block_on(toollery_diagnostic(
            &runtime,
            vec!["index_not_ready".to_string()],
        ));
        assert_eq!(diagnostic.error_kind.as_deref(), Some("index_not_ready"));
        assert_eq!(diagnostic.refresh_error_kind.as_deref(), Some("embedding"));
        assert_eq!(diagnostic.refresh_candidate_proxy_doc_count, 2);
        assert!(diagnostic
            .refresh_error
            .as_deref()
            .unwrap_or_default()
            .contains("embedding refresh failed: HTTP 401"));
        assert!(!diagnostic
            .refresh_error
            .as_deref()
            .unwrap_or_default()
            .contains("Incorrect API key"));
        assert!(!diagnostic
            .refresh_error
            .as_deref()
            .unwrap_or_default()
            .contains("sk-test-secret"));
    }

    #[test]
    fn builtin_tool_search_reuses_engine_handler() {
        let builtin = ToolleryBuiltin::new().expect("builtin");

        let output = builtin.tool_search("{not-json").expect("tool_search");
        let response: ToolSearchResponse = serde_json::from_str(&output).expect("response JSON");

        assert!(!response.ok);
        assert!(response
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("invalid request JSON"));
    }

    #[tokio::test]
    async fn builtin_drop_inside_tokio_runtime_does_not_panic() {
        let result = tokio::spawn(async {
            let builtin = ToolleryBuiltin::new().expect("builtin");
            drop(builtin);
        })
        .await;

        assert!(result.is_ok(), "builtin drop panicked: {result:?}");
    }

    #[test]
    fn disabled_builtin_returns_error_response_instead_of_panicking() {
        let builtin = DisabledToolleryBuiltin {
            reason: "test init failure",
        };

        let output = builtin.tool_search("{}").expect("tool_search");
        let response: ToolSearchResponse = serde_json::from_str(&output).expect("response JSON");

        assert!(!response.ok);
        assert!(response
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("test init failure"));
    }
}
