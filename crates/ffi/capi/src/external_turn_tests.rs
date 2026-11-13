use super::*;
use crate::*;
use async_trait::async_trait;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseModelClient, Model, ModelClientConfig, ToolCall,
};
use openjiuwen_core::tools::ToolInfo;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
fn sv(s: &str) -> OpenJiuwenStringView {
    OpenJiuwenStringView {
        data: s.as_ptr(),
        size: s.len(),
    }
}
fn jv(s: &str) -> OpenJiuwenJsonView {
    OpenJiuwenJsonView {
        data: s.as_ptr(),
        size: s.len(),
    }
}
struct Recording {
    seen: Arc<Mutex<Vec<Value>>>,
}
impl Recording {
    fn reply(&self, messages: &[BaseMessage]) -> AssistantMessage {
        self.seen.lock().unwrap().push(json!(messages));
        let last = messages.last().unwrap();
        let mut reply = AssistantMessage::new("fixture answer");
        if last.role == "user" && last.content == "two-step" {
            reply.tool_calls = Some(vec![ToolCall::new("model-call", "fixture_tool", "{}")]);
        }
        reply
    }
}
#[async_trait]
impl BaseModelClient for Recording {
    async fn invoke(
        &self,
        _: &str,
        m: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(self.reply(m))
    }
    fn stream(
        &self,
        _: &str,
        m: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let response = self.reply(m);
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = response.content.as_str().map(str::to_owned);
        chunk.tool_calls = response.tool_calls;
        chunk.finish_reason = response.finish_reason;
        Box::pin(futures::stream::once(async move { Ok(chunk) }))
    }
}
unsafe extern "C" fn tool(
    _: *mut std::ffi::c_void,
    _: OpenJiuwenJsonView,
    out: *mut OpenJiuwenOwnedJson,
    _: *mut OpenJiuwenError,
) -> i32 {
    write_json(out, &json!({"ok":true})).unwrap();
    0
}
unsafe fn setup(
    id: &str,
) -> (
    *mut OpenJiuwenRuntime,
    *mut OpenJiuwenReactAgent,
    Arc<Mutex<Vec<Value>>>,
) {
    let mut runtime = std::ptr::null_mut();
    let mut agent = std::ptr::null_mut();
    assert_eq!(
        openjiuwen_runtime_new(std::ptr::null(), &mut runtime, std::ptr::null_mut()),
        0
    );
    let card = OpenJiuwenAgentCard {
        struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
        id: sv(id),
        name: sv(id),
        description: sv("fixture"),
        input_params: OpenJiuwenJsonView::default(),
        output_params: OpenJiuwenJsonView::default(),
    };
    assert_eq!(
        openjiuwen_react_agent_new(runtime, &card, &mut agent, std::ptr::null_mut()),
        0
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    (*agent)
        .agent
        .blocking_lock()
        .set_llm(Some(Model::with_client(
            Box::new(Recording { seen: seen.clone() }),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
    (runtime, agent, seen)
}
fn turn() -> Value {
    json!({"request_id":"external-1","messages":[
        {"role":"user","content":"set volume 20"},
        {"role":"assistant","tool_calls":[{"id":"direct-1","name":"volume","arguments":"{\"value\":20}"}]},
        {"role":"tool","tool_call_id":"direct-1","name":"volume","content":"volume=20"},
        {"role":"assistant","content":"volume is 20"}
    ]})
}
#[test]
fn external_tool_turn_is_saved_paired_idempotent_and_seen_next_turn() {
    unsafe {
        let (runtime, agent, seen) = setup("external-turn-contract");
        let mut out = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let text = turn().to_string();
        let session = "external-turn-session";
        assert_eq!(
            openjiuwen_react_agent_commit_external_turn(
                agent,
                sv(session),
                jv(&text),
                &mut out,
                &mut error
            ),
            0
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&take_owned_json(&mut out)).unwrap()["committed"],
            true
        );
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            openjiuwen_react_agent_commit_external_turn(
                agent,
                sv(session),
                jv(&text),
                &mut out,
                &mut error
            ),
            0
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&take_owned_json(&mut out)).unwrap()["committed"],
            false
        );
        let mut changed = turn();
        changed["messages"][3]["content"] = json!("conflict");
        assert_ne!(
            openjiuwen_react_agent_commit_external_turn(
                agent,
                sv(session),
                jv(&changed.to_string()),
                &mut out,
                &mut error
            ),
            0
        );
        clear_error(&mut error);
        let mut broken = turn();
        broken["request_id"] = json!("bad-pair");
        broken["messages"][2]["tool_call_id"] = json!("wrong");
        assert_ne!(
            openjiuwen_react_agent_commit_external_turn(
                agent,
                sv(session),
                jv(&broken.to_string()),
                &mut out,
                &mut error
            ),
            0
        );
        clear_error(&mut error);
        let options = OpenJiuwenInvokeOptions {
            struct_size: std::mem::size_of::<OpenJiuwenInvokeOptions>() as u32,
            session_id: sv(session),
            timeout_ms: 0,
        };
        assert_eq!(
            openjiuwen_react_agent_invoke(
                agent,
                jv(r#"{"query":"what is the volume?"}"#),
                &options,
                &mut out,
                &mut error
            ),
            0
        );
        free_owned_json(&mut out);
        let records = seen.lock().unwrap();
        let messages = records[0].as_array().unwrap();
        assert_eq!(
            messages
                .iter()
                .filter(|m| m["content"] == "set volume 20")
                .count(),
            1
        );
        assert!(messages.iter().any(|m| m["role"] == "tool"
            && m["tool_call_id"] == "direct-1"
            && m["content"] == "volume=20"));
        drop(records);
        openjiuwen_react_agent_free(agent);
        openjiuwen_runtime_free(runtime);
    }
}

#[test]
fn few_shot_is_visible_each_model_step_and_not_persisted_or_leaked() {
    unsafe {
        let (runtime, agent, seen) = setup("request-context-contract");
        let mut out = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let tc = OpenJiuwenToolCard {
            struct_size: std::mem::size_of::<OpenJiuwenToolCard>() as u32,
            id: sv("fixture_tool"),
            name: sv("fixture_tool"),
            description: sv("fixture"),
            input_params: jv(r#"{"type":"object","properties":{}}"#),
            properties: OpenJiuwenJsonView::default(),
        };
        let cb = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata: std::ptr::null_mut(),
            invoke: Some(tool),
            destroy: None,
        };
        assert_eq!(
            openjiuwen_react_agent_add_tool(agent, &tc, &cb, &mut error),
            0
        );
        let options = OpenJiuwenInvokeOptions {
            struct_size: std::mem::size_of::<OpenJiuwenInvokeOptions>() as u32,
            session_id: sv("request-context-session"),
            timeout_ms: 0,
        };
        let examples = r#"[{"role":"user","content":"few-shot-example"},{"role":"assistant","content":"few-shot-response"}]"#;
        assert_eq!(
            openjiuwen_react_agent_invoke_with_context(
                agent,
                jv(r#"{"query":"two-step"}"#),
                &options,
                jv(examples),
                &mut out,
                &mut error
            ),
            0,
            "{}",
            String::from_utf8_lossy(&take_owned_json(&mut error.details))
        );
        free_owned_json(&mut out);
        {
            let records = seen.lock().unwrap();
            assert_eq!(records.len(), 2);
            for record in records.iter() {
                assert_eq!(
                    record
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|m| m["content"] == "few-shot-example")
                        .count(),
                    1
                );
            }
        }
        let mut stream = std::ptr::null_mut();
        assert_eq!(
            openjiuwen_react_agent_stream_with_context(
                agent,
                jv(r#"{"query":"stream turn"}"#),
                &options,
                jv(examples),
                &mut stream,
                &mut error
            ),
            0
        );
        loop {
            let mut event = OpenJiuwenStreamEvent::default();
            let rc = openjiuwen_agent_stream_poll(stream, 5000, &mut event, &mut error);
            let terminal = event.type_ == OpenJiuwenStreamEventType::Completed;
            let failed = event.type_ == OpenJiuwenStreamEventType::Error;
            openjiuwen_agent_stream_event_free(&mut event);
            assert!(!failed, "unexpected stream error");
            if rc == STATUS_CLOSED || terminal {
                break;
            }
            assert_eq!(rc, 0);
        }
        openjiuwen_agent_stream_free(stream);
        assert_eq!(
            seen.lock().unwrap()[2]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["content"] == "few-shot-example")
                .count(),
            1
        );
        assert_eq!(
            openjiuwen_react_agent_invoke(
                agent,
                jv(r#"{"query":"no examples now"}"#),
                &options,
                &mut out,
                &mut error
            ),
            0
        );
        free_owned_json(&mut out);
        assert!(!seen
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .to_string()
            .contains("few-shot-example"));
        assert_ne!(
            openjiuwen_react_agent_invoke_with_context(
                agent,
                jv(r#"{"query":"bad"}"#),
                &options,
                jv(r#"[{"role":"system","content":"bad"}]"#),
                &mut out,
                &mut error
            ),
            0
        );
        clear_error(&mut error);
        openjiuwen_react_agent_free(agent);
        openjiuwen_runtime_free(runtime);
    }
}
