//! End-to-end smoke test for the `openjiuwen-spawn` binary (B1).
//!
//! Spawns the `openjiuwen-spawn` binary with piped stdio and exercises the
//! JSON-line IPC protocol end-to-end: a non-streaming `INPUT` -> `DONE`, a
//! streaming `INPUT` -> `STREAM_CHUNK`(s) + `DONE`, a `HEALTH_CHECK` ->
//! `HEALTH_CHECK_RESPONSE`, and a `SHUTDOWN` -> `SHUTDOWN_ACK`.
//!
//! This validates the full B1 loop: parent-side `MessageProtocol` ->
//! `openjiuwen-spawn` stdin -> `SpawnAgentFactory::create("echo")` ->
//! `Runner::run_agent[_streaming]` -> `MessageProtocol` -> parent stdout.

use std::io::BufReader;
use std::process::{Command, Stdio};

use openjiuwen_core::runner::spawn::{Message, MessageProtocol, MessageType};

/// Path to the built `openjiuwen-spawn` binary. Cargo sets
/// `CARGO_BIN_EXE_<name>` for integration tests in the same crate; the exact
/// spelling of `<name>` for a hyphenated bin varies across cargo versions
/// (kept-as-is vs. hyphen->underscore), so probe both via `option_env!`.
/// `option_env!` resolves at compile time; the `or_else`/`expect` here run
/// trivially at runtime (kept in a `fn`, not a `const`, because `Option::or_else`
/// is not const on Rust 1.75).
fn spawn_bin() -> &'static str {
    option_env!("CARGO_BIN_EXE_openjiuwen_spawn")
        .or_else(|| option_env!("CARGO_BIN_EXE_openjiuwen-spawn"))
        .expect("CARGO_BIN_EXE not set; run via `cargo test -p openjiuwen-spawn`")
}

fn spawn_child() -> std::process::Child {
    Command::new(spawn_bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn openjiuwen-spawn")
}

fn send(stdin: &mut std::process::ChildStdin, msg: &Message) {
    MessageProtocol::serialize_message_to_stream(msg, stdin).expect("write msg");
}

fn recv(reader: &mut BufReader<std::process::ChildStdout>) -> Message {
    MessageProtocol::deserialize_message_from_stream(reader)
        .expect("read msg")
        .expect("EOF before a message arrived")
}

#[test]
fn smoke_invoke_done() {
    let mut child = spawn_child();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let input = Message::new(
        MessageType::Input,
        serde_json::json!({
            "agent_config": {"agent_kind": "rust_agent", "agent_type": "echo", "init_kwargs": {}},
            "inputs": {"query": "hello"}
        }),
    );
    send(&mut stdin, &input);
    let resp = recv(&mut stdout);
    assert_eq!(resp.message_type, MessageType::Done);
    // Echo agent returns inputs unchanged -> result == inputs.
    assert_eq!(resp.payload.unwrap()["result"]["query"], "hello");

    // Clean shutdown.
    send(
        &mut stdin,
        &Message::new(MessageType::Shutdown, serde_json::json!({})),
    );
    let ack = recv(&mut stdout);
    assert_eq!(ack.message_type, MessageType::ShutdownAck);
    let _ = child.wait();
}

#[test]
fn smoke_streaming_chunk_then_done() {
    let mut child = spawn_child();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let input = Message::new(
        MessageType::Input,
        serde_json::json!({
            "agent_config": {"agent_kind": "rust_agent", "agent_type": "echo", "init_kwargs": {}},
            "inputs": {"query": "stream-me"},
            "streaming": true
        }),
    );
    send(&mut stdin, &input);

    let mut got_chunk = false;
    let mut got_done = false;
    // Read up to a few messages; expect >=1 STREAM_CHUNK then DONE.
    for _ in 0..8 {
        let msg = recv(&mut stdout);
        match msg.message_type {
            MessageType::StreamChunk => got_chunk = true,
            MessageType::Done => {
                got_done = true;
                break;
            }
            other => panic!("unexpected message type during streaming: {:?}", other),
        }
    }
    assert!(got_chunk, "expected at least one STREAM_CHUNK");
    assert!(got_done, "expected DONE after STREAM_CHUNK(s)");

    send(
        &mut stdin,
        &Message::new(MessageType::Shutdown, serde_json::json!({})),
    );
    assert_eq!(recv(&mut stdout).message_type, MessageType::ShutdownAck);
    let _ = child.wait();
}

#[test]
fn smoke_health_check() {
    let mut child = spawn_child();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let hc = Message::new(MessageType::HealthCheck, serde_json::json!({}));
    send(&mut stdin, &hc);
    let resp = recv(&mut stdout);
    assert_eq!(resp.message_type, MessageType::HealthCheckResponse);
    // Echoes back the originating message_id.
    assert_eq!(resp.message_id, hc.message_id);

    send(
        &mut stdin,
        &Message::new(MessageType::Shutdown, serde_json::json!({})),
    );
    assert_eq!(recv(&mut stdout).message_type, MessageType::ShutdownAck);
    let _ = child.wait();
}

#[test]
fn smoke_unknown_agent_type_errors() {
    let mut child = spawn_child();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let input = Message::new(
        MessageType::Input,
        serde_json::json!({
            "agent_config": {"agent_kind": "rust_agent", "agent_type": "no-such-builder", "init_kwargs": {}},
            "inputs": {"query": "x"}
        }),
    );
    send(&mut stdin, &input);
    let resp = recv(&mut stdout);
    assert_eq!(resp.message_type, MessageType::Error);
    // No builder registered for `no-such-builder` -> ConfigError.
    assert!(resp.payload.unwrap()["error"]
        .as_str()
        .unwrap()
        .contains("no-such-builder"));

    send(
        &mut stdin,
        &Message::new(MessageType::Shutdown, serde_json::json!({})),
    );
    assert_eq!(recv(&mut stdout).message_type, MessageType::ShutdownAck);
    let _ = child.wait();
}
