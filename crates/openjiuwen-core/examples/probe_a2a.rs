//! A2A wire-compatibility probe — verifies the Rust LF client can talk to the
//! Python nav/pc A2A servers (which use the a2a-sdk with `enable_v0_3_compat`).
//!
//! Run with nav up:  `python -m src.jiuwen_nav.a2a_server`
//! then:             `cargo run -p openjiuwen-core --example probe_a2a -- --endpoint http://127.0.0.1:8001/a2a/jsonrpc/ --query "从北京到天津多远"`
//!
//! Exercises: lazy client build (local AgentCard, no well-known fetch),
//! send_streaming (SSE), _chunk filtering, terminal text collection.

use std::sync::Arc;

use futures::StreamExt;

use openjiuwen_core::extension::a2a::{build_client, A2aClient, A2aClientConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    openjiuwen_core::logging::init();

    let mut endpoint = "http://127.0.0.1:8001/a2a/jsonrpc/".to_string();
    let mut query = "从北京到天津多远".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--endpoint" => endpoint = args.next().expect("--endpoint needs a value"),
            "--query" => query = args.next().expect("--query needs a value"),
            _ => {}
        }
    }

    println!("[probe] endpoint={endpoint} query={query:?}");

    let config = A2aClientConfig {
        endpoint: endpoint.clone(),
        streaming: true,
    };
    let client: Arc<dyn A2aClient> = build_client(config);

    // 1) Streaming: collect all events, print each, then the final text.
    let req = serde_json::json!({ "query": query.clone(), "conversation_id": "probe-1" });
    println!("[probe] send_streaming...");
    let mut stream = client.send_streaming(&req, 60.0).await?;
    let mut event_count = 0usize;
    while let Some(item) = stream.next().await {
        match item {
            Ok(ev) => {
                event_count += 1;
                let kind = match &ev {
                    openjiuwen_core::extension::a2a::A2aEvent::Task { .. } => "Task",
                    openjiuwen_core::extension::a2a::A2aEvent::Message { .. } => "Message",
                    openjiuwen_core::extension::a2a::A2aEvent::StatusUpdate { .. } => {
                        "StatusUpdate"
                    }
                    openjiuwen_core::extension::a2a::A2aEvent::ArtifactUpdate { .. } => {
                        "ArtifactUpdate"
                    }
                };
                println!("[probe]   event #{event_count}: {kind}");
            }
            Err(e) => {
                println!("[probe]   stream error: {}", e.message());
                break;
            }
        }
    }
    println!("[probe] stream ended, {event_count} events total");

    // 2) Non-streaming send_message (re-sends, collects final text).
    println!("[probe] send_message...");
    let text = client.send_message(&req, 60.0).await?;
    println!("[probe] final text: {text:?}");

    client.destroy().await?;
    println!("[probe] done");
    Ok(())
}
