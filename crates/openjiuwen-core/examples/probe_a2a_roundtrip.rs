//! A2A server round-trip probe — spawns a Rust echo A2A server, then drives
//! the Rust A2A client against it. Validates the full end-to-end path:
//! - LF server speaks v1 `message/stream`, client speaks v1 → wire match.
//! - `send_streaming` yields `echo_chunk` artifacts + a terminal `echo_result`
//!   + `Task(Completed)`.
//! - `send_message` filters `*_chunk` and returns the terminal text.
//!
//! Run: `cargo run -p openjiuwen-core --example probe_a2a_roundtrip -- --query hello`

use std::net::SocketAddr;
use std::sync::Arc;

use futures::StreamExt;

use openjiuwen_core::extension::a2a::server::serve_echo;
use openjiuwen_core::extension::a2a::{A2aClient, A2aClientConfig, A2aEvent, build_client};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    openjiuwen_core::logging::init();

    let mut query = "hello".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--query" {
            query = args.next().expect("--query needs a value");
        }
    }

    let addr: SocketAddr = "127.0.0.1:9999".parse()?;
    let endpoint = format!("http://{addr}/a2a/jsonrpc/");

    // 1) Spawn the echo server.
    let server_endpoint = endpoint.clone();
    tokio::spawn(async move {
        if let Err(e) = serve_echo(&server_endpoint, addr).await {
            eprintln!("[roundtrip] server error: {}", e.message());
        }
    });
    // Give the listener a moment to bind.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    println!("[roundtrip] echo server spawned at {endpoint}");

    // 2) Build the client + drive it.
    let config = A2aClientConfig {
        endpoint: endpoint.clone(),
        streaming: true,
    };
    let client: Arc<dyn A2aClient> = build_client(config);

    let req = serde_json::json!({ "query": query.clone(), "conversation_id": "rt-1" });

    println!("[roundtrip] send_streaming (query={query:?})...");
    let mut stream = client.send_streaming(&req, 10.0).await?;
    let mut chunk_count = 0usize;
    let mut result_count = 0usize;
    let mut task_count = 0usize;
    while let Some(item) = stream.next().await {
        match item? {
            A2aEvent::ArtifactUpdate { event } => {
                let aid = event
                    .get("artifact")
                    .and_then(|a| a.get("artifactId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if aid.ends_with("_chunk") {
                    chunk_count += 1;
                } else {
                    result_count += 1;
                    let text = event
                        .get("artifact")
                        .and_then(|a| a.get("parts"))
                        .and_then(|p| p.get(0))
                        .and_then(|p| p.get("text"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    println!("[roundtrip]   result artifact '{aid}': {text:?}");
                }
            }
            A2aEvent::Task { .. } => task_count += 1,
            _ => {}
        }
    }
    println!(
        "[roundtrip] stream done: {chunk_count} chunks, {result_count} result artifact(s), {task_count} task event(s)"
    );

    println!("[roundtrip] send_message (merged final text)...");
    let text = client.send_message(&req, 10.0).await?;
    println!("[roundtrip] final text: {text:?}");
    let expected = format!("echo: {query}");
    if text == expected {
        println!("[roundtrip] OK — round-trip verified (final text matches echo_result, chunks filtered)");
    } else {
        println!(
            "[roundtrip] MISMATCH — expected {expected:?}, got {text:?} (chunks NOT filtered?)"
        );
    }

    client.destroy().await?;
    Ok(())
}
