//! Environment cleanup hook (M5 / 7.4): tear down the global registries when
//! the ArkTS VM environment is destroyed.
//!
//! OHOS native modules have a stricter lifecycle than a desktop NAPI addon:
//! the `napi_env` can be torn down (app process exits the VM, or — in test /
//! hot-reload scenarios — the module is unloaded) while the process and our
//! `lazy_static` globals (the registries + `TOKIO_RUNTIME`) outlive it. Without
//! a cleanup hook, every agent / context / mcp / a2a handle ever registered
//! stays live in its registry HashMap until process exit — the underlying
//! agent `Arc`s keep their transport / session state open (e.g. an MCP client
//! connection never gets `disconnect()`ed, an A2A client never gets
//! `destroy()`ed). Registering `napi_add_env_cleanup_hook` in `module_init`
//! hands the runtime a `(fn, arg)` pair it calls at env teardown, which is
//! the sanctioned place to release them.
//!
//! # Safety contract
//!
//! The cleanup callback runs during env destruction — a restricted context.
//! We must NOT call `TOKIO_RUNTIME.block_on` here (env already tearing down;
//! a nested drive can deadlock or touch freed runtime state). Instead we only
//! **drop the registry maps** (`HashMap::clear`): releasing the stored `Arc`s.
//! If an agent's transport needs an async `destroy()`, that runs later when
//! the runtime itself drops at process exit (the runtime is process-global
//! `lazy_static`, so it outlives the env). This mirrors the jni crate's
//! `JNI_OnUnload` intent (release global refs) without the JNI attach dance.
//!
//! Only the FFI declaration is unconditional (host builds resolve `extern`
//! symbols lazily); the callback + registration are ohos-gated like the other
//! surfaces.

// ============================================================
// OHOS-gated cleanup surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_cleanup_surface {
#![allow(dead_code)]

use crate::napi_env;

