//! Duplex capability discovery belongs to the Duplex implementation.

use crate::agent::api::AgentRef;
use crate::duplexagent::DuplexReActAgent;

use super::DuplexHostAgent;

/// Optional Duplex capability of an opaque agent reference.
///
/// This extension keeps the shared agent API independent of Duplex types.
/// The erased path recognizes the framework's Duplex agent. Custom hosts keep
/// using DuplexHostAgent directly; additional erased identities are resolved
/// here rather than adding implementation types to the common API.
pub trait DuplexAgentRefExt {
    fn as_duplex_host_agent(&self) -> Option<&dyn DuplexHostAgent>;
}

impl<T: AgentRef + ?Sized> DuplexAgentRefExt for T {
    fn as_duplex_host_agent(&self) -> Option<&dyn DuplexHostAgent> {
        self.as_any()?
            .downcast_ref::<DuplexReActAgent>()
            .map(|agent| agent as &dyn DuplexHostAgent)
    }
}
