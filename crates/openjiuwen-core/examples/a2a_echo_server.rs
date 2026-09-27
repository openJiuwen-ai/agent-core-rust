//! Standalone Rust A2A echo server (demo) — for round-trip validation.
//!
//! Serves the demo `EchoExecutor` on 127.0.0.1:9999. Run in one terminal:
//!   `cargo run -p openjiuwen-core --example a2a_echo_server`
//! then in another, drive the client:
//!   `cargo run -p openjiuwen-core --example probe_a2a -- --endpoint http://127.0.0.1:9999/a2a/jsonrpc/ --query hello`
//! or the round-trip probe.

use std::net::SocketAddr;

use openjiuwen_core::extension::a2a::server::serve_echo;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    openjiuwen_core::common::logging::init();
    let addr: SocketAddr = "127.0.0.1:9999".parse()?;
    let endpoint = format!("http://{addr}/a2a/jsonrpc/");
    println!("[echo-server] serving demo echo A2A server on {addr} (endpoint {endpoint})");
    println!("[echo-server] agent card: http://{addr}/.well-known/agent-card.json");
    serve_echo(&endpoint, addr)
        .await
        .map_err(|e| Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.message())))?;
    Ok(())
}
