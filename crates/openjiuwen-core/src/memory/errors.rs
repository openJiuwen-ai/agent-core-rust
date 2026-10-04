//! Memory-domain error helpers (plan §4) — thin, and only for conversions the
//! rest of the crate cannot host.
//!
//! # Why this module exists
//!
//! `memory` (layer 2) sits on top of `store` (layer 1), and the two error
//! families are unrelated: [`BaseError`] is the crate's, [`StoreError`] is the
//! KV store's. Bridging them **cannot** live in `common/exception.rs` — that is
//! layer 0, and naming `store` from there would be an upward edge (assertion
//! 10/11). So the bridge lives here, in the layer that may legitimately name
//! both (plan §5.4).
//!
//! The memory `StatusCode`s themselves stay in `common/exception.rs`, as the
//! rest of the crate's do; this module only *builds* errors.

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::store::kv::StoreError;

/// Bridge a KV-store failure into the crate's [`BaseError`].
///
/// Upstream lets the store's own exception propagate untyped (there is no
/// `build_error` around the KV calls in `distributed_lock.py`), so no upstream
/// code number corresponds to this. The port reports it through the memory
/// band's store code, `MEMORY_CONNECT_STORE_EXECUTION_ERROR` (158007) — the one
/// memory store-failure template upstream never used.
pub fn kv_store_error(store_type: &str, err: StoreError) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", serde_json::Value::from(store_type))
        .with("error_msg", serde_json::Value::from(err.to_string()))
        .build(format!("kv store operation failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_error_maps_to_the_memory_store_code() {
        // MEMORY_CONNECT_STORE_EXECUTION_ERROR (158007).
        let err = kv_store_error("in_memory", StoreError::operation("exclusive_set", "boom"));
        assert_eq!(err.code(), 158007);
        assert!(err.to_string().contains("boom"));
    }
}
