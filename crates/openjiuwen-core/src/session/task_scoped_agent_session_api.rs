//! Task-scoped agent session façade — mirrors Java
//! `com.openjiuwen.core.session.TaskScopedAgentSessionApi`.
//!
//! Extension-layer session over [`AgentSessionApi`](super::agent_session::AgentSessionApi):
//! task-scoped stream routing, deferred checkpoint (via
//! [`SessionStreamRefRegistry`](super::session_stream_ref_registry::SessionStreamRefRegistry)),
//! attrs KV, preRun hooks, Builder/create, and stream-reopen helpers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::common::exception::BaseError;
use crate::session::agent_session::{AgentCard, AgentSessionApi};
use crate::session::checkpointer::SessionSnapshot;
use crate::session::session_stream_ref_registry::SessionStreamRefRegistry;
use crate::session::stream::{OutputSchema, StreamMode};

/// Hook invoked after `AgentSessionApi::pre_run` (mirrors Java `onPreRun`).
pub type TaskScopedPreRunHook =
    Arc<dyn Fn(&TaskScopedAgentSessionApi, Option<&serde_json::Value>) + Send + Sync>;

/// Extension-layer session façade. Mirrors Java `TaskScopedAgentSessionApi`.
pub struct TaskScopedAgentSessionApi {
    inner: Arc<AgentSessionApi>,
    task_writers: Mutex<HashMap<String, crate::session::stream_emitter::StreamWriter>>,
    current_task_id: Mutex<Option<String>>,
    attrs: Mutex<HashMap<String, serde_json::Value>>,
    pre_run_hooks: Mutex<Vec<TaskScopedPreRunHook>>,
}

/// Fluent construction (mirrors Java `TaskScopedAgentSessionApi.Builder`).
pub struct TaskScopedAgentSessionApiBuilder {
    session_id: Option<String>,
    envs: Option<HashMap<String, serde_json::Value>>,
    card: AgentCard,
    stream_modes: Option<Vec<StreamMode>>,
    attrs: HashMap<String, serde_json::Value>,
    pre_run_hooks: Vec<TaskScopedPreRunHook>,
}

impl TaskScopedAgentSessionApiBuilder {
    pub fn session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn envs(mut self, envs: HashMap<String, serde_json::Value>) -> Self {
        self.envs = Some(envs);
        self
    }

    pub fn card(mut self, card: AgentCard) -> Self {
        self.card = card;
        self
    }

    pub fn stream_modes(mut self, stream_modes: Vec<StreamMode>) -> Self {
        self.stream_modes = Some(stream_modes);
        self
    }

    pub fn attr(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        let key = key.into();
        if !key.trim().is_empty() && !value.is_null() {
            self.attrs.insert(key, value);
        }
        self
    }

    pub fn attrs(mut self, values: HashMap<String, serde_json::Value>) -> Self {
        for (key, value) in values {
            self = self.attr(key, value);
        }
        self
    }

    pub fn on_pre_run(mut self, hook: TaskScopedPreRunHook) -> Self {
        self.pre_run_hooks.push(hook);
        self
    }

    pub fn build(self) -> TaskScopedAgentSessionApi {
        let api = AgentSessionApi::with_envs_card_modes(
            self.session_id.as_deref(),
            self.envs.as_ref(),
            self.card,
            self.stream_modes,
        );
        TaskScopedAgentSessionApi {
            inner: Arc::new(api),
            task_writers: Mutex::new(HashMap::new()),
            current_task_id: Mutex::new(None),
            attrs: Mutex::new(self.attrs),
            pre_run_hooks: Mutex::new(self.pre_run_hooks),
        }
    }
}

impl TaskScopedAgentSessionApi {
    pub fn builder() -> TaskScopedAgentSessionApiBuilder {
        TaskScopedAgentSessionApiBuilder {
            session_id: None,
            envs: None,
            card: AgentCard::None,
            stream_modes: None,
            attrs: HashMap::new(),
            pre_run_hooks: Vec::new(),
        }
    }

    pub fn create(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
    ) -> Self {
        let mut builder = Self::builder().card(card);
        if let Some(sid) = session_id {
            builder = builder.session_id(sid);
        }
        if let Some(envs) = envs {
            builder = builder.envs(envs.clone());
        }
        builder.build()
    }

