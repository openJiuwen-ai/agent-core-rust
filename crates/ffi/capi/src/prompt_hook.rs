//! Prompt hook: the C ABI counterpart of the C++ `RegisterPromptHook` surface.
//!
//! ## Why a rail, and why the writeback channel
//!
//! `openjiuwen-core` has no `PromptHook` type. It does, however, have a real
//! extension seam that is *invoked by the ReAct loop*:
//!
//! * [`openjiuwen_core::agents::rail::AgentRail::before_model_call`] —
//!   fired by `ReActAgent::railed_model_call` immediately before every model
//!   call (`react_agent.rs`, right before `effective_model_inputs`).
//! * [`openjiuwen_core::agents::stash_inputs`] — the
//!   sanctioned writeback channel. `AgentCallbackManager` calls
//!   `apply_pending_inputs(ctx)` right after the rail returns, and
//!   `effective_model_inputs` then builds the request from whatever is in
//!   `ctx.inputs`.
//!
//! Together those give byte-for-byte the C++ semantics: a hook observes the
//! outgoing `ModelCallInputs`, rewrites the `messages` array, and **the model
//! call uses the rewritten prompt**. No core change is required, and nothing is
//! faked — this is the same path `TaskScopedModelFilterRail` and
//! `ProviderHistorySanitizeRail` use in-tree.
//!
//! ## Lifetime / ownership
//!
//! Hooks are held in a process-global registry and looked up by the rail on each
//! call, so the rail holds **no** `Arc` to the hook state. Freeing a hook handle
//! therefore drops the last reference and runs the C `destroy` callback
//! immediately — no dangling pointers, no reliance on the owning agent's
//! lifetime.
//!
//! A rail must never break the model loop, so a failing hook is recorded in
//! `last_error` (readable via `openjiuwen_prompt_hook_last_error`) and the call
//! proceeds with the unmodified prompt.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use async_trait::async_trait;
use serde_json::Value;

use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use openjiuwen_core::agents::BaseAgent;
use openjiuwen_core::agents::stash_inputs;

use crate::abi::{
    clear_error, free_owned_json, take_owned_json, OpenJiuwenError, OpenJiuwenJsonView,
    OpenJiuwenOwnedJson, OpenJiuwenPromptHookCallbacks, OpenJiuwenPromptHookFn,
    OpenJiuwenUserdataDestroyFn, STATUS_OK,
};
use crate::agent::OpenJiuwenReactAgent;

tokio::task_local! { pub(crate) static REQUEST_ID: String; }
tokio::task_local! { pub(crate) static REQUEST_MESSAGES: Vec<Value>; }

/// Shared state behind an [`OpenJiuwenPromptHook`] handle.
pub struct PromptHookState {
    userdata: *mut c_void,
    before_model_call: OpenJiuwenPromptHookFn,
    destroy: Option<OpenJiuwenUserdataDestroyFn>,
    /// Semantic enable switch — `free`/`set_enabled(false)` stops the hook from
    /// being consulted without waiting for an in-flight model call to finish.
    enabled: AtomicBool,
    invocations: AtomicU64,
    modifications: AtomicU64,
    failures: AtomicU64,
    last_error: Mutex<Option<String>>,
}

// SAFETY: the C ABI contract states the callback (and `userdata`) may be
// invoked from any thread; nothing here is thread-affine.
unsafe impl Send for PromptHookState {}
unsafe impl Sync for PromptHookState {}

impl Drop for PromptHookState {
    fn drop(&mut self) {
        if let Some(destroy) = self.destroy {
            // SAFETY: `destroy` was supplied by the owner of `userdata`, and
            // `Drop` runs exactly once.
            unsafe { destroy(self.userdata) };
        }
    }
}

impl PromptHookState {
    fn record_error(&self, message: String) {
        self.failures.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = Some(message);
        }
    }
}

/// One entry in the process-global hook registry.
struct HookEntry {
    hook_id: u64,
    agent_key: u64,
    state: Arc<PromptHookState>,
}

