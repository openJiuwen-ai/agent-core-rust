use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::abi::OpenJiuwenRuntimeOptions;

pub struct RuntimeInner {
    pub runtime: tokio::runtime::Runtime,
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
        Ok(Self {
            runtime,
            started: AtomicBool::new(false),
        })
    }

    pub fn start(&self) {
        if !self.started.swap(true, Ordering::SeqCst) {
            openjiuwen_core::runner::runner::Runner::start();
        }
    }

    pub fn stop(&self) {
        if self.started.swap(false, Ordering::SeqCst) {
            openjiuwen_core::runner::runner::Runner::stop();
        }
    }
}

impl Drop for RuntimeInner {
    fn drop(&mut self) {
        if self.started.swap(false, Ordering::SeqCst) {
            openjiuwen_core::runner::runner::Runner::stop();
        }
    }
}

pub struct OpenJiuwenRuntime {
    pub inner: Arc<RuntimeInner>,
}
