//! Scoped provider-exit observation. No URLs, headers, messages or error text.
use crate::common::exception::{build_error, BaseError, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
pub(crate) type Observer = Arc<dyn Fn(Value) -> Result<(), String> + Send + Sync>;
tokio::task_local! { static OBSERVER: Observer; }
pub(crate) async fn scope<T>(
    observer: Observer,
    future: impl std::future::Future<Output = T>,
) -> T {
    OBSERVER.scope(observer, future).await
}
pub(crate) fn emit(event: Value) -> Result<(), BaseError> {
    OBSERVER
        .try_with(|observer| observer(event))
        .unwrap_or(Ok(()))
        .map_err(|_| {
            build_error(
                StatusCode::ModelCallFailed,
                "HTTP observation persistence failed",
            )
        })
}
pub(crate) struct Attempt {
    sequence: u32,
    streaming: bool,
    closed: bool,
}
impl Attempt {
    pub(crate) fn begin(sequence: u32, streaming: bool, body: &Value) -> Result<Self, BaseError> {
        let number = |key: &str| {
            body.get(key)
                .filter(|v| v.is_number())
                .cloned()
                .unwrap_or(Value::Null)
        };
        let effort = body["reasoning_effort"]
            .as_str()
            .filter(|v| ["none", "minimal", "low", "medium", "high", "xhigh"].contains(v));
        emit(
            json!({"boundary":"provider_http","protocol":"chat","http_attempt":sequence,"state":"attempted","streaming":streaming,
            "parameters":{"temperature":number("temperature"),"top_p":number("top_p"),"max_tokens":number("max_tokens"),"reasoning_effort":effort},
            "sampling_present":{"temperature":body.get("temperature").is_some(),"top_p":body.get("top_p").is_some()}}),
        )?;
        Ok(Self {
            sequence,
            streaming,
            closed: false,
        })
    }
    pub(crate) fn end(&mut self, state: &str, status: Option<u16>) -> Result<(), BaseError> {
        emit(
            json!({"boundary":"provider_http","protocol":"chat","http_attempt":self.sequence,"state":state,"http_status":status,"streaming":self.streaming}),
        )?;
        self.closed = true;
        Ok(())
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.closed {
            let _ = emit(
                json!({"boundary":"provider_http","protocol":"chat","http_attempt":self.sequence,"state":"cancelled_or_dropped","remote_execution":"unknown","streaming":self.streaming}),
            );
        }
    }
}