    pub fn create_with_stream_modes(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
        stream_modes: Vec<StreamMode>,
    ) -> Self {
        let mut builder = Self::builder().card(card).stream_modes(stream_modes);
        if let Some(sid) = session_id {
            builder = builder.session_id(sid);
        }
        if let Some(envs) = envs {
            builder = builder.envs(envs.clone());
        }
        builder.build()
    }

    pub fn from_inner(inner: Arc<AgentSessionApi>) -> Self {
        Self {
            inner,
            task_writers: Mutex::new(HashMap::new()),
            current_task_id: Mutex::new(None),
            attrs: Mutex::new(HashMap::new()),
            pre_run_hooks: Mutex::new(Vec::new()),
        }
    }

    pub fn new(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Self {
        if stream_modes.is_some() {
            Self::create_with_stream_modes(session_id, envs, card, stream_modes.unwrap())
        } else {
            Self::create(session_id, envs, card)
        }
    }

    pub fn session_id(&self) -> &str {
        self.inner.session_id()
    }

    pub fn get_inner(&self) -> &AgentSessionApi {
        &self.inner
    }

    pub fn inner_arc(&self) -> Arc<AgentSessionApi> {
        Arc::clone(&self.inner)
    }

    // ---- attrs (mirrors Java getAttr/putAttr/...) ----

    pub fn get_attr(&self, key: &str) -> Option<serde_json::Value> {
        if key.is_empty() {
            return None;
        }
        self.attrs
            .lock()
            .expect("attrs mutex poisoned")
            .get(key)
            .cloned()
    }

    pub fn get_attr_or(&self, key: &str, default: serde_json::Value) -> serde_json::Value {
        self.get_attr(key).unwrap_or(default)
    }

    pub fn get_attr_typed<T>(&self, key: &str) -> Option<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.get_attr(key)
            .and_then(|v| serde_json::from_value(v).ok())
    }

    pub fn put_attr(&self, key: &str, value: Option<serde_json::Value>) {
        if key.trim().is_empty() {
            return;
        }
        let mut attrs = self.attrs.lock().expect("attrs mutex poisoned");
        match value {
            None | Some(serde_json::Value::Null) => {
                attrs.remove(key);
            }
            Some(v) => {
                attrs.insert(key.to_string(), v);
            }
        }
    }

    pub fn get_attrs(&self) -> HashMap<String, serde_json::Value> {
        self.attrs
            .lock()
            .expect("attrs mutex poisoned")
            .clone()
    }

    pub fn has_attr(&self, key: &str) -> bool {
        !key.is_empty()
            && self
                .attrs
                .lock()
                .expect("attrs mutex poisoned")
                .contains_key(key)
    }

    // ---- preRun hooks ----

    pub fn add_pre_run_hook(&self, hook: TaskScopedPreRunHook) {
        self.pre_run_hooks
            .lock()
            .expect("pre_run_hooks mutex poisoned")
            .push(hook);
    }

    /// Mirrors Java `preRun(inputs)` — inner pre_run then registered hooks.
    pub async fn pre_run(
        &self,
        inputs: Option<&serde_json::Value>,
    ) -> Result<bool, BaseError> {
        let did = self.inner.pre_run(inputs).await?;
        let hooks: Vec<_> = self
            .pre_run_hooks
            .lock()
            .expect("pre_run_hooks mutex poisoned")
            .clone();
        for hook in hooks {
            hook(self, inputs);
        }
        Ok(did)
    }

    // ---- task-scoped writers ----

    pub fn bind_task_writer(
        &self,
        task_id: &str,
        writer: crate::session::stream_emitter::StreamWriter,
    ) {
        if task_id.is_empty() {
            return;
        }
        self.task_writers
            .lock()
            .expect("task_writers mutex poisoned")
            .insert(task_id.to_string(), writer);
    }

    pub fn unbind_task_writer(&self, task_id: &str) {
        if task_id.is_empty() {
            return;
        }
        self.task_writers
            .lock()
            .expect("task_writers mutex poisoned")
            .remove(task_id);
    }

