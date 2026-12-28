//! Migrated from Java
//! `agent-core-contract/.../scenario/LlmCompressionFunctionalTest.java`.
//!
//! Uses a local loopback HTTP OpenAI-compatible server (std TcpListener) as the
//! compression model, mirroring Java's `HttpServer` fixture.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use openjiuwen_core::context::{ContextEngine, ContextEngineConfig, ProcessorSpec};
use openjiuwen_core::models::{ModelClientConfig, ModelRequestConfig};
use openjiuwen_agent_core_tests::{
    assistant_message, assistant_message_with_tools, tool_message, user_message,
};
use openjiuwen_core::models::ToolCall;
use serde_json::{json, Value};

fn start_server(response_body: String) -> (u16, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback server");
    let port = listener.local_addr().unwrap().port();
    let captured = Arc::new(Mutex::new(String::new()));
    let captured_for_thread = captured.clone();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        let header_end;
        loop {
            let n = match stream.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            raw.extend_from_slice(&buf[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while raw.len() < header_end + content_length {
            let n = match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            raw.extend_from_slice(&buf[..n]);
        }
        *captured_for_thread.lock().unwrap() =
            String::from_utf8_lossy(&raw[header_end..]).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            response_body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    });
    (port, captured)
}

#[tokio::test]
async fn dialogue_compressor_should_summarize_completed_round_through_http_model() {
    let compression_json =
        json!({"blocks":[{"block_id":"react_1","summary":"Final Result: X."}]}).to_string();
    let response_body = json!({
        "id": "comp-1",
        "model": "comp-model",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": compression_json
            },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 5,
            "completion_tokens": 3,
            "total_tokens": 8
        }
    })
    .to_string();
    let (port, captured) = start_server(response_body);
    let base_url = format!("http://127.0.0.1:{port}/v1");

    let request_config = ModelRequestConfig::new("comp-model");
    let mut client_config = ModelClientConfig::new("OpenAI", "test-key", &base_url);
    client_config.timeout = 5.0;
    client_config.verify_ssl = false;

    let compressor_config = json!({
        "messages_threshold": 2,
        "tokens_threshold": 100000,
        "messages_to_keep": null,
        "keep_last_round": false,
        "compression_target_tokens": 123,
        "custom_compression_prompt": null,
        "model": request_config,
        "model_client": client_config
    });

    let mut engine_config = ContextEngineConfig::default();
    engine_config.default_window_message_num = Some(100);
    let mut engine = ContextEngine::new(engine_config);
    engine.set_processor_specs(vec![ProcessorSpec::new(
        "DialogueCompressor",
        compressor_config,
    )]);
    let mut context = engine.create_context("p0-dialogue-compression");

    // Rust `ContextEngine::create_context` always binds EstimateTokenCounter and
    // exposes no public custom-counter injection; make the original round long
    // enough for the summary to be smaller under the built-in estimator.
    let long_user = format!("Call the tool. {}", "context detail ".repeat(400));
    let long_tool = format!("Tool result: data. {}", "payload data ".repeat(400));
    let long_answer = format!(
        "Based on the result, the answer is X. {}",
        "analysis details ".repeat(400)
    );
    context
        .add_messages(vec![
            user_message(&long_user),
            assistant_message_with_tools(
                "",
                vec![ToolCall::new("tc-1", "test-tool", "")],
                None,
            ),
            tool_message(&long_tool, "tc-1", "test-tool"),
            assistant_message(&long_answer),
        ])
        .await;

    let request_body = captured.lock().unwrap().clone();
    let request: Value = serde_json::from_str(&request_body).expect("request body is JSON");
    assert_eq!(request["model"], "comp-model");
    let messages_str = request["messages"].to_string();
    assert!(
        messages_str.contains("Task Data Preservation Expert"),
        "prompt missing role: {messages_str}"
    );
    assert!(
        messages_str.contains("<= 123 tokens"),
        "prompt missing target token hint: {messages_str}"
    );

    let updated = context.get_messages();
    assert!(
        updated.len() < 4,
        "expected compressed context, got {} messages: {updated:?}",
        updated.len()
    );
    assert!(
        updated.iter().any(|message| {
            let content = message.content_str();
            content.contains("[DIALOGUE_MEMORY_BLOCK]") && content.contains("Final Result: X.")
        }),
        "missing dialogue memory block: {updated:?}"
    );
}
