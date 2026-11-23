//! Host-supplied dependencies.
//!
//! After the de-Core refactor gateway performs no model calls, tool execution
//! or session bookkeeping. The only thing it still needs from the Host is the
//! business authorization check.

use crate::{model::Binding, Result};
use std::sync::Arc;

#[derive(Clone)]
pub struct GatewayDeps {
    /// Business authorization. Checked before an inbound message is persisted
    /// and before a delivery is attempted.
    pub policy: Arc<dyn GatewayPolicy>,
}

impl GatewayDeps {
    pub fn new(policy: Arc<dyn GatewayPolicy>) -> Self {
        Self { policy }
    }
}

/// Host-implemented authorization policy.
///
/// Deliberately narrower than the former `GatewayPolicy`: `allowed_tools` and
/// `RunKind` are gone because tool grants are now the UI's concern.
pub trait GatewayPolicy: Send + Sync {
    /// Reject bindings outside the authorized owner/instance/tenant scope.
    fn check_binding(&self, binding: &Binding) -> Result<()>;
}
