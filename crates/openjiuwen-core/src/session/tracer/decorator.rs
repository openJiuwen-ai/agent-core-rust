//! Tracer decorator - mirrors Java
//! `com.openjiuwen.core.session.tracer.TracerDecorator`.
//!
//! Java decorates models/tools/workflows via JDK dynamic `Proxy` reflection,
//! intercepting `invoke`/`stream` calls to open/close/error a trace span. Rust
//! has no transparent interface proxying; the idiomatic equivalent is a callable
//! wrapper (`trace`) that traces a closure's invocation, plus `decorate_*`
//! constructors that build the `instance_info` and delegate to `trace`. Callers
//! pass the model/tool/workflow invocation as the closure - the traced object's
//! trait impls stay in Java (core-rust-sink R-2: workflow/llm/tool engines stay
//! a Java thin-shell) until those traits are sunk, if ever.
//!
//! Fixes Java's latent `InvokeType.EVALUATOR` typo: the event is built from the
//! `InvokeType` enum variant directly (no `"on_" + value + "_start"` string
//! concatenation), so evaluator tracing resolves correctly.

use serde_json::{json, Map, Value};

use crate::common::exception::BaseError;
use crate::session::tracer::enums::{AgentEvent, InvokeType, TracerEvent};
use crate::session::tracer::workflow_utils::TraceSession;

/// Synchronous trace wrapper (Java `TracerDecorator.trace` + the proxy
/// `TracingInvocationHandler.invoke` for `invoke`/`stream`). Creates a child
/// agent span parented to `session.current_span()`, fires `on_<type>_start`,
/// calls `callable`, then `on_<type>_end` (success) or `on_<type>_error`
/// (rethrows).
///
/// If the session has no tracer or no current span, `callable` runs untraced
/// (Java `shouldDecorate` parity).
pub fn trace(
    session: &dyn TraceSession,
    invoke_type: InvokeType,
    instance_info: Map<String, Value>,
    args: &[Value],
    callable: impl FnOnce(&[Value]) -> Result<Value, BaseError>,
) -> Result<Value, BaseError> {
    let tracer = match session.tracer() {
        Some(t) => t,
        None => return callable(args),
    };
    let parent = session.current_span();
    let parent_ref = parent.as_ref();
    if parent_ref.is_none() {
        return callable(args);
    }

    let span = tracer
        .get_tracer_agent_span_manager()
        .create_agent_span(parent_ref);
    let invoke_id = span.base.invoke_id.clone();

    let inputs = json!({ "inputs": args.first().cloned().unwrap_or(json!({})) });
    let _ = tracer.trigger(&TracerEvent::Agent(AgentEvent::Start {
        invoke_type,
        invoke_id: invoke_id.clone(),
        inputs,
        instance_info: Some(instance_info.clone()),
    }));

    match callable(args) {
        Ok(result) => {
            let outputs = json!({ "outputs": result.clone() });
            let _ = tracer.trigger(&TracerEvent::Agent(AgentEvent::End {
                invoke_type,
                invoke_id: invoke_id.clone(),
                outputs,
            }));
            Ok(result)
        }
        Err(e) => {
            let error = json!({ "message": e.message() });
            let _ = tracer.trigger(&TracerEvent::Agent(AgentEvent::Error {
                invoke_type,
                invoke_id,
                error,
            }));
            Err(e)
        }
    }
}

/// `decorateModelWithTrace` - build LLM `instance_info` and trace (Java
/// `InvokeType.LLM`, `type = "llm"`).
pub fn decorate_model_with_trace(
    session: &dyn TraceSession,
    class_name: &str,
    args: &[Value],
    callable: impl FnOnce(&[Value]) -> Result<Value, BaseError>,
) -> Result<Value, BaseError> {
    let mut info = Map::new();
    info.insert("class_name".into(), Value::String(class_name.to_string()));
    info.insert("type".into(), Value::String("llm".into()));
    trace(session, InvokeType::Llm, info, args, callable)
}

