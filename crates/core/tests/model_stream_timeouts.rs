//! 模型客户端配置的兼容性与流式响应超时。
#![cfg(feature = "models-openai")]

use std::time::Duration;

use openjiuwen_core::common::exception::StatusCode;
use openjiuwen_core::models::{BaseMessage, Model, ModelClientConfig, ModelRequestConfig};
use serde_json::{json, Value};

fn user_message() -> BaseMessage {
    serde_json::from_value(json!({"role": "user", "content": "hi"})).unwrap()
}

#[tokio::test]
async fn model_client_config_defaults_and_stream_timeouts() {
    use futures::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // 1. Serde backward compatibility (defaults)
    let legacy_json = json!({
        "client_id": "id1",
        "client_provider": "OpenAI",
        "api_key": "k",
        "api_base": "http://127.0.0.1:9999/v1"
    });
    let parsed: ModelClientConfig = serde_json::from_value(legacy_json).unwrap();
    assert!(!parsed.use_shared_llm_http_client);
    assert_eq!(parsed.stream_first_chunk_timeout, None);
    assert_eq!(parsed.stream_idle_timeout, None);

    // 2. First chunk timeout via local mock SSE server
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
            let _ = socket.write_all(headers.as_bytes()).await;
            let _ = socket.flush().await;
            // Delay sending first chunk past stream_first_chunk_timeout
            tokio::time::sleep(Duration::from_millis(400)).await;
        });

        let cfg = ModelClientConfig::new("OpenAI", "k", &format!("http://{addr}/v1"))
            .with_use_shared_llm_http_client(false)
            .with_stream_first_chunk_timeout(Some(0.08));
        let model = Model::new(cfg, Some(ModelRequestConfig::new("gpt-4o"))).unwrap();
        let mut s = model.stream("gpt-4o", &[user_message()], None);
        let item = s.next().await.expect("expected timeout error");
        let err = item.expect_err("must time out on first chunk");
        assert_eq!(err.status(), StatusCode::ModelCallFailed);
        assert_eq!(
            err.params().get("transport_kind").and_then(Value::as_str),
            Some("timeout")
        );
        server.abort();
    }

    // 3. Idle timeout after first chunk via local mock SSE server
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let first = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n";
            let _ = socket.write_all(first.as_bytes()).await;
            let _ = socket.flush().await;
            // Hang before second chunk past stream_idle_timeout
            tokio::time::sleep(Duration::from_millis(400)).await;
        });

        let cfg = ModelClientConfig::new("OpenAI", "k", &format!("http://{addr}/v1"))
            .with_use_shared_llm_http_client(true)
            .with_stream_first_chunk_timeout(Some(1.0))
            .with_stream_idle_timeout(Some(0.08));
        let model = Model::new(cfg, Some(ModelRequestConfig::new("gpt-4o"))).unwrap();
        let mut s = model.stream("gpt-4o", &[user_message()], None);
        let first_chunk = s.next().await.expect("first chunk").expect("first ok");
        assert_eq!(first_chunk.content.as_deref(), Some("hi"));
        let second = s.next().await.expect("expected idle timeout error");
        let err = second.expect_err("must time out on idle gap");
        assert_eq!(err.status(), StatusCode::ModelCallFailed);
        assert_eq!(
            err.params().get("transport_kind").and_then(Value::as_str),
            Some("timeout")
        );
        server.abort();
    }
}

#[tokio::test]
async fn stream_deadlines_include_headers_and_ignore_sse_comments() {
    use futures::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    for provider in [
        "OpenAI",
        #[cfg(feature = "models-inference-affinity")]
        "InferenceAffinity",
    ] {
        for phase in ["headers", "first_chunk", "idle"] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                socket.read(&mut buf).await.unwrap();
                if phase == "headers" {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    return;
                }
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                    .await
                    .unwrap();
                if phase == "idle" {
                    socket
                        .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n")
                        .await
                        .unwrap();
                }
                while socket.write_all(b": ping\n\n").await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            });
            let cfg = ModelClientConfig::new(provider, "k", &format!("http://{addr}"))
                .with_use_shared_llm_http_client(false)
                .with_stream_first_chunk_timeout(Some(0.12))
                .with_stream_idle_timeout(Some(0.08));
            let model = Model::new(cfg, Some(ModelRequestConfig::new("demo"))).unwrap();
            let mut stream = model.stream("demo", &[user_message()], None);
            if phase == "idle" {
                assert_eq!(
                    stream.next().await.unwrap().unwrap().content.as_deref(),
                    Some("hi")
                );
            }
            let err = tokio::time::timeout(Duration::from_secs(1), stream.next())
                .await
                .expect("deadline missed")
                .unwrap()
                .unwrap_err();
            assert_eq!(
                err.details().unwrap()["phase"],
                if phase == "idle" {
                    "idle"
                } else {
                    "first_chunk"
                }
            );
            assert_eq!(err.params()["transport_kind"], "timeout");
            server.abort();
        }
    }
}
