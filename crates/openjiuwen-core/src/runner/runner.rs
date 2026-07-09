use std::sync::Arc;
use tokio::sync::RwLock;

use crate::runner::resource::ResourceMgr;

/// Runner — the global runtime singleton.
///
/// In the Python version, Runner is a process-global singleton with
/// resource_mgr, callback_framework, etc.
///
/// In Rust, we use a global static for the resource manager.
pub struct Runner {
    pub resource_mgr: Arc<RwLock<ResourceMgr>>,
}

impl Runner {
    /// Get the global Runner instance.
    pub fn global() -> Arc<RwLock<ResourceMgr>> {
        static RESOURCE_MGR: std::sync::OnceLock<Arc<RwLock<ResourceMgr>>> = std::sync::OnceLock::new();
        RESOURCE_MGR.get_or_init(|| Arc::new(RwLock::new(ResourceMgr::new()))).clone()
    }

    /// Release session resources.
    pub async fn release(session_id: &str) {
        // In Python version, this clears session state and checkpointer
        // For now, just log
        log::info!("Releasing session: {}", session_id);
    }
}