/// `decorateToolWithTrace` - build tool/plugin `instance_info` and trace
/// (Java `InvokeType.PLUGIN`, `type = "tool"`).
pub fn decorate_tool_with_trace(
    session: &dyn TraceSession,
    card_name: &str,
    args: &[Value],
    callable: impl FnOnce(&[Value]) -> Result<Value, BaseError>,
) -> Result<Value, BaseError> {
    let mut info = Map::new();
    info.insert("class_name".into(), Value::String(card_name.to_string()));
    info.insert("type".into(), Value::String("tool".into()));
    trace(session, InvokeType::Plugin, info, args, callable)
}

/// `decorateWorkflowWithTrace` - build workflow `instance_info` (with optional
/// card-derived `metadata`) and trace (Java `InvokeType.WORKFLOW`,
/// `type = "workflow"`).
pub fn decorate_workflow_with_trace(
    session: &dyn TraceSession,
    card_name: &str,
    metadata: Option<Map<String, Value>>,
    args: &[Value],
    callable: impl FnOnce(&[Value]) -> Result<Value, BaseError>,
) -> Result<Value, BaseError> {
    let mut info = Map::new();
    info.insert("class_name".into(), Value::String(card_name.to_string()));
    info.insert("type".into(), Value::String("workflow".into()));
    if let Some(m) = metadata {
        info.insert("metadata".into(), Value::Object(m));
    }
    trace(session, InvokeType::Workflow, info, args, callable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::build_error;
    use crate::session::callback::CallbackManager;
    use crate::session::config::Config;
    use crate::session::state::SessionState;
    use crate::session::state_traits::State;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::span::SpanKind;
    use crate::session::tracer::tracer::Tracer;
    use serde_json::json;
    use std::sync::Arc;

    /// An AgentSession-like stub: wired tracer + a root current_span.
    struct AgentLikeSession {
        tracer: Tracer,
        root_span: SpanKind,
        config: Config,
        state: SessionState,
    }

    impl AgentLikeSession {
        fn new() -> Self {
            let cm = Arc::new(CallbackManager::new());
            let swm = Arc::new(StreamWriterManager::new(None));
            let tracer = Tracer::new();
            tracer.init(Arc::clone(&swm), Arc::clone(&cm));
            let root = tracer
                .get_tracer_agent_span_manager()
                .create_agent_span(None);
            Self {
                tracer,
                root_span: SpanKind::Agent(root),
                config: Config::new(),
                state: SessionState::new(),
            }
        }
    }

    impl TraceSession for AgentLikeSession {
        fn tracer(&self) -> Option<&Tracer> {
            Some(&self.tracer)
        }
        fn session_id(&self) -> &str {
            "agent-sess"
        }
        fn config(&self) -> &Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            &self.state
        }
        fn workflow_id(&self) -> &str {
            "agent-sess"
        }
        fn current_span(&self) -> Option<SpanKind> {
            Some(self.root_span.clone())
        }
    }

    #[test]
    fn trace_success_fires_start_then_end() {
        let s = AgentLikeSession::new();
        let root_id = match &s.root_span {
            SpanKind::Agent(a) => a.base.invoke_id.clone(),
            _ => unreachable!(),
        };
        let result =
            decorate_model_with_trace(&s, "DashScope", &[json!({"prompt": "hi"})], |args| {
                Ok(json!({"answer": format!("{:?}", args[0])}))
            })
            .unwrap();
        assert_eq!(result["answer"].as_str().unwrap().contains("hi"), true);

        // A child agent span was created (parented to root) with invoke_type=llm.
        let mgr = s.tracer.get_tracer_agent_span_manager();
        let root = mgr.get_span(&root_id).unwrap();
        let child_ids = match &root {
            SpanKind::Agent(a) => a.base.child_invokes_id.clone().unwrap_or_default(),
            _ => unreachable!(),
        };
        assert_eq!(child_ids.len(), 1, "root should have one traced child");
        let child = mgr.get_span(&child_ids[0]).unwrap();
        match child {
            SpanKind::Agent(a) => {
                assert_eq!(a.invoke_type.as_deref(), Some("llm"));
                assert_eq!(a.name.as_deref(), Some("DashScope"));
                assert_eq!(a.base.parent_invoke_id.as_deref(), Some(root_id.as_str()));
                assert!(a.base.end_time.is_some(), "end should have fired");
                assert_eq!(a.base.status.as_deref(), Some("finish"));
                // Java wraps outputs as `{"outputs": result}` (TracerDecorator.trace).
                let outs = a.base.outputs.as_ref().unwrap();
                assert_eq!(
                    outs["outputs"]["answer"].as_str().unwrap().contains("hi"),
                    true
                );
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn trace_error_fires_start_then_error_and_rethrows() {
        let s = AgentLikeSession::new();
        let err = decorate_tool_with_trace(&s, "MyTool", &[json!({})], |_| {
            Err(build_error(
                crate::common::exception::StatusCode::SessionError,
                "test",
            ))
        })
        .unwrap_err();
        assert_eq!(
            err.status(),
            crate::common::exception::StatusCode::SessionError
        );

        // The most-recent child span recorded an error.
        let mgr = s.tracer.get_tracer_agent_span_manager();
        let last = mgr.get_last_span().unwrap();
        match last {
            SpanKind::Agent(a) => {
                assert_eq!(a.invoke_type.as_deref(), Some("plugin"));
                assert!(a.base.error.is_some());
                assert_eq!(a.base.status.as_deref(), Some("error"));
                assert!(a.base.error.as_ref().unwrap().get("message").is_some());
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn trace_without_current_span_runs_untraced() {
        // A non-AgentSession (current_span None) -> callable runs, no span created.
        struct NoSpanSession {
            tracer: Tracer,
            config: Config,
            state: SessionState,
        }
        impl TraceSession for NoSpanSession {
            fn tracer(&self) -> Option<&Tracer> {
                Some(&self.tracer)
            }
            fn session_id(&self) -> &str {
                "x"
            }
            fn config(&self) -> &Config {
                &self.config
            }
            fn state(&self) -> &dyn State {
                &self.state
            }
            fn workflow_id(&self) -> &str {
                "x"
            }
        }
        let cm = Arc::new(CallbackManager::new());
        let swm = Arc::new(StreamWriterManager::new(None));
        let tracer = Tracer::new();
        tracer.init(Arc::clone(&swm), Arc::clone(&cm));
        let s = NoSpanSession {
            tracer,
            config: Config::new(),
            state: SessionState::new(),
        };
        let before = s.tracer.get_tracer_agent_span_manager().get_last_span();
        let r = decorate_model_with_trace(&s, "M", &[json!({})], |_| Ok(json!(42))).unwrap();
        assert_eq!(r, 42);
        // No new span created (last span unchanged / still None):
        let after = s.tracer.get_tracer_agent_span_manager().get_last_span();
        assert_eq!(before.is_some(), after.is_some());
    }

    #[test]
    fn trace_evaluator_resolves_without_typo_bug() {
        // Java's evaluator decorator path threw "event name not isExists" because
        // of the "evalutor" typo. The enum-dispatch redesign routes correctly.
        let s = AgentLikeSession::new();
        let r = trace(&s, InvokeType::Evaluator, Map::new(), &[json!({})], |_| {
            Ok(json!("ok"))
        })
        .unwrap();
        assert_eq!(r, "ok");
        let last = s
            .tracer
            .get_tracer_agent_span_manager()
            .get_last_span()
            .unwrap();
        match last {
            SpanKind::Agent(a) => assert_eq!(a.invoke_type.as_deref(), Some("evaluator")),
            _ => unreachable!(),
        }
    }
}