    pub fn bind_stream_task_writer(&self, task_id: &str) {
        if let Some(w) = self
            .inner
            .get_inner()
            .stream_writer_manager()
            .get_output_writer()
        {
            self.bind_task_writer(task_id, w);
        }
    }

    pub fn set_current_task(&self, task_id: Option<&str>) {
        *self
            .current_task_id
            .lock()
            .expect("current_task_id mutex poisoned") = task_id.map(|s| s.to_string());
    }

    pub fn clear_current_task(&self) {
        *self
            .current_task_id
            .lock()
            .expect("current_task_id mutex poisoned") = None;
    }

    fn resolve_output_writer(
        &self,
        task_id: Option<&str>,
    ) -> Option<crate::session::stream_emitter::StreamWriter> {
        if let Some(task_id) = task_id {
            if let Some(w) = self
                .task_writers
                .lock()
                .expect("task_writers mutex poisoned")
                .get(task_id)
            {
                return Some(crate::session::stream_emitter::StreamWriter::new(
                    w.mode(),
                    self.inner
                        .get_inner()
                        .stream_writer_manager()
                        .get_stream_emitter(),
                ));
            }
        }
        self.inner
            .get_inner()
            .stream_writer_manager()
            .get_output_writer()
    }

    pub fn current_task_id(&self) -> Option<String> {
        self.current_task_id
            .lock()
            .expect("current_task_id mutex poisoned")
            .clone()
    }

    pub async fn write_stream_for_task(
        &self,
        task_id: Option<&str>,
        data: OutputSchema,
    ) -> Result<(), BaseError> {
        if let Some(w) = self.resolve_output_writer(task_id) {
            w.write(data).await?;
        }
        Ok(())
    }

    pub fn write_stream_for_task_sync(
        &self,
        task_id: Option<&str>,
        data: OutputSchema,
    ) -> Result<(), BaseError> {
        if let Some(w) = self.resolve_output_writer(task_id) {
            w.write_sync(data)?;
        }
        Ok(())
    }

    pub async fn write_stream(&self, data: OutputSchema) -> Result<(), BaseError> {
        let task_id = self.current_task_id();
        self.write_stream_for_task(task_id.as_deref(), data).await
    }

    pub fn write_stream_sync(&self, data: OutputSchema) -> Result<(), BaseError> {
        let task_id = self.current_task_id();
        self.write_stream_for_task_sync(task_id.as_deref(), data)
    }

    // ---- stream-emitter state + reopen ----

    pub fn stream_emitter_is_closed(&self) -> bool {
        Self::stream_emitter_is_closed_for(self.get_inner())
    }

    pub fn reopen_stream(&self) {
        Self::reopen_stream_for(self.get_inner());
    }

    pub fn reopen_stream_if_needed(&self) {
        Self::reopen_stream_if_needed_for(self.get_inner());
    }

    /// Mirrors Java `streamEmitterIsClosed(AgentSessionApi session)`.
    pub fn stream_emitter_is_closed_for(session: &AgentSessionApi) -> bool {
        let emitter = session
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter();
        emitter.is_closed()
    }

    /// Mirrors Java `reopenStreamIfNeeded(AgentSessionApi session)`.
    pub fn reopen_stream_if_needed_for(session: &AgentSessionApi) {
        let emitter = session
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter();
        let queue = emitter.get_stream_queue();
        let emitter_closed = emitter.is_closed();
        let queue_closed = queue.is_closed();
        if !emitter_closed && !queue_closed {
            session.reset_run_state();
            return;
        }
        if queue_closed {
            queue.reopen();
        }
        if emitter_closed {
            emitter.reopen();
        }
        session.reset_run_state();
        log::info!(
            "[TASK-SESSION] reopened sessionId={}, emitterClosed={}, queueClosed={}",
            session.session_id(),
            emitter_closed,
            queue_closed
        );
    }

    /// Mirrors Java `reopenStream(AgentSessionApi session)`.
    pub fn reopen_stream_for(session: &AgentSessionApi) {
        let emitter = session
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter();
        let queue = emitter.get_stream_queue();
        if queue.is_closed() {
            queue.reopen();
        }
        if emitter.is_closed() {
            emitter.reopen();
        }
        session.reset_run_state();
        log::debug!(
            "[TASK-SESSION] reopenStream sessionId={}",
            session.session_id()
        );
    }

