//! Migrated from Java
//! `agent-core-contract/.../scenario/LlmProtocolFunctionalTest.java`.
//!
//! Rust differences:
//! - Java `com.sun.net.httpserver.HttpServer` → a minimal std `TcpListener`
//!   loopback server (one request per test).
//! - Java `OpenAiCompatibleModelClient.invoke(List, ...args)` → Rust
//!   `OpenAIModelClient::invoke_with_config` / `BaseModelClient::stream`.
//! - Attempts default to 3 retries; the error-path tests set `max_retries = 0`
//!   so a 5xx is surfaced once instead of retried.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use futures::StreamExt;
use openjiuwen_core::models::{
    AssistantMessageChunk, BaseModelClient, ModelClientConfig, ModelRequestConfig,
    OpenAIModelClient,
};
use openjiuwen_agent_core_tests::user_message;
use serde_json::Value;

struct CapturedRequest {
    headers: String,
    body: String,
}

fn start_server(
    status: u16,
    content_type: &'static str,
    response_body: String,
) -> (u16, Arc<Mutex<CapturedRequest>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback server");
    let port = listener.local_addr().unwrap().port();
    let captured = Arc::new(Mutex::new(CapturedRequest {
        headers: String::new(),
        body: String::new(),
    }));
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
        let body = String::from_utf8_lossy(&raw[header_end..]).to_string();
        {
            let mut c = captured_for_thread.lock().unwrap();
            c.headers = headers;
            c.body = body;
        }
        let response = format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            if status == 200 { "OK" } else { "Error" },
            response_body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    });
    (port, captured)
}

fn new_client(port: u16, max_retries: u32) -> OpenAIModelClient {
    let mut config = ModelClientConfig::new("openai", "test-key", &format!("http://127.0.0.1:{port}/v1"));
    config.timeout = 5.0;
    config.verify_ssl = false;
    config.max_retries = max_retries;
    OpenAIModelClient::new(ModelRequestConfig::new("test-model"), config).unwrap()
}

#[tokio::test]
async fn invoke_should_send_openai_request_and_parse_response_fields() {
    let response = r#"{
      "id": "chatcmpl-1",
      "model": "test-model",
      "choices": [{
        "index": 0,
        "message": {
          "role": "assistant",
          "content": "hello from http",
          "reasoning_content": "why",
          "tool_calls": [{
            "id": "call_1",
            "type": "function",
            "function": {"name": "lookup_status", "arguments": "{\"value\":\"x\"}"}
          }]
        },
        "finish_reason": "tool_calls"
      }],
      "usage": {
        "prompt_tokens": 3,
        "completion_tokens": 4,
        "total_tokens": 7,
        "prompt_tokens_details": {"cached_tokens": 1}
      }
    }"#;
    let (port, captured) = start_server(200, "application/json", response.to_string());
    let client = new_client(port, 0);

    let mut override_config = ModelRequestConfig::new("test-model");
    override_config.max_tokens = Some(32);
    override_config.temperature = 0.2;
    override_config.top_p = 0.9;
    let message = client
        .invoke_with_config(
            "test-model",
            &[user_message("hi")],
            None,
            Some(&override_config),
        )
        .await
        .expect("invoke succeeds");

    let captured = captured.lock().unwrap();
    assert!(
        captured.headers.contains("Bearer test-key"),
        "missing auth header: {}",
        captured.headers
    );
    assert!(
        captured
            .headers
            .to_ascii_lowercase()
            .contains("content-type: application/json"),
        "missing content type: {}",
        captured.headers
    );
    let request: Value = serde_json::from_str(&captured.body).expect("request body is JSON");
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], false);
    assert_eq!(request["max_tokens"], 32);
    assert_eq!(request["messages"][0]["role"], "user");
    assert_eq!(request["messages"][0]["content"], "hi");

    assert_eq!(message.content_str(), "hello from http");
    assert_eq!(message.reasoning_content.as_deref(), Some("why"));
    assert_eq!(message.finish_reason.as_deref(), Some("tool_calls"));
    let calls = message.tool_calls.expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(calls[0].name, "lookup_status");
    assert_eq!(calls[0].arguments, "{\"value\":\"x\"}");
    let usage = message.usage_metadata.expect("usage metadata");
    assert_eq!(usage.input_tokens, 3);
    assert_eq!(usage.output_tokens, 4);
    assert_eq!(usage.total_tokens, 7);
    assert_eq!(usage.cache_tokens, 1);
}

#[tokio::test]
async fn stream_should_parse_sse_content_reasoning_tool_call_arguments_and_usage() {
    let sse = [
        "data: {\"model\":\"test-model\",\"choices\":[{\"delta\":{\"reasoning_content\":\"think\"},\"finish_reason\":null}]}",
        "data: {\"model\":\"test-model\",\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}",
        "data: {\"model\":\"test-model\",\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}",
        "data: {\"model\":\"test-model\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"lookup_status\",\"arguments\":\"{\\\"value\\\":\\\"a\"}}]}}]}",
        "data: {\"model\":\"test-model\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}",
        "data: {\"model\":\"test-model\",\"choices\":[],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":3,\"total_tokens\":5}}",
        "data: [DONE]",
        "",
    ]
    .join("\n");
    let (port, captured) = start_server(200, "text/event-stream", sse);
    let client = new_client(port, 0);

    let mut stream = client.stream("test-model", &[user_message("hi")], None);
    let mut chunks: Vec<AssistantMessageChunk> = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.expect("stream chunk parses"));
    }
    assert!(!chunks.is_empty());

    let request: Value =
        serde_json::from_str(&captured.lock().unwrap().body).expect("request body is JSON");
    assert_eq!(request["stream"], true);

    let mut merged = AssistantMessageChunk::empty();
    for chunk in &chunks {
        merged.add(chunk);
    }
    assert_eq!(merged.content.as_deref(), Some("hello"));
    assert_eq!(merged.reasoning_content.as_deref(), Some("think"));
    assert_eq!(merged.finish_reason.as_deref(), Some("tool_calls"));
    let calls = merged.tool_calls.expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(calls[0].name, "lookup_status");
    assert_eq!(calls[0].arguments, "{\"value\":\"a\"}");
    assert_eq!(
        merged.usage_metadata.as_ref().map(|u| u.total_tokens),
        Some(5)
    );
}

#[tokio::test]
async fn http_error_should_be_converted_to_error_with_status_code_and_body() {
    let (port, _captured) = start_server(
        500,
        "application/json",
        "{\"error\":\"server error\"}".to_string(),
    );
    let client = new_client(port, 0);

    let error = client
        .invoke("test-model", &[user_message("hi")], None)
        .await
        .expect_err("HTTP 500 must error");

    let message = error.message();
    assert!(message.contains("status=500"), "unexpected error: {message}");
    assert!(
        message.contains("server error") || format!("{error:?}").contains("server error"),
        "unexpected error: {error:?}"
    );
}

#[tokio::test]
async fn stream_http_error_should_be_converted_to_error() {
    let (port, _captured) = start_server(
        503,
        "application/json",
        "{\"error\":\"service unavailable\"}".to_string(),
    );
    let client = new_client(port, 0);

    let mut stream = client.stream("test-model", &[user_message("hi")], None);
    let mut failed_message = None;
    while let Some(item) = stream.next().await {
        if let Err(error) = item {
            failed_message = Some(error.message().to_string());
            break;
        }
    }
    let message = failed_message.expect("HTTP 503 must yield one stream error");
    assert!(message.contains("status=503"), "unexpected error: {message}");
}
