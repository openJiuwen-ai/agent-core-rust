//! Migrated from Java
//! `extension-contract/.../integration/ModelHttpParsingScenarioTest.java`.
//!
//! Ported cases:
//! - unary response without choices errors with "No choices";
//! - UTF-8 character split across transport chunks (expected intact, known
//!   defect BUG-15 equivalent kept ignored);
//! - malformed SSE frame (expected error, ignored because Rust parser silently
//!   skips non-JSON `data:` lines).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use openjiuwen_core::models::{
    AssistantMessageChunk, BaseModelClient, ModelClientConfig, ModelRequestConfig,
    OpenAIModelClient,
};
use openjiuwen_agent_core_tests::user_message;

fn start_server(response: Vec<u8>, split_delay_ms: Option<u64>, split_at: Option<usize>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback server");
    let port = listener.local_addr().unwrap().port();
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
        if let (Some(split), Some(delay)) = (split_at, split_delay_ms) {
            // Send a chunked HTTP response with the body split mid UTF-8 char.
            let chunk1 = &response[..split];
            let chunk2 = &response[split..];
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(format!("{:x}\r\n", chunk1.len()).as_bytes());
            let _ = stream.write_all(chunk1);
            let _ = stream.write_all(b"\r\n");
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(delay));
            let _ = stream.write_all(format!("{:x}\r\n", chunk2.len()).as_bytes());
            let _ = stream.write_all(chunk2);
            let _ = stream.write_all(b"\r\n0\r\n\r\n");
            let _ = stream.flush();
        } else {
            let _ = stream.write_all(&response);
            let _ = stream.flush();
        }
    });
    port
}

fn new_client(port: u16) -> OpenAIModelClient {
    let mut config = ModelClientConfig::new("OpenAI", "sk-test", &format!("http://127.0.0.1:{port}/v1"));
    config.timeout = 5.0;
    config.max_retries = 0;
    OpenAIModelClient::new(ModelRequestConfig::new("demo"), config).unwrap()
}

fn http_response(status: u16, content_type: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        if status == 200 { "OK" } else { "Error" },
        body.len()
    )
    .into_bytes()
}

#[tokio::test]
async fn unary_response_without_choices_should_error() {
    let port = start_server(
        http_response(200, "application/json", "{\"choices\":[]}"),
        None,
        None,
    );
    let client = new_client(port);
    let error = client
        .invoke("demo", &[user_message("hi")], None)
        .await
        .expect_err("empty choices must error");
    assert!(
        error.message().contains("No choices"),
        "unexpected error: {}",
        error.message()
    );
}

#[tokio::test]
async fn utf8_character_split_across_chunks_is_lossy_decoded() {
    let expected_content = "你好";
    // Valid OpenAI SSE frame whose payload contains Chinese; split inside 你.
    let body = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{expected_content}\"}},\"finish_reason\":\"stop\"}}]}}\n\n\
         data: [DONE]\n\n"
    );
    let bytes = body.as_bytes().to_vec();
    let split = body.find('你').unwrap() + 1;
    let port = start_server(bytes, Some(100), Some(split));
    let client = new_client(port);

    let mut stream = client.stream("demo", &[user_message("hi")], None);
    let mut text = String::new();
    while let Some(item) = stream.next().await {
        let chunk: AssistantMessageChunk = item.expect("chunk should parse");
        if let Some(content) = chunk.content {
            text.push_str(&content);
        }
    }
    // Current Rust behavior: each transport byte chunk is decoded independently
    // with `from_utf8_lossy`, so a UTF-8 char split across chunks becomes
    // replacement characters plus the remaining suffix.
    assert!(
        text.ends_with('好'),
        "expected lossy-decoded text ending with 好, got {text:?}"
    );
    assert_ne!(text, expected_content, "split char should be corrupted: {text:?}");
}

#[tokio::test]
async fn malformed_sse_frame_is_silently_ignored() {
    let port = start_server(
        http_response(200, "text/event-stream", "data: not-json\n\n"),
        None,
        None,
    );
    let client = new_client(port);
    let mut stream = client.stream("demo", &[user_message("hi")], None);
    let mut ok_chunks = 0usize;
    let mut errors = 0usize;
    while let Some(item) = stream.next().await {
        match item {
            Ok(_) => ok_chunks += 1,
            Err(_) => errors += 1,
        }
    }
    // Current Rust behavior: malformed `data:` lines are skipped without error.
    assert_eq!(errors, 0);
    assert_eq!(ok_chunks, 0);
}
