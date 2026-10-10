use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use crate::abi::OpenJiuwenRuntimeOptions;

/// Process-shared multi-thread runtime for the A2A server/client C ABI surface
/// (`a2a_server` / `a2a_client`). Those entry points take no
/// `OpenJiuwenRuntime` handle — the SA may attach/detach a remote agent before
/// any runtime exists — so they spawn / `block_on` here, the same pattern as
/// the JNI bridge's crate-global `TOKIO_RUNTIME`. Deliberately multi-threaded:
/// unlike `workflow_runtime`, nothing here has thread-affinity requirements.
pub fn shared_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("shared tokio runtime build failed: {e}"))
    })
}

pub struct RuntimeInner {
    pub runtime: tokio::runtime::Runtime,
    /// The runtime workflows execute on — **single-threaded**, deliberately.
    ///
    /// The engine schedules every node with `tokio::spawn`
    /// (`graph/pregel/task.rs`), but a node body supplied by the C++ host reads
    /// a **thread-local** `RunState` (`shim/src/component_bridge.cpp`) that only
    /// `RunWorkflowShim`'s own thread pushes. A current-thread runtime keeps the
    /// spawned tasks on the calling thread, so the shim's thread affinity holds.
    /// See `crate::workflow`'s module docs, divergence 1.
    pub workflow_runtime: tokio::runtime::Runtime,
    started: AtomicBool,
}

impl RuntimeInner {
    pub fn new(options: Option<&OpenJiuwenRuntimeOptions>) -> Result<Self, String> {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.enable_all();
        if let Some(options) = options {
            if options.worker_threads > 0 {
                builder.worker_threads(options.worker_threads as usize);
            }
        }
        let runtime = builder.build().map_err(|e| e.to_string())?;
        let workflow_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            runtime,
            workflow_runtime,
            started: AtomicBool::new(false),
        })
    }

    pub fn start(&self) {
        if !self.started.swap(true, Ordering::SeqCst) {
            openjiuwen_core::runner::Runner::start();
        }
    }

    pub fn stop(&self) {
        if self.started.swap(false, Ordering::SeqCst) {
            openjiuwen_core::runner::Runner::stop();
        }
    }
}

impl Drop for RuntimeInner {
    fn drop(&mut self) {
        if self.started.swap(false, Ordering::SeqCst) {
            openjiuwen_core::runner::Runner::stop();
        }
    }
}

pub struct OpenJiuwenRuntime {
    pub inner: Arc<RuntimeInner>,
}
