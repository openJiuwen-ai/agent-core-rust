//! An SSE completion marker must finish the stream without waiting for HTTP EOF.
#![cfg(feature = "models-openai")]

use openjiuwen_core::models::{
    AssistantMessageChunk, BaseModelClient, ModelClientConfig, ModelRequestConfig,
    OpenAIModelClient,
};

#[tokio::test]
async fn stream_done_finishes_before_transport_eof_and_preserves_usage() {
    use futures::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (release_body, hold_body) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut bytes = [0; 1024];
        loop {
            let count = socket.read(&mut bytes).await.unwrap();
            assert!(count > 0, "client closed before sending request");
            request.extend_from_slice(&bytes[..count]);
            if let Some(header_end) = request.windows(4).position(|v| v == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if request.len() >= header_end + 4 + content_length {
                    break;
                }
            }
        }

        let events = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"memory survived\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n",
            events.len(),
            events
        );
        socket.write_all(response.as_bytes()).await.unwrap();
        // Intentionally omit the terminating HTTP chunk and keep the body
        // open until the client has finished consuming the SSE protocol.
        let _ = hold_body.await;
    });

    let client = OpenAIModelClient::new(
        ModelRequestConfig::new("test-model"),
        ModelClientConfig::new("OpenAI", "test-key", &format!("http://{address}/v1")),
    )
    .unwrap();
    let completed = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        client.stream("test-model", &[], None).collect::<Vec<_>>(),
    )
    .await;
    let _ = release_body.send(());
    server.await.unwrap();

    let chunks = completed.expect("[DONE] must finish without waiting for HTTP body EOF");
    let mut merged = AssistantMessageChunk::empty();
    for chunk in chunks {
        merged.add(&chunk.expect("completed SSE must not report a transport error"));
    }
    assert_eq!(merged.content.as_deref(), Some("memory survived"));
    assert_eq!(merged.finish_reason.as_deref(), Some("stop"));
    assert_eq!(merged.usage_metadata.unwrap().total_tokens, 6);
}
