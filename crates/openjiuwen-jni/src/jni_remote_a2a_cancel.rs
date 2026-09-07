//! Bridge the Rust cross-DA pending-cancel into the Java A2A client.
//!
//! Gold `RemoteAgentDelegationRail.cancelRemoteTaskQuietly` looks up the remote
//! agent instance by id (`Runner.resourceMgr().getAgent(remoteAgentId)`) and
//! calls `cancelRemoteTask(a2aTaskId)` on it. The real A2A client lives on the
//! Java side (the demo registers `A2aCapableRemoteAgent.streaming(...)` into
//! `Runner.resourceMgr()`), so the Rust `HostDelegationRail` registers a
//! [`RemoteA2aCancelHandler`] here that forwards the cancel over JNI to
//! [`JniDuplexReActAgent.cancelRemoteTask`]; without the instream handler Rust
//! keeps a log-only fallback (non-JNI host).

use std::sync::Arc;

use openjiuwen_core::duplexagent::delegation::remote_agent_delegation_rail::{
    set_remote_a2a_cancel_handler, RemoteA2aCancelHandler,
};

/// Class + static method the cancel forwards to.
const CANCEL_CLASS: &str = "com/openjiuwen/jni/JniDuplexReActAgent";
const CANCEL_METHOD: &str = "cancelRemoteTask";
const CANCEL_SIG: &str = "(Ljava/lang/String;Ljava/lang/String;)V";

/// Install the process-wide cross-DA cancel handler. Called from `JNI_OnLoad`
/// after the JVM is up so a Java static call is safe at cancel time.
pub fn install_remote_a2a_cancel_handler() {
    let handler: RemoteA2aCancelHandler = Arc::new(|remote_agent_id, task_id| {
        call_java_cancel(remote_agent_id, task_id);
    });
    set_remote_a2a_cancel_handler(Some(handler));
}

/// Best-effort forward to `JniDuplexReActAgent.cancelRemoteTask`. Never panics
/// across the FFI boundary; a failing cancel is logged and the pending row is
/// cleared by the caller either way (mirrors gold's fire-and-forget).
fn call_java_cancel(remote_agent_id: &str, task_id: &str) {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        log::warn!(
            "[REMOTE-A2A] cancel skipped (JVM not up) agentId={} taskId={}",
            remote_agent_id,
            task_id
        );
        return;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
    let Ok(vm) = vm else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else {
        return;
    };
    let Ok(j_agent) = env.new_string(remote_agent_id) else {
        return;
    };
    let Ok(j_task) = env.new_string(task_id) else {
        return;
    };
    let Ok(class) = env.find_class(CANCEL_CLASS) else {
        log::warn!(
            "[REMOTE-A2A] cancel class not found agentId={} taskId={}",
            remote_agent_id,
            task_id
        );
        return;
    };
    let j_agent = jni::objects::JObject::from(j_agent);
    let j_task = jni::objects::JObject::from(j_task);
    match env.call_static_method(
        class,
        CANCEL_METHOD,
        CANCEL_SIG,
        &[
            jni::objects::JValue::Object(&j_agent),
            jni::objects::JValue::Object(&j_task),
        ],
    ) {
        Ok(_) => log::info!(
            "[REMOTE-A2A] cancelled remote task agentId={} taskId={}",
            remote_agent_id,
            task_id
        ),
        Err(e) => log::warn!(
            "[REMOTE-A2A] cancel failed agentId={} taskId={}: {}",
            remote_agent_id,
            task_id,
            e
        ),
    }
}