fn hooks() -> &'static RwLock<Vec<HookEntry>> {
    static HOOKS: OnceLock<RwLock<Vec<HookEntry>>> = OnceLock::new();
    HOOKS.get_or_init(|| RwLock::new(Vec::new()))
}

/// C ABI handle for a registered prompt hook.
pub struct OpenJiuwenPromptHook {
    hook_id: u64,
    agent_id: String,
    #[allow(dead_code)]
    agent_identity: Arc<AtomicU64>,
    state: Arc<PromptHookState>,
}

impl OpenJiuwenPromptHook {
    /// Allocate a hook id.
    fn next_hook_id() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::SeqCst)
    }

    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    #[cfg(test)]
    fn test_agent_key(&self) -> u64 {
        self.agent_identity.load(Ordering::Relaxed)
    }

    pub fn is_enabled(&self) -> bool {
        self.state.enabled.load(Ordering::SeqCst)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.state.enabled.store(enabled, Ordering::SeqCst);
    }

    pub fn invocations(&self) -> u64 {
        self.state.invocations.load(Ordering::SeqCst)
    }

    pub fn modifications(&self) -> u64 {
        self.state.modifications.load(Ordering::SeqCst)
    }

    pub fn failures(&self) -> u64 {
        self.state.failures.load(Ordering::SeqCst)
    }

    pub fn last_error(&self) -> Option<String> {
        self.state
            .last_error
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "agent_id": self.agent_id,
            "enabled": self.is_enabled(),
            "invocations": self.invocations(),
            "modifications": self.modifications(),
            "failures": self.failures(),
            "last_error": self.last_error(),
        })
    }
}

impl Drop for OpenJiuwenPromptHook {
    /// Unregister from the registry so the `Arc<PromptHookState>` can drop (and
    /// thus run the C `destroy` callback). The dispatch rail stays installed on
    /// the agent and becomes a cheap no-op.
    fn drop(&mut self) {
        self.state.enabled.store(false, Ordering::SeqCst);
        if let Ok(mut hooks) = hooks().write() {
            hooks.retain(|entry| entry.hook_id != self.hook_id);
        }
    }
}

/// Register a prompt hook against `agent`, installing the dispatch rail on that
/// agent the first time.
pub fn register(
    agent: &OpenJiuwenReactAgent,
    callbacks: &OpenJiuwenPromptHookCallbacks,
) -> Result<OpenJiuwenPromptHook, String> {
    let before_model_call = callbacks
        .before_model_call
        .ok_or_else(|| "prompt hook before_model_call callback is null".to_string())?;
    let agent_id = agent.id.clone();
    if agent_id.is_empty() {
        return Err("prompt hook requires an agent with a non-empty id".to_string());
    }

    let hook_id = OpenJiuwenPromptHook::next_hook_id();
    let agent_identity = agent.prompt_hook_identity.clone();
    let agent_key = agent_identity.load(Ordering::Relaxed);
    let state = Arc::new(PromptHookState {
        userdata: callbacks.userdata,
        before_model_call,
        destroy: callbacks.destroy,
        enabled: AtomicBool::new(true),
        invocations: AtomicU64::new(0),
        modifications: AtomicU64::new(0),
        failures: AtomicU64::new(0),
        last_error: Mutex::new(None),
    });

    // Install the dispatch rail before publishing the hook, so a hook can never
    // be registered against an agent that will not fire it.
    install_rail(agent, agent_key)?;

    hooks()
        .write()
        .map_err(|_| "prompt hook registry lock poisoned".to_string())?
        .push(HookEntry {
            hook_id,
            agent_key,
            state: state.clone(),
        });

    Ok(OpenJiuwenPromptHook {
        hook_id,
        agent_id,
        agent_identity,
        state,
    })
}

