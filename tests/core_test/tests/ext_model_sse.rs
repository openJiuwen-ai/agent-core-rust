//! Migrated from Java
//! `extension-contract/.../scenario/ModelSseScenarioTest.java`.
//!
//! Ported cases:
//! - real HTTP SSE merges tool-call fragments, preserves whitespace and parses
//!   usage/finish metadata;
//! - stream HTTP 503 maps to an error carrying status=503.
//!
//! Not ported: `realHttpStreamIdleTimeoutShouldFailPromptly` — Rust's
//! `OpenAIModelClient` has no separate per-stream `idleTimeout` parameter
//! (configured HTTP timeout applies to the whole request).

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

fn start_server(status: u16, content_type: &'static str, body: String) -> (u16, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback server");
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let headers = Arc::new(Mutex::new(Vec::new()));
    let bodies_t = bodies.clone();
    let headers_t = headers.clone();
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
        let header_text = String::from_utf8_lossy(&raw[..header_end]).to_string();
        let content_length = header_text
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
        headers_t.lock().unwrap().push(header_text);
        bodies_t
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(&raw[header_end..]).to_string());
        let reason = if status == 200 { "OK" } else { "Error" };
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    });
    (port, bodies, headers)
}

fn new_client(port: u16, headers: serde_json::Value) -> OpenAIModelClient {
    let mut config = ModelClientConfig::new("OpenAI", "sk-test", &format!("http://127.0.0.1:{port}/v1"));
    config.timeout = 5.0;
    config.max_retries = 0;
    config.headers = Some(headers);
    OpenAIModelClient::new(ModelRequestConfig::new("demo"), config).unwrap()
}

#[tokio::test]
async fn real_http_sse_should_merge_tool_call_fragments_preserve_whitespace_and_parse_usage() {
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Let me \"},\"finish_reason\":null}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"\\n\"},\"finish_reason\":null}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"look\",\"arguments\":\"{\\\"ci\"}}]},\"finish_reason\":null}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"ty\\\":\\\"Shenzhen\\\"}\"}}]},\"finish_reason\":null}]}\n\n\
               data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n\
               data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5,\"total_tokens\":15}}\n\n\
               data: [DONE]\n\n"
        .to_string();
    let (port, bodies, headers) =
        start_server(200, "text/event-stream", sse);
    let client = new_client(port, serde_json::json!({"X-Trace": "ext"}));

    let mut stream = client.stream("demo", &[user_message("hello sse")], None);
    let mut merged = AssistantMessageChunk::empty();
    let mut chunks = 0usize;
    while let Some(item) = stream.next().await {
        let chunk = item.expect("chunk parses");
        chunks += 1;
        merged.add(&chunk);
    }

    assert!(chunks >= 4, "expected multiple SSE chunks, got {chunks}");
    assert_eq!(merged.content.as_deref(), Some("Let me \n"));
    assert_eq!(merged.finish_reason.as_deref(), Some("tool_calls"));
    let usage = merged.usage_metadata.expect("usage metadata");
    assert_eq!(usage.input_tokens, 10);
    assert_eq!(usage.output_tokens, 5);
    assert_eq!(usage.total_tokens, 15);
    let calls = merged.tool_calls.expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(calls[0].name, "look");
    assert_eq!(calls[0].arguments, "{\"city\":\"Shenzhen\"}");
    assert_eq!(calls[0].index, Some(0));

    let bodies = bodies.lock().unwrap();
    let headers = headers.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].contains("\"stream\":true"));
    assert!(bodies[0].contains("\"model\":\"demo\""));
    assert!(bodies[0].contains("hello sse"));
    assert!(headers[0].contains("X-Trace: ext") || headers[0].contains("x-trace: ext"));
    assert!(headers[0].contains("Bearer sk-test"));
}

#[tokio::test]
async fn real_http_stream_http_error_should_raise_error_with_status() {
    let (port, _bodies, _headers) =
        start_server(503, "text/plain", "upstream down".to_string());
    let client = new_client(port, serde_json::Value::Null);

    let mut stream = client.stream("demo", &[user_message("hello")], None);
    let mut error = None;
    while let Some(item) = stream.next().await {
        if let Err(err) = item {
            error = Some(err);
            break;
        }
    }
    let error = error.expect("stream must yield an error");
    let message = error.message();
    assert!(message.contains("status=503"), "unexpected error: {message}");
    assert!(
        message.contains("upstream down") || format!("{error:?}").contains("upstream down"),
        "unexpected error: {error:?}"
    );
}