/// The env-teardown callback handed to `napi_add_env_cleanup_hook`. Runs once
/// per env at destruction. `arg` is unused (we drain the static registries
/// directly); we keep the `void*` arg slot because the NAPI signature requires
/// one and a future hook may want to pass a payload.
///
/// Drains, in order: ReAct agent registry, controller-agent registry, model
/// registry, mcp registry, context-engine registries, a2a client + stream
/// registries, a2a server tables, the duplex agents + live-push handler, sysop
/// registry, runner. Each `clear()` releases the `Arc`s;
/// whichever agent drop impls need the runtime will find it still alive (it's
/// process-global). We do NOT `block_on` here — see the module safety note.
pub unsafe extern "C" fn env_cleanup_cb(_arg: *mut std::ffi::c_void) {
    // ReAct + controller agent registries (`napi_registry_react.rs` /
    // `napi_registry_controller.rs`, split at NB5 — one file one knife). `clear`
    // drops the stored Arc<tokio::Mutex<...>> — the agent's Drop runs here
    // (sync drop). Each call rides its own knife (§15.3).
    #[cfg(feature = "react_agent")]
    let _ = crate::napi_registry_react::clear_react_agent_registry();
    #[cfg(feature = "controller_agent")]
    let _ = crate::napi_registry_controller::clear_controller_agent_registry();
    // The M4 module registries. Each exposes a `clear_*` that drops its map.
    #[cfg(feature = "models")]
    let _ = crate::napi_model::clear_model_registry();
    #[cfg(feature = "tools")]
    let _ = crate::napi_mcp::clear_mcp_registry();
    let _ = crate::napi_context_engine::clear_context_engine_registries();
    #[cfg(feature = "a2a_client")]
    let _ = crate::napi_a2a_client::clear_a2a_registries();
    // B02: the a2a server tables (servers / host handlers / cached transport
    // handlers / in-flight stream sinks). Dropping a host handler releases the
    // tsfns wrapping its ArkTS callbacks.
    #[cfg(feature = "a2a_server")]
    let _ = crate::napi_a2a_server::clear_a2a_server_registries();
    // B03: the duplex agents (core's `duplexagent::agent_registry`) plus the
    // process-level live-push handler — clearing the handler releases the tsfn
    // wrapping the ArkTS callback (the closure owns it).
    #[cfg(feature = "duplex_agent")]
    let _ = crate::napi_duplex_agent::clear_duplex_agent_state();
    // B04: the duplex-agent *interaction* face — the three process-level bind
    // handlers (remote-cancel / reply-id / stream-task; dropping each releases
    // its tsfn) plus the deferred-handoff settle tables.
    #[cfg(feature = "duplex_agent")]
    let _ = crate::napi_duplex_agent_interaction::clear_duplex_agent_interaction_state();
    // B05: the workflow handles — dropping each `WorkflowEntry` drops the
    // `CallbackComponent` / router Arcs inside it, which releases the tsfns
    // wrapping the ArkTS node-body and router callbacks.
    #[cfg(feature = "workflow")]
    let _ = crate::napi_workflow::clear_workflow_registry();
    // B06: the store handles — dropping a checkpoint handle drops the
    // checkpointer, which for `persistence` drops its `Arc<dyn BaseKVStore>`
    // (the sqlite connection closes here). All sync drops; no `block_on`.
    #[cfg(feature = "store")]
    let _ = crate::napi_store::clear_store_registries();
    // B07: the team handles — dropping each `TeamEntry` drops its live team
    // instance and its `Arc<TeamRuntime>`, which releases the members'
    // provider closures and the bus subscription table. All sync drops; the
    // registries hold no tsfn, so no `block_on` is needed (or allowed) here.
    #[cfg(feature = "multi_agent")]
    let _ = crate::napi_multi_agent::clear_multi_agent_registry();
    // B08: the memory-provider handles — dropping each `Arc<Mem0MemoryProvider>`
    // drops its `prefetch_task` join handle and its lazy client slot. All sync
    // drops; the registry holds no tsfn, so no `block_on` is needed (or allowed).
    #[cfg(feature = "memory")]
    let _ = crate::napi_memory::clear_memory_registry();
    let _ = crate::napi_sysop::clear_sysop_registry();
    #[cfg(feature = "models")]
    let _ = crate::napi_custom_model::clear_custom_model_bridge();
    // B11: the plugin manager + instance handles. Dropping a manager releases
    // its `Arc<Library>` dylibs (`dlclose`); dropping an instance runs the
    // plugin's `dispose`/`destroy` vtable. All sync drops — no `block_on`.
    #[cfg(feature = "plugin")]
    let _ = crate::napi_plugin::clear_plugin_registries();
    // B11: the remote-agent handles. Dropping each `Arc<dyn A2aCapableRemoteAgent>`
    // releases the agent + its a2a client. All sync drops — no `block_on`.
    #[cfg(feature = "duplex_agent")]
    let _ = crate::napi_remote_agent_access::clear_remote_agent_registry();
    // The Runner is process-global state in core; its `release()` is the
    // documented teardown path. We leave the Runner itself alone (core owns
    // its lifetime); only the per-handle registries above are ours to clear.
    log::debug!("openjiuwen-napi env cleanup: registries cleared");
}

/// Register the env-cleanup hook. Called from `module_init` (ohos-gated) so
/// the runtime invokes `env_cleanup_cb` at env teardown. Idempotent-ish: NAPI
/// allows multiple hooks; we register exactly one per `module_init` call.
/// Failures are non-fatal (logged) — a missing cleanup hook just means the
/// registries persist until process exit, the pre-7.4 behavior.
pub unsafe fn register_env_cleanup_hook(env: napi_env) {
    let st = crate::napi_add_env_cleanup_hook(env, Some(env_cleanup_cb), std::ptr::null_mut());
    if st != crate::napi_status::ok {
        // `napi_status` doesn't impl Debug; log the numeric code so a failed
        // registration is still legible in hilog (non-fatal — see module note).
        log::warn!(
            "openjiuwen-napi: napi_add_env_cleanup_hook failed (status {}); \
             registries will persist until process exit",
            st as i32
        );
    }
}
} // end mod napi_cleanup_surface (ohos-gated)

#[cfg(target_env = "ohos")]
pub use napi_cleanup_surface::register_env_cleanup_hook;
