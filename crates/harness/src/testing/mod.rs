//! Shared deterministic provider for B/C contract tests. Use with ReactRuntime;
//! stream exercises the native aggregation path, never returns Unsupported.
use openjiuwen_core::{
    common::exception::{build_error_with_params, BaseError, StatusCode},
    models::{AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient},
    tools::ToolInfo,
};
use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{Arc, Mutex},
};
#[derive(Clone)]
pub struct ScriptedModel {
    replies: Arc<Mutex<VecDeque<AssistantMessage>>>,
    pub requests: Arc<Mutex<Vec<(Vec<BaseMessage>, Vec<ToolInfo>)>>>,
}
impl ScriptedModel {
    pub fn new(replies: Vec<AssistantMessage>) -> Self {
        Self {
            replies: Arc::new(Mutex::new(replies.into())),
            requests: Arc::new(Mutex::new(vec![])),
        }
    }
    fn next(
        &self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.requests
            .lock()
            .unwrap()
            .push((messages.to_vec(), tools.unwrap_or_default().to_vec()));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            // Script exhaustion is deterministic: the script will not grow on a
            // retry, so keep it explicit-terminal under the W4-B default flip.
            .ok_or_else(|| {
                build_error_with_params(
                    StatusCode::ModelCallFailed,
                    "script exhausted",
                    std::collections::HashMap::from([(
                        "retriable".to_string(),
                        serde_json::json!(false),
                    )]),
                )
            })
    }
}
#[async_trait::async_trait]
impl BaseModelClient for ScriptedModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.next(messages, tools)
    }
    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let result = self.next(messages, tools).map(|m| {
            let mut c = AssistantMessageChunk::empty();
            c.content = Some(m.content_str());
            c.tool_calls = m.tool_calls.map(|mut calls| {
                for (i, call) in calls.iter_mut().enumerate() {
                    call.index = Some(i as u32);
                }
                calls
            });
            c.reasoning_content = m.reasoning_content;
            c.usage_metadata = m.usage_metadata;
            c.finish_reason = m.finish_reason;
            c
        });
        Box::pin(futures::stream::iter(vec![result]))
    }
}

/// Reusable, one-shot fault store. Every lease operation delegates to the real
/// store; only the selected event's commit fails before reaching that store.
pub struct FaultInjectingStore {
    pub inner: Arc<dyn crate::runtime::store::SessionStore>,
    pub fail_event: Mutex<Option<String>>,
}
impl FaultInjectingStore {
    pub fn new(inner: Arc<dyn crate::runtime::store::SessionStore>, event: &str) -> Self {
        Self {
            inner,
            fail_event: Mutex::new(Some(event.into())),
        }
    }
    fn check(&self, s: &crate::runtime::ExecutionSnapshot) -> crate::runtime::Result<()> {
        let mut fail = self.fail_event.lock().unwrap();
        if fail
            .as_ref()
            .is_some_and(|kind| s.outbox.last().is_some_and(|e| &e.kind == kind))
        {
            fail.take();
            return Err(crate::runtime::RuntimeError::new(
                crate::runtime::ErrorKind::Storage,
                "injected commit failure",
            ));
        }
        Ok(())
    }
}
impl crate::runtime::store::SessionStore for FaultInjectingStore {
    fn load_run(
        &self,
        identity: &crate::runtime::RunIdentity,
    ) -> crate::runtime::Result<Option<crate::runtime::ExecutionSnapshot>> {
        self.inner.load_run(identity)
    }
    fn load(
        &self,
        session: &str,
    ) -> crate::runtime::Result<Option<crate::runtime::ExecutionSnapshot>> {
        self.inner.load(session)
    }
    fn commit(
        &self,
        s: &crate::runtime::ExecutionSnapshot,
        expected: u64,
    ) -> crate::runtime::Result<()> {
        self.check(s)?;
        self.inner.commit(s, expected)
    }
    fn acquire_lease(
        &self,
        s: &str,
        w: &str,
        n: u64,
        t: u64,
    ) -> crate::runtime::Result<crate::runtime::lease::WorkerLease> {
        self.inner.acquire_lease(s, w, n, t)
    }
    fn renew_lease(
        &self,
        l: &crate::runtime::lease::WorkerLease,
        n: u64,
        t: u64,
    ) -> crate::runtime::Result<crate::runtime::lease::WorkerLease> {
        self.inner.renew_lease(l, n, t)
    }
    fn release_lease(&self, l: &crate::runtime::lease::WorkerLease) -> crate::runtime::Result<()> {
        self.inner.release_lease(l)
    }
    fn commit_with_lease(
        &self,
        s: &crate::runtime::ExecutionSnapshot,
        e: u64,
        l: &crate::runtime::lease::WorkerLease,
        n: u64,
    ) -> crate::runtime::Result<()> {
        self.check(s)?;
        self.inner.commit_with_lease(s, e, l, n)
    }
}
