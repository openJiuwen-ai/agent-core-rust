//! Callback manager - mirrors Java `com.openjiuwen.core.session.callback.{Handler
//! (base `BaseHandler`), CallbackManager}`.
//!
//! Design vs Java (core-rust-sink 2.1b Commit 3):
//! - Java `BaseHandler` is an abstract class with an `Object owner` field, an
//!   abstract `eventName()`, and a reflection-based `getTriggerEvents()` that
//!   scans `@TriggerEvent`-annotated methods. Rust replaces this with a `Handler`
//!   trait (`event_name` + `handle`); `owner` is dropped (unused by the tracer
//!   path - it was set to the `CallbackManager` instance and never read).
//! - Java `CallbackManager.trigger` resolves the event method by name
//!   (snake<->camel), finds it via reflection, and maps kwargs onto params by
//!   name. Rust replaces this with enum dispatch: `trigger` looks up the handler
//!   and calls `handler.handle(&TracerEvent)`. The "event name not isExists"
//!   throw cannot occur (all enum variants are valid); only "handler not found"
//!   remains, which Java logs-and-returns silently - preserved here.
//!
//! `CallbackManager` holds `Arc<dyn Handler>` (shared ownership) so the `Tracer`
//! and its handlers can reference the same handler instances without borrow
//! cycles (Java solves this with shared mutable heap objects).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::common::exception::BaseError;
use crate::session::tracer::enums::TracerEvent;

/// Callback handler (Java `BaseHandler` abstract class).
pub trait Handler: Send + Sync {
    /// The handler's registration key (Java `eventName()`), e.g. `"tracer_agent"`
    /// or `"tracer_workflow.<parent_node_id>"`. Also the `type` field written
    /// into the emitted `TraceSchema` frame.
    fn event_name(&self) -> &str;

    /// Dispatch the event (Java's reflected method invocation). Returns `Err` if
    /// the handler fails (Java propagates as `RuntimeException`).
    fn handle(&self, event: &TracerEvent) -> Result<(), BaseError>;
}

/// Callback registry (Java `CallbackManager`). Keyed by handler name.
#[derive(Default)]
pub struct CallbackManager {
    handlers: Mutex<HashMap<String, Arc<dyn Handler>>>,
}

impl CallbackManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register handlers (Java `register(Map<String, BaseHandler>)`). Idempotent
    /// overwrite by name.
    pub fn register(&self, configs: HashMap<String, Arc<dyn Handler>>) {
        if let Ok(mut handlers) = self.handlers.lock() {
            for (name, handler) in configs {
                handlers.insert(name, handler);
            }
        }
    }

    /// Register a single handler.
    pub fn register_one(&self, name: &str, handler: Arc<dyn Handler>) {
        if let Ok(mut handlers) = self.handlers.lock() {
            handlers.insert(name.to_string(), handler);
        }
    }

    /// Trigger an event on a named handler (Java `trigger`). If the handler is
    /// not found, logs and returns `Ok(())` silently (Java parity). Handler
    /// errors are propagated.
    pub fn trigger(&self, handler_name: &str, event: &TracerEvent) -> Result<(), BaseError> {
        let handler = match self.get_handler(handler_name) {
            Some(h) => h,
            None => {
                log::error!(
                    "CallbackManager: Handler not found, handler_name='{}'",
                    handler_name
                );
                return Ok(());
            }
        };
        handler.handle(event)
    }

    /// Direct lookup (Java `getHandler`).
    pub fn get_handler(&self, name: &str) -> Option<Arc<dyn Handler>> {
        self.handlers.lock().ok()?.get(name).cloned()
    }

    /// Number of registered handlers (test/diagnostic helper).
    pub fn len(&self) -> usize {
        self.handlers.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tracer::enums::{AgentEvent, InvokeType, TracerEvent};
    use serde_json::Value;

    struct EchoHandler {
        name: String,
        seen: Mutex<Vec<String>>,
    }

    impl Handler for EchoHandler {
        fn event_name(&self) -> &str {
            &self.name
        }
        fn handle(&self, event: &TracerEvent) -> Result<(), BaseError> {
            if let TracerEvent::Agent(AgentEvent::End { invoke_id, .. }) = event {
                self.seen.lock().unwrap().push(invoke_id.clone());
            }
            Ok(())
        }
    }

    #[test]
    fn register_and_trigger_routes_to_handler() {
        let cm = CallbackManager::new();
        let h = Arc::new(EchoHandler {
            name: "tracer_agent".into(),
            seen: Mutex::new(Vec::new()),
        });
        let captured = Arc::clone(&h);
        cm.register_one("tracer_agent", h);

        let evt = TracerEvent::Agent(AgentEvent::End {
            invoke_type: InvokeType::Llm,
            invoke_id: "inv-1".into(),
            outputs: Value::Null,
        });
        cm.trigger("tracer_agent", &evt).unwrap();
        assert_eq!(captured.seen.lock().unwrap().as_slice(), &["inv-1"]);
    }

    #[test]
    fn trigger_unknown_handler_is_silent() {
        let cm = CallbackManager::new();
        let evt = TracerEvent::Agent(AgentEvent::End {
            invoke_type: InvokeType::Llm,
            invoke_id: "inv-2".into(),
            outputs: Value::Null,
        });
        // No handler registered - returns Ok(()) (Java logs + returns silently).
        assert!(cm.trigger("tracer_agent", &evt).is_ok());
    }

    #[test]
    fn register_overwrites_by_name() {
        let cm = CallbackManager::new();
        cm.register_one(
            "h",
            Arc::new(EchoHandler {
                name: "h".into(),
                seen: Mutex::new(vec![]),
            }),
        );
        assert_eq!(cm.len(), 1);
        cm.register_one(
            "h",
            Arc::new(EchoHandler {
                name: "h".into(),
                seen: Mutex::new(vec![]),
            }),
        );
        assert_eq!(cm.len(), 1);
    }
}