pub(crate) fn install_rail(agent: &OpenJiuwenReactAgent, agent_key: u64) -> Result<(), String> {
    let _install_lock = agent
        .prompt_hook_rail_lock
        .lock()
        .map_err(|_| "prompt hook rail lock poisoned".to_string())?;
    if agent
        .prompt_hook_rail_installed
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let mut guard = agent.agent.blocking_lock();
        let result = agent
            .runtime
            .runtime
            .block_on(guard.register_rail(Box::new(PromptHookRail { agent_key })));
        drop(guard);
        if let Err(error) = result {
            agent
                .prompt_hook_rail_installed
                .store(false, Ordering::Release);
            return Err(error.message().to_string());
        }
    }
    Ok(())
}

/// The rail that dispatches `before_model_call` to every enabled hook bound to
/// its agent.
struct PromptHookRail {
    agent_key: u64,
}

#[async_trait]
impl AgentRail for PromptHookRail {
    /// Run ahead of the default (50) so later model-call rails observe the
    /// prompt this hook produced.
    fn priority(&self) -> i32 {
        200
    }

    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs.is_null() {
            return;
        }
        // Snapshot the matching hooks and release the lock before invoking any
        // C callback — a hook is allowed to register or free another hook.
        let matching: Vec<Arc<PromptHookState>> = match hooks().read() {
            Ok(hooks) => hooks
                .iter()
                .filter(|entry| entry.agent_key == self.agent_key)
                .filter(|entry| entry.state.enabled.load(Ordering::SeqCst))
                .map(|entry| entry.state.clone())
                .collect(),
            Err(_) => return,
        };
        let mut current = ctx.inputs.clone();
        if let Ok(id) = REQUEST_ID.try_with(Clone::clone) {
            if let Some(object) = current.as_object_mut() { object.insert("request_id".into(), Value::String(id)); }
        }
        let mut modified = false;
        if let Ok(examples) = REQUEST_MESSAGES.try_with(Clone::clone) {
            if !examples.is_empty() {
                if let Some(messages) = current.get_mut("messages").and_then(Value::as_array_mut) {
                    // few-shot 位于系统消息之后、真实历史之前；每次从原始输入生成，不写回会话。
                    let offset = messages.iter().take_while(|m| {
                        m.get("role").and_then(Value::as_str) == Some("system")
                    }).count();
                    messages.splice(offset..offset, examples);
                    modified = true;
                }
            }
        }
        for state in matching {
            match invoke_hook(&state, &current) {
                Ok(Some(next)) => {
                    state.modifications.fetch_add(1, Ordering::SeqCst);
                    current = next;
                    modified = true;
                }
                Ok(None) => {}
                Err(message) => state.record_error(message),
            }
        }
        if modified {
            // Replaces `ctx.inputs` via `apply_pending_inputs` right after this
            // rail returns, so the model call sees the hook's prompt.
            stash_inputs(current);
        }
    }
}