    pub fn is_post_done(&self) -> bool {
        self.inner.is_post_done()
    }

    pub fn reset_run_state(&self) {
        self.inner.reset_run_state();
    }

    pub fn take_stream_receiver(&self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.inner.take_stream_receiver()
    }

    // ---- deferred-checkpoint post_run ----

    /// Post-run: defer emitter-close **and** checkpoint while sibling parallel
    /// streams hold refs. Mirrors Java `postRun()` override.
    ///
    /// Returns `(closed, checkpointed)`.
    pub async fn post_run(
        &self,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<(bool, bool), BaseError> {
        let refs = SessionStreamRefRegistry::get_ref_count(self.session_id());
        if refs > 0 {
            self.inner.cas_mark_post_done();
            log::debug!(
                "[TASK-SESSION] postRun deferred emitter-close/checkpoint sessionId={}, refs={}",
                self.session_id(),
                refs
            );
            return Ok((false, false));
        }
        self.inner.cas_mark_post_done();
        let closed = self.inner.close_emitter_if_open().await;
        self.run_checkpoint(snapshot_builder).await?;
        Ok((closed, true))
    }

    /// Mirrors `flushCheckpointIfIdle()`.
    pub async fn flush_checkpoint_if_idle(
        &self,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<bool, BaseError> {
        if SessionStreamRefRegistry::get_ref_count(self.session_id()) > 0 {
            return Ok(false);
        }
        if !self.is_post_done() {
            return Ok(false);
        }
        let _ = self.inner.close_emitter_if_open().await;
        self.run_checkpoint(snapshot_builder).await?;
        Ok(true)
    }

    async fn run_checkpoint(
        &self,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<(), BaseError> {
        if self.inner.run_checkpoint_post_agent_execute().is_ok() {
            return Ok(());
        }
        self.inner.save_checkpoint(snapshot_builder).await
    }

    pub fn ensure(session: Arc<AgentSessionApi>) -> Self {
        Self::from_inner(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::message::BaseMessage;
    use crate::session::checkpointer::SessionSnapshot;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn sample_messages() -> Vec<BaseMessage> {
        vec![BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("hi".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }]
    }

    fn snapshot_builder(msgs: Vec<BaseMessage>) -> Arc<dyn Fn() -> SessionSnapshot + Send + Sync> {
        Arc::new(move || SessionSnapshot::from_messages(&msgs))
    }

    #[test]
    fn builder_registers_attrs_and_pre_run_hook() {
        let seen_device = Arc::new(AtomicBool::new(false));
        let seen_flag = Arc::clone(&seen_device);
        let session = TaskScopedAgentSessionApi::builder()
            .session_id("attrs-session")
            .attr("deviceId", serde_json::json!("dev-1"))
            .attrs(HashMap::from([(
                "vtId".to_string(),
                serde_json::json!("vt-9"),
            )]))
            .on_pre_run(Arc::new(move |s, _| {
                if s.get_attr("deviceId") == Some(serde_json::json!("dev-1")) {
                    seen_flag.store(true, Ordering::SeqCst);
                }
            }))
            .build();

        assert_eq!(
            session.get_attr("deviceId"),
            Some(serde_json::json!("dev-1"))
        );
        assert_eq!(session.get_attr_typed::<String>("vtId"), Some("vt-9".to_string()));

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            session.pre_run(Some(&serde_json::json!({}))).await.unwrap();
        });
        assert!(seen_device.load(Ordering::SeqCst));

        session.put_attr("deviceId", Some(serde_json::json!("dev-2")));
        assert_eq!(
            session.get_attr_or("deviceId", serde_json::json!("missing")),
            serde_json::json!("dev-2")
        );
        assert!(session.has_attr("vtId"));
    }

    #[test]
    fn create_still_works_without_builder_extras() {
        let mut envs = HashMap::new();
        envs.insert("k".to_string(), serde_json::json!("v"));
        let session = TaskScopedAgentSessionApi::create(Some("c1"), Some(&envs), AgentCard::None);
        assert_eq!(session.session_id(), "c1");
        assert_eq!(session.get_inner().get_env("k").unwrap(), serde_json::json!("v"));
    }

    #[tokio::test]
    async fn task_scoped_task_writer_routing() {
        let cp = TaskScopedAgentSessionApi::new(Some("cockpit-route"), None, AgentCard::None, None);
        cp.set_current_task(Some("task-1"));
        cp.write_stream(OutputSchema::answer("routed"))
            .await
            .unwrap();
        let mut rx = cp.take_stream_receiver().expect("receiver");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.payload["output"], "routed");
    }

    #[tokio::test]
    async fn task_scoped_bind_stream_task_writer_isolates() {
        let cp = TaskScopedAgentSessionApi::new(Some("cockpit-bind"), None, AgentCard::None, None);
        cp.bind_stream_task_writer("task-x");
        cp.write_stream_for_task(Some("task-x"), OutputSchema::answer("tx"))
            .await
            .unwrap();
        cp.write_stream_for_task(Some("task-y"), OutputSchema::answer("ty"))
            .await
            .unwrap();
        let mut rx = cp.take_stream_receiver().expect("receiver");
        let f1 = rx.recv().await.expect("frame1");
        let f2 = rx.recv().await.expect("frame2");
        assert_eq!(f1.payload["output"], "tx");
        assert_eq!(f2.payload["output"], "ty");
    }

    #[tokio::test]
    async fn task_scoped_reopen_resets_state() {
        let cp =
            TaskScopedAgentSessionApi::new(Some("cockpit-reopen"), None, AgentCard::None, None);
        let emitter = cp
            .get_inner()
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter();
        emitter.close().await;
        assert!(cp.stream_emitter_is_closed());
        cp.reopen_stream();
        assert!(!cp.stream_emitter_is_closed());
        assert!(emitter.emit(OutputSchema::answer("again")).await.is_ok());
    }

    #[tokio::test]
    async fn task_scoped_reopen_if_needed_skips_when_open() {
        let cp =
            TaskScopedAgentSessionApi::new(Some("cockpit-if-needed"), None, AgentCard::None, None);
        cp.get_inner().pre_run(None).await.unwrap();
        assert!(cp.get_inner().is_pre_done());
        assert!(!cp.stream_emitter_is_closed());
        cp.reopen_stream_if_needed();
        assert!(!cp.stream_emitter_is_closed());
        assert!(!cp.get_inner().is_pre_done());
    }

    #[tokio::test]
    async fn task_scoped_post_run_defers_close_and_checkpoint_when_refs_present() {
        SessionStreamRefRegistry::clear();
        let cp = TaskScopedAgentSessionApi::new(Some("cockpit-defer"), None, AgentCard::None, None);
        let builder = snapshot_builder(sample_messages());
        SessionStreamRefRegistry::acquire("cockpit-defer");
        let (closed, checkpointed) = cp.post_run(builder.clone()).await.unwrap();
        assert!(!closed);
        assert!(!checkpointed);
        assert!(!cp.stream_emitter_is_closed());
        assert!(cp.is_post_done());
        SessionStreamRefRegistry::release("cockpit-defer");
        let flushed = cp.flush_checkpoint_if_idle(builder.clone()).await.unwrap();
        assert!(flushed);
    }

    #[tokio::test]
    async fn task_scoped_post_run_checkpoints_when_no_refs() {
        SessionStreamRefRegistry::clear();
        let cp =
            TaskScopedAgentSessionApi::new(Some("cockpit-no-defer"), None, AgentCard::None, None);
        let builder = snapshot_builder(sample_messages());
        let (closed, checkpointed) = cp.post_run(builder).await.unwrap();
        assert!(closed);
        assert!(checkpointed);
    }

    #[test]
    fn static_reopen_helpers_work_on_plain_agent_session_api() {
        let api = AgentSessionApi::with_id(Some("plain-reopen"));
        let emitter = api
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            emitter.close().await;
        });
        assert!(TaskScopedAgentSessionApi::stream_emitter_is_closed_for(&api));
        TaskScopedAgentSessionApi::reopen_stream_if_needed_for(&api);
        assert!(!TaskScopedAgentSessionApi::stream_emitter_is_closed_for(&api));
    }
}
