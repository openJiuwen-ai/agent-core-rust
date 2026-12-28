//! Migrated from Java
//! `extension-contract/.../scenario/ExtensionModelFactoryScenarioTest.java`.
//!
//! Rust differences:
//! - Java `FrameworkModelClientFactory` wraps an engine-backed client and
//!   validates the provider name / output; Rust exposes the
//!   `ModelClientFactory` SPI directly (`register_factory` + `Model::new`).
//! - The provider-backed client here is Rust's `OpenAIModelClient`; the local
//!   loopback HTTP server plays the OpenAI-compatible endpoint.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use futures::StreamExt;
use openjiuwen_core::models::{
    register_factory, BaseModelClient, Model, ModelClientConfig, ModelClientFactory,
    ModelRequestConfig, OpenAIModelClient,
};
use openjiuwen_agent_core_tests::user_message;

struct OpenAiFactory {
    provider: String,
}

impl ModelClientFactory for OpenAiFactory {
    fn provider_name(&self) -> &str {
        &self.provider
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, openjiuwen_core::common::exception::BaseError> {
        Ok(Box::new(OpenAIModelClient::new(model_config, client_config)?))
    }
}

fn start_server(responses: Vec<(u16, &'static str, String)>) -> (u16, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback server");
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let headers = Arc::new(Mutex::new(Vec::new()));
    let bodies_t = bodies.clone();
    let headers_t = headers.clone();
    thread::spawn(move || {
        for (status, content_type, body) in responses {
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
        }
    });
    (port, bodies, headers)
}

#[tokio::test]
async fn framework_factory_should_wire_provider_client_through_model_invoke_and_stream() {
    let unary = r#"{"choices":[{"message":{"role":"assistant","content":"factory answer","reasoning_content":"brief"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#.to_string();
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"fac\"},\"finish_reason\":null}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"tory\"},\"finish_reason\":\"stop\"}]}\n\n\
               data: [DONE]\n\n"
        .to_string();
    let (port, bodies, headers) = start_server(vec![
        (200, "application/json", unary),
        (200, "text/event-stream", sse),
    ]);

    let provider = "ExtContractFactory";
    register_factory(Arc::new(OpenAiFactory {
        provider: provider.to_string(),
    }));
    let mut client_config =
        ModelClientConfig::new(provider, "sk-test", &format!("http://127.0.0.1:{port}/v1"));
    client_config.timeout = 5.0;
    client_config.max_retries = 0;
    let model = Model::new(client_config, Some(ModelRequestConfig::new("demo"))).expect("model new");

    let answer = model
        .invoke("demo", &[user_message("hello factory")], None)
        .await
        .expect("invoke succeeds");
    assert_eq!(answer.content_str(), "factory answer");
    assert_eq!(answer.finish_reason.as_deref(), Some("stop"));
    assert_eq!(answer.reasoning_content.as_deref(), Some("brief"));

    let mut stream = model.stream("demo", &[user_message("hello factory")], None);
    let mut parts = Vec::new();
    while let Some(item) = stream.next().await {
        let chunk = item.expect("stream chunk");
        if let Some(content) = chunk.content {
            parts.push(content);
        }
    }
    assert_eq!(parts, vec!["fac".to_string(), "tory".to_string()]);

    let bodies = bodies.lock().unwrap();
    let headers = headers.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(bodies[0].contains("\"model\":\"demo\""), "body0={}", bodies[0]);
    assert!(bodies[0].contains("hello factory"), "body0={}", bodies[0]);
    assert!(bodies[1].contains("\"stream\":true"), "body1={}", bodies[1]);
    assert_eq!(headers.len(), 2);
    assert!(headers.iter().all(|h| h.contains("Bearer sk-test")));
}

#[tokio::test]
async fn framework_factory_should_propagate_http_error() {
    let (port, _bodies, _headers) = start_server(vec![(
        503,
        "text/plain",
        "upstream unavailable".to_string(),
    )]);
    let provider = "ExtContractFail";
    register_factory(Arc::new(OpenAiFactory {
        provider: provider.to_string(),
    }));
    let mut client_config =
        ModelClientConfig::new(provider, "sk-test", &format!("http://127.0.0.1:{port}/v1"));
    client_config.timeout = 5.0;
    client_config.max_retries = 0;
    let model = Model::new(client_config, Some(ModelRequestConfig::new("demo"))).expect("model new");

    let error = model
        .invoke("demo", &[user_message("hello")], None)
        .await
        .expect_err("HTTP 503 must error");
    let message = error.message();
    assert!(message.contains("status=503"), "unexpected error: {message}");
    assert!(
        message.contains("upstream unavailable") || format!("{error:?}").contains("upstream unavailable"),
        "unexpected error: {error:?}"
    );
}