/// Invoke one hook. `Ok(None)` means "no modification"; `Ok(Some(v))` is the
/// replacement `ModelCallInputs`.
fn invoke_hook(state: &PromptHookState, current: &Value) -> Result<Option<Value>, String> {
    state.invocations.fetch_add(1, Ordering::SeqCst);
    let bytes = serde_json::to_vec(current).map_err(|e| e.to_string())?;
    let view = OpenJiuwenJsonView {
        data: bytes.as_ptr(),
        size: bytes.len(),
    };
    let mut output = OpenJiuwenOwnedJson::default();
    let mut error = OpenJiuwenError::default();
    // SAFETY: the callback is the C function the hook owner supplied; the
    // views/pointers are valid for the duration of the call.
    let status =
        unsafe { (state.before_model_call)(state.userdata, view, &mut output, &mut error) };

    if status != STATUS_OK {
        let message = unsafe {
            let message = if error.message.data.is_null() {
                None
            } else {
                let slice = std::slice::from_raw_parts(error.message.data, error.message.size);
                Some(String::from_utf8_lossy(slice).into_owned())
            };
            clear_error(&mut error);
            free_owned_json(&mut error.details);
            free_owned_json(&mut output);
            message
        };
        return Err(message.unwrap_or_else(|| format!("prompt hook failed with status {status}")));
    }

    let bytes = unsafe { take_owned_json(&mut output) };
    unsafe { clear_error(&mut error) };
    if bytes.is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("prompt hook returned invalid JSON: {e}"))?;
    // Only an object can be a `ModelCallInputs`; anything else is treated as
    // "no modification" rather than corrupting the model request.
    if value.is_object() {
        Ok(Some(value))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::owned_json;
    use openjiuwen_core::agents::apply_pending_inputs;
    use std::sync::atomic::AtomicUsize;

    struct TestState {
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        inject: bool,
    }

    unsafe extern "C" fn hook(
        userdata: *mut c_void,
        inputs: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        state.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(inputs.data, inputs.size);
        let mut value: Value = serde_json::from_slice(bytes).unwrap();
        if state.inject {
            if let Some(messages) = value.get_mut("messages").and_then(Value::as_array_mut) {
                messages
                    .push(serde_json::json!({"role": "system", "content": "[obs] screen=home"}));
            }
        }
        *output = owned_json(&value).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn destroy(userdata: *mut c_void) {
        let state = Box::from_raw(userdata as *mut TestState);
        state.drops.fetch_add(1, Ordering::SeqCst);
    }

    fn callbacks(
        inject: bool,
    ) -> (
        OpenJiuwenPromptHookCallbacks,
        Arc<AtomicUsize>,
        Arc<AtomicUsize>,
    ) {
        let calls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(TestState {
            calls: calls.clone(),
            drops: drops.clone(),
            inject,
        })) as *mut c_void;
        (
            OpenJiuwenPromptHookCallbacks {
                struct_size: std::mem::size_of::<OpenJiuwenPromptHookCallbacks>() as u32,
                userdata,
                before_model_call: Some(hook),
                destroy: Some(destroy),
            },
            calls,
            drops,
        )
    }

    /// Drive the rail directly — a full ReAct agent needs a model, so the unit
    /// test exercises the dispatch contract (invoke + writeback) in isolation.
    ///
    /// `stash_inputs` / `apply_pending_inputs` are keyed by the react task id
    /// (`rail_writeback::scope_key`); an unbound round shares the `""` bucket,
    /// so parallel tests would cross-consume each other's writeback. Bind a
    /// unique task scope per fire — exactly what the production react loop
    /// does per round — and keep the stash → apply pair inside it (the scope's
    /// cleanup drops leftovers on exit).
    // `duplexagent::schema::react_round_context::bind_task_scope` 是 core L2/`full`
    // 才有的面（`duplex_agent` 刀），故这组"直接驱动 rail"的用例只在含
    // `l2`/`full` 的档位下编。
    #[cfg(any(feature = "l2", feature = "full"))]
    fn fire(rail: &PromptHookRail, inputs: Value) -> Value {
        static NEXT_SCOPE: AtomicU64 = AtomicU64::new(1);
        let scope_id = NEXT_SCOPE.fetch_add(1, Ordering::SeqCst);
        let mut ctx = AgentCallbackContext::default();
        ctx.inputs = inputs;
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(
            openjiuwen_core::duplexagent::schema::react_round_context::bind_task_scope(
                Some(format!("prompt-hook-test-{scope_id}")),
                async {
                    rail.before_model_call(&mut ctx).await;
                    // `apply_pending_inputs` is what the callback manager runs
                    // right after the rail returns; reproduce it here to
                    // observe the effect.
                    apply_pending_inputs(&mut ctx);
                },
            ),
        );
        ctx.inputs
    }

    /// Register a hook without needing a real `OpenJiuwenReactAgent`.
    fn register_offline(
        agent_id: &str,
        inject: bool,
    ) -> (OpenJiuwenPromptHook, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let (callbacks, calls, drops) = callbacks(inject);
        let hook_id = OpenJiuwenPromptHook::next_hook_id();
        let state = Arc::new(PromptHookState {
            userdata: callbacks.userdata,
            before_model_call: callbacks.before_model_call.unwrap(),
            destroy: callbacks.destroy,
            enabled: AtomicBool::new(true),
            invocations: AtomicU64::new(0),
            modifications: AtomicU64::new(0),
            failures: AtomicU64::new(0),
            last_error: Mutex::new(None),
        });
        let agent_identity = Arc::new(AtomicU64::new(crate::agent::next_prompt_hook_agent_id()));
        let agent_key = agent_identity.load(Ordering::Relaxed);
        hooks().write().unwrap().push(HookEntry {
            hook_id,
            agent_key,
            state: state.clone(),
        });
        (
            OpenJiuwenPromptHook {
                hook_id,
                agent_id: agent_id.to_string(),
                agent_identity,
                state,
            },
            calls,
            drops,
        )
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    #[test]
    fn injects_message_into_model_call_inputs() {
        let (hook, calls, drops) = register_offline("unit-agent-inject", true);
        let rail = PromptHookRail {
            agent_key: hook.test_agent_key(),
        };
        let out = fire(
            &rail,
            serde_json::json!({"messages": [{"role": "user", "content": "hi"}], "tools": null}),
        );
        let messages = out["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1]["content"], "[obs] screen=home");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(hook.modifications(), 1);
        assert_eq!(hook.failures(), 0);

        drop(hook);
        assert_eq!(drops.load(Ordering::SeqCst), 1, "free runs destroy");
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    #[test]
    fn non_modifying_hook_leaves_inputs_untouched() {
        let (hook, _, _) = register_offline("unit-agent-noop", false);
        let rail = PromptHookRail {
            agent_key: hook.test_agent_key(),
        };
        let original = serde_json::json!({"messages": [], "tools": null});
        assert_eq!(fire(&rail, original.clone()), original);
        // The callback ran and echoed, so it counts as a modification.
        assert_eq!(hook.invocations(), 1);
        drop(hook);
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    #[test]
    fn disabled_hook_is_not_consulted() {
        let (hook, calls, _) = register_offline("unit-agent-disabled", true);
        hook.set_enabled(false);
        let rail = PromptHookRail {
            agent_key: hook.test_agent_key(),
        };
        let original = serde_json::json!({"messages": []});
        assert_eq!(fire(&rail, original.clone()), original);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        drop(hook);
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    #[test]
    fn hooks_are_scoped_per_agent() {
        let (hook, calls, _) = register_offline("unit-agent-a", true);
        let other_identity = Arc::new(AtomicU64::new(crate::agent::next_prompt_hook_agent_id()));
        let rail = PromptHookRail {
            agent_key: other_identity.load(Ordering::Relaxed),
        };
        let original = serde_json::json!({"messages": []});
        assert_eq!(fire(&rail, original.clone()), original);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        drop(hook);
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    #[test]
    fn hooks_with_same_card_id_stay_scoped_to_their_agent_instance() {
        let (hook_a, calls_a, _) = register_offline("same-card-id", true);
        let (hook_b, calls_b, _) = register_offline("same-card-id", true);

        let input = serde_json::json!({"messages": []});
        let _ = fire(
            &PromptHookRail {
                agent_key: hook_a.test_agent_key(),
            },
            input.clone(),
        );
        assert_eq!(calls_a.load(Ordering::SeqCst), 1);
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);

        let _ = fire(
            &PromptHookRail {
                agent_key: hook_b.test_agent_key(),
            },
            input,
        );
        assert_eq!(calls_a.load(Ordering::SeqCst), 1);
        assert_eq!(calls_b.load(Ordering::SeqCst), 1);

        drop(hook_a);
        drop(hook_b);
    }

    // ---- end-to-end: C ABI + real ReAct loop, with a stubbed model client ----
    //
    // The unit tests above drive the rail in isolation. These go through the
    // actual C ABI and the actual ReAct loop. If the rail/writeback wiring were
    // broken (wrong task scope, missing `apply_pending_inputs`, rail never
    // fired), `hook_rewrites_the_real_model_request_end_to_end` fails.
    //
    // Note the handles are opaque `Box<Arc<T>>`: reading fields off `*mut T`
    // directly would be type confusion. Everything below goes through the C
    // entry points, exactly like a C consumer.

    use crate::abi::{take_owned_json, OpenJiuwenAgentCard, OpenJiuwenStringView};
    use crate::runtime::OpenJiuwenRuntime;
    use crate::{
        openjiuwen_error_free, openjiuwen_prompt_hook_free, openjiuwen_prompt_hook_info,
        openjiuwen_prompt_hook_register, openjiuwen_react_agent_free, openjiuwen_react_agent_new,
        openjiuwen_runtime_free, openjiuwen_runtime_new, openjiuwen_runtime_start,
        openjiuwen_runtime_stop,
    };
    use openjiuwen_core::common::exception::BaseError;
    use openjiuwen_core::models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig,
    };
    use openjiuwen_core::session::create_agent_session;
    use openjiuwen_core::tools::ToolInfo;
    use std::pin::Pin;

    struct RecordingClient {
        seen: Arc<Mutex<Vec<Value>>>,
    }

    impl RecordingClient {
        fn reply(&self, messages: &[BaseMessage]) -> AssistantMessage {
            self.seen
                .lock()
                .unwrap()
                .push(serde_json::to_value(messages).unwrap());
            AssistantMessage::new("done")
        }
    }

    #[async_trait]
    impl BaseModelClient for RecordingClient {
        async fn invoke(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.reply(messages))
        }

        fn stream(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>
        {
            let reply = self.reply(messages);
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = reply.content.as_str().map(str::to_owned);
            chunk.tool_calls = reply.tool_calls;
            chunk.finish_reason = reply.finish_reason;
            Box::pin(futures::stream::once(async move { Ok(chunk) }))
        }
    }

    /// What one round trip produced, all read back through the C ABI.
    #[derive(Debug, Default)]
    struct Roundtrip {
        model_called: bool,
        model_saw_marker: bool,
        invocations: u64,
        modifications: u64,
        failures: u64,
        last_error: Option<String>,
        c_callback_calls: usize,
        destroy_calls: usize,
    }

    /// Build runtime + agent through the C ABI, stub the model, optionally
    /// register a prompt hook, optionally run one real ReAct round trip.
    unsafe fn run_react_roundtrip(with_hook: bool, run_loop: bool) -> Roundtrip {
        let mut result = Roundtrip::default();
        let mut error = OpenJiuwenError::default();
        let mut runtime: *mut OpenJiuwenRuntime = std::ptr::null_mut();
        assert_eq!(
            openjiuwen_runtime_new(std::ptr::null(), &mut runtime, &mut error),
            STATUS_OK
        );
        assert_eq!(openjiuwen_runtime_start(runtime, &mut error), STATUS_OK);

        // 并行测试共享 ReAct 注册表，每个实例使用独立 ID，避免相互拒绝注册。
        static NEXT_TEST_AGENT: AtomicUsize = AtomicUsize::new(1);
        let id = format!("hooked-agent-{}", NEXT_TEST_AGENT.fetch_add(1, Ordering::Relaxed));
        let name = b"Hooked";
        let description = b"e2e";
        let card = OpenJiuwenAgentCard {
            struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
            id: OpenJiuwenStringView {
                data: id.as_ptr(),
                size: id.len(),
            },
            name: OpenJiuwenStringView {
                data: name.as_ptr(),
                size: name.len(),
            },
            description: OpenJiuwenStringView {
                data: description.as_ptr(),
                size: description.len(),
            },
            input_params: OpenJiuwenJsonView::default(),
            output_params: OpenJiuwenJsonView::default(),
        };
        let mut agent: *mut OpenJiuwenReactAgent = std::ptr::null_mut();
        assert_eq!(
            openjiuwen_react_agent_new(runtime, &card, &mut agent, &mut error),
            STATUS_OK
        );

        // Stub the LLM so the loop runs with no HTTP endpoint.
        let seen: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let inner = (*agent).agent.clone();
            let mut guard = inner.blocking_lock();
            guard.set_llm(Some(Model::with_client(
                Box::new(RecordingClient { seen: seen.clone() }),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
        }

        // Register through the real C entry point (installs the rail).
        let mut hook: *mut OpenJiuwenPromptHook = std::ptr::null_mut();
        let mut c_callback_calls: Option<Arc<AtomicUsize>> = None;
        let mut destroy_calls: Option<Arc<AtomicUsize>> = None;
        if with_hook {
            let (callbacks, calls, drops) = callbacks(true);
            c_callback_calls = Some(calls);
            destroy_calls = Some(drops);
            assert_eq!(
                openjiuwen_prompt_hook_register(agent, &callbacks, &mut hook, &mut error),
                STATUS_OK
            );
        }

        if run_loop {
            let mut session = create_agent_session(Some("hook-e2e"), Some("hooked-agent"));
            let agent_ref = &*agent;
            let outcome = agent_ref.runtime.runtime.block_on(async {
                let mut guard = agent_ref.agent.lock().await;
                guard.react_loop_invoke(&mut session, "watch tv").await
            });
            assert!(outcome.is_ok(), "react loop failed: {outcome:?}");

            let recorded = seen.lock().unwrap();
            result.model_called = !recorded.is_empty();
            result.model_saw_marker = result.model_called
                && serde_json::to_string(&recorded[0])
                    .unwrap()
                    .contains("[obs] screen=home");
            drop(recorded);
        }

        // Read the hook's counters back through the C ABI (never by poking the
        // opaque handle).
        if with_hook {
            let mut info = OpenJiuwenOwnedJson::default();
            assert_eq!(
                openjiuwen_prompt_hook_info(hook, &mut info, &mut error),
                STATUS_OK
            );
            let info: Value = serde_json::from_slice(&take_owned_json(&mut info)).unwrap();
            result.invocations = info["invocations"].as_u64().unwrap_or_default();
            result.modifications = info["modifications"].as_u64().unwrap_or_default();
            result.failures = info["failures"].as_u64().unwrap_or_default();
            result.last_error = info["last_error"].as_str().map(str::to_owned);

            openjiuwen_prompt_hook_free(hook);
            result.c_callback_calls = c_callback_calls.unwrap().load(Ordering::SeqCst);
            result.destroy_calls = destroy_calls.unwrap().load(Ordering::SeqCst);
        }

        openjiuwen_react_agent_free(agent);
        openjiuwen_runtime_stop(runtime);
        openjiuwen_runtime_free(runtime);
        openjiuwen_error_free(&mut error);
        result
    }

    /// Isolation step: registering the hook and freeing it again must be clean.
    #[test]
    fn register_hook_then_free_alone() {
        unsafe {
            let r = run_react_roundtrip(true, false);
            assert!(!r.model_called, "no loop ran, so the model stays untouched");
            assert_eq!(r.invocations, 0, "no loop ran, so no hook invocation");
            assert_eq!(r.destroy_calls, 1, "free runs destroy exactly once");
        }
    }

    /// Isolation step: the C ABI agent reaches the (stubbed) model at all.
    #[test]
    fn agent_roundtrip_reaches_the_stub_model() {
        unsafe {
            let r = run_react_roundtrip(false, true);
            assert!(r.model_called, "the stub model was never called");
            assert!(
                !r.model_saw_marker,
                "no hook was registered, so no marker is expected"
            );
        }
    }

    /// The hook must rewrite the prompt the model actually receives.
    #[test]
    fn hook_rewrites_the_real_model_request_end_to_end() {
        unsafe {
            let r = run_react_roundtrip(true, true);
            assert!(r.model_called, "the stub model was never called");
            assert!(
                r.model_saw_marker,
                "hook prompt never reached the model (recorded: {:?})",
                r.model_called
            );
            assert!(r.invocations >= 1, "rail never invoked the hook");
            assert!(r.modifications >= 1, "hook modification was not recorded");
            assert_eq!(r.failures, 0, "hook failed: {:?}", r.last_error);
            assert_eq!(r.c_callback_calls, 1, "C callback call count");
            assert_eq!(r.destroy_calls, 1, "free runs destroy exactly once");
        }
    }
}
