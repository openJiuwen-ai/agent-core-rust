//! rail 指令：重试（`RetryRequest`）与强制结束（`ForceFinishRequest`）。

// ---------------------------------------------------------------------------
// Retry / force-finish / steering
// ---------------------------------------------------------------------------

/// Retry directive produced by `on_*_exception` rails. Mirrors Java
/// `RetryRequest`.
#[derive(Debug, Clone, Default)]
pub struct RetryRequest {
    /// Seconds to sleep before the next attempt (clamped to ≥0).
    pub delay_seconds: f64,
}

impl RetryRequest {
    pub fn new(delay_seconds: f64) -> Self {
        Self {
            delay_seconds: if delay_seconds < 0.0 {
                0.0
            } else {
                delay_seconds
            },
        }
    }
}

/// Force-finish request captured from rail callbacks. Mirrors Java
/// `AgentCallbackContext.ForceFinishRequest`.
#[derive(Debug, Clone, Default)]
pub struct ForceFinishRequest {
    /// Terminal result payload (a JSON map, the rust analogue of Java's
    /// `Map<String,Object>`).
    pub result: serde_json::Value,
}

impl ForceFinishRequest {
    pub fn new(result: serde_json::Value) -> Self {
        Self { result }
    }
}
