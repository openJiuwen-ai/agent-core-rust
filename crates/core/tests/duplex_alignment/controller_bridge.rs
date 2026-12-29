//! 从公开入口验证普通文本和工具回合，服务只监听回环地址。
use openjiuwen_core::{
    agents::{AgentCard, ReActConfig},
    controller::ControllerOutputConverter,
    duplexagent::{react::ReactRuntimeConfig, DuplexReActAgent, DuplexStream, StreamFrame},
    models::model_http::{PROVIDER_DEFAULT, PROVIDER_PROPERTY},
    session::{create_agent_session, StreamMode},
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

#[path = "agent_bridge.rs"]
mod agent_bridge;
#[path = "checkpoint_bridge.rs"]
mod checkpoint_bridge;

async fn host(streaming: bool) -> (Arc<DuplexReActAgent>, TcpListener) {
    named_host("control", streaming).await
}

async fn named_host(id: &str, streaming: bool) -> (Arc<DuplexReActAgent>, TcpListener) {
    configured_host(id, streaming, false).await
}

async fn configured_host(
    id: &str,
    streaming: bool,
    checkpoint: bool,
) -> (Arc<DuplexReActAgent>, TcpListener) {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = ReActConfig::new();
    let base = format!("http://{}/v1", server.local_addr().unwrap());
    config.configure_model_client("OpenAI", "test", &base, "test-model", false);
    // 请求必须到达本用例的回环服务，避免被并行测试临时注册的全局模型引擎截获。
    let client = config.model_client_config.as_mut().unwrap();
    client.extra_fields = Some(json!({(PROVIDER_PROPERTY): PROVIDER_DEFAULT}));
    let runtime = ReactRuntimeConfig::new(config, "主机指令")
        .with_streaming(streaming)
        .with_session_checkpoint(checkpoint);
    let agent = DuplexReActAgent::new(AgentCard::new(id, id, "控制器"), runtime)
        .await
        .unwrap();
    (agent, server)
}

async fn next_request(listener: &TcpListener) -> (TcpStream, Value) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut buf = Vec::new();
    loop {
        assert_ne!(socket.read_buf(&mut buf).await.unwrap(), 0);
        let Some(end) = buf.windows(4).position(|s| s == b"\r\n\r\n") else {
            continue;
        };
        let headers = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
        assert!(headers.starts_with("post /v1/chat/completions "));
        let size: usize = headers
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        if buf.len() >= end + 4 + size {
            let body: Value = serde_json::from_slice(&buf[end + 4..end + 4 + size]).unwrap();
            assert_eq!(body["model"], "test-model");
            return (socket, body);
        }
    }
}

async fn send(mut socket: TcpStream, content_type: &str, body: String) {
    let response=format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
    socket.write_all(response.as_bytes()).await.unwrap();
}

async fn complete(socket: TcpStream, answer: Value) {
    let reason = if answer["tool_calls"].is_array() {
        "tool_calls"
    } else {
        "stop"
    };
    send(
        socket,
        "application/json",
        json!({"choices":[{"index":0,"message":answer,"finish_reason":reason}]}).to_string(),
    )
    .await;
}

#[tokio::test]
async fn invoke_reuses_history_without_duplication() {
    let (agent, listener) = host(false).await;
    let server = async {
        for (index, answer) in ["明白", "第二次"].into_iter().enumerate() {
            let (socket, body) = next_request(&listener).await;
            assert_ne!(body["stream"], true);
            let messages = body["messages"].as_array().unwrap();
            assert_eq!(messages[0]["content"], "主机指令");
            assert_eq!(messages.len(), 2 + 2 * index, "{body}");
            if index == 1 {
                assert_eq!(messages[2]["content"], "明白");
            }
            complete(socket, json!({"role":"assistant","content":answer})).await;
        }
    };
    let client = async {
        for (query, expected) in [("一", "明白"), ("二", "第二次")] {
            let session = create_agent_session(Some("history"), Some("control"));
            let value = agent
                .invoke_controller(json!({"query":query}), &session)
                .await
                .unwrap();
            let result = ControllerOutputConverter::to_invoke_result(Some(&value));
            assert_eq!(result["output"], expected, "{result}");
        }
        agent.release_session("history").await;
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn streamed_answer_has_one_copy_and_a_single_terminal() {
    let (agent, listener) = host(true).await;
    let server = async {
        let (socket, request) = next_request(&listener).await;
        assert_eq!(request["stream"], true);
        let mut body = String::new();
        for delta in ["Hello", " ", "世界"] {
            let item = json!({"choices":[{"index":0,"delta":{"content":delta}}]});
            body.push_str(&format!("data: {item}\n\n"));
        }
        body.push_str("data: [DONE]\n\n");
        send(socket, "text/event-stream", body).await;
    };
    let client = async {
        let session = create_agent_session(Some("streaming"), Some("control"));
        let mut stream: DuplexStream = agent
            .stream_via_controller(
                json!({"query":"问候"}),
                &session,
                Some(vec![StreamMode::Output]),
            )
            .await
            .unwrap();
        let mut deltas = Vec::new();
        let mut terminals = 0;
        while let Some(frame) = stream.next_frame().await.unwrap() {
            match frame {
                StreamFrame::Raw(schema) if schema.type_ == "llm_output" => {
                    assert_eq!(schema.index as usize, deltas.len());
                    deltas.push(schema.payload["content"].as_str().unwrap().to_string());
                }
                StreamFrame::Chunk(chunk)
                    if chunk.controller_payload.type_ == "task_completion" =>
                {
                    terminals += 1
                }
                _ => {}
            }
        }
        assert_eq!(deltas, ["Hello", " ", "世界"]);
        assert_eq!(terminals, 1);
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

#[cfg(all(feature = "tools-local", feature = "runner"))]
#[tokio::test]
async fn tool_result_precedes_followup_and_is_not_replayed() {
    use openjiuwen_core::{
        runner::Runner,
        tools::{LocalFunction, ToolCard},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (agent, listener) = host(false).await;
    let name = "duplex_bridge_echo";
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let card = ToolCard::new(name, name, "返回传入的参数");
    let echo = LocalFunction::new(card.clone(), move |args| {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"value":args["n"]}))
    });
    Runner::global()
        .write()
        .await
        .add_tool_with_tag(Arc::new(echo), "control");
    agent.add_tool_shared(card).await.unwrap();
    let server = async {
        let (socket, request) = next_request(&listener).await;
        assert_eq!(request["tools"][0]["function"]["name"], name, "{request}");
        complete(socket,json!({"role":"assistant","tool_calls":[{"id":"c-1","type":"function","function":{"name":name,"arguments":"{\"n\":7}"}}]})).await;
        let (socket, request) = next_request(&listener).await;
        let history = request["messages"].as_array().unwrap();
        assert_eq!(history.len(), 4, "{request}");
        assert_eq!(history[2]["tool_calls"][0]["id"], "c-1");
        assert_eq!(history[3]["role"], "tool");
        assert_eq!(history[3]["tool_call_id"], "c-1");
        assert!(
            history[3]["content"].as_str().unwrap().contains('7'),
            "{request}"
        );
        complete(socket, json!({"role":"assistant","content":"结果为 7"})).await;
    };
    let client = async {
        let session = create_agent_session(Some("tools"), Some("control"));
        let result = agent
            .invoke_controller(json!({"query":"执行"}), &session)
            .await
            .unwrap();
        let value = ControllerOutputConverter::to_invoke_result(Some(&result));
        assert_eq!(value["output"], "结果为 7", "{value}");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn dropping_a_stream_cancels_only_its_turn() {
    let (agent, listener) = host(false).await;
    timeout(Duration::from_secs(8), async {
        let session = create_agent_session(Some("drop-turn"), Some("control"));
        let first = agent
            .stream_via_controller(
                json!({"query":"旧请求"}),
                &session,
                Some(vec![StreamMode::Output]),
            )
            .await
            .unwrap();
        let (mut blocked, old) = next_request(&listener).await;
        assert_eq!(old["messages"][1]["content"], "旧请求");
        drop(first);
        let server = async {
            let (socket, request) = next_request(&listener).await;
            assert_eq!(
                request["messages"].as_array().unwrap().last().unwrap()["content"],
                "新请求"
            );
            complete(socket, json!({"role":"assistant","content":"新答复"})).await;
            let mut byte = [0; 1];
            assert!(matches!(blocked.read(&mut byte).await, Ok(0) | Err(_)));
        };
        let client = async {
            let output = agent
                .invoke_controller(json!({"query":"新请求"}), &session)
                .await
                .unwrap();
            let reply = ControllerOutputConverter::to_invoke_result(Some(&output));
            assert_eq!(reply["output"], "新答复", "{reply}");
        };
        tokio::join!(server, client);
        agent.stop().await;
    })
    .await
    .unwrap();
}

#[cfg(all(feature = "tools-local", feature = "runner"))]
#[tokio::test]
async fn failed_followup_does_not_complete_as_an_empty_answer() {
    use openjiuwen_core::{
        runner::Runner,
        tools::{LocalFunction, ToolCard},
    };
    let (agent, listener) = host(false).await;
    let name = "duplex_bridge_failure_probe";
    let card = ToolCard::new(name, name, "测试工具续轮");
    Runner::global().write().await.add_tool_with_tag(
        Arc::new(LocalFunction::new(card.clone(), |_| Ok(json!("ok")))),
        "control",
    );
    agent.add_tool_shared(card).await.unwrap();
    let server = async {
        let (socket, _) = next_request(&listener).await;
        complete(socket,json!({"role":"assistant","tool_calls":[{"id":"probe","type":"function","function":{"name":name,"arguments":"{}"}}]})).await;
        let (mut socket, request) = next_request(&listener).await;
        assert_eq!(request["messages"][3]["tool_call_id"], "probe");
        socket
            .write_all(
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            )
            .await
            .unwrap();
    };
    let client = async {
        let session = create_agent_session(Some("followup-error"), Some("control"));
        let mut stream = agent
            .stream_via_controller(
                json!({"query":"工具续轮异常"}),
                &session,
                Some(vec![StreamMode::Output]),
            )
            .await
            .unwrap();
        let mut terminals = Vec::new();
        while let Some(frame) = stream.next_frame().await.unwrap() {
            if let StreamFrame::Chunk(chunk) = frame {
                let kind = chunk.controller_payload.type_;
                if kind.starts_with("task_") {
                    terminals.push(kind);
                }
            }
        }
        assert_eq!(terminals, ["task_failed"]);
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn explicit_release_starts_fresh_even_when_session_id_is_reused() {
    let (agent, listener) = host(false).await;
    let server = async {
        for text in ["旧会话", "新会话"] {
            let (socket, request) = next_request(&listener).await;
            assert_eq!(
                request["messages"].as_array().unwrap().len(),
                2,
                "{request}"
            );
            assert_eq!(request["messages"][1]["content"], text);
            complete(socket, json!({"role":"assistant","content":"收到"})).await;
        }
    };
    let client = async {
        for text in ["旧会话", "新会话"] {
            let session = create_agent_session(Some("reopen"), Some("control"));
            agent
                .invoke_controller(json!({"query":text}), &session)
                .await
                .unwrap();
            agent.release_session("reopen").await;
        }
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

#[cfg(all(feature = "tools-local", feature = "runner"))]
#[tokio::test]
async fn serial_tools_in_one_turn_do_not_block_a_second_session() {
    use openjiuwen_core::{
        runner::Runner,
        tools::{LocalFunction, ToolCard},
    };
    let (agent, listener) = host(false).await;
    let name = "duplex_bridge_independent";
    let card = ToolCard::new(name, name, "验证会话互不阻塞");
    let ready = Arc::new(tokio::sync::Notify::new());
    let entered = ready.clone();
    let (unblock, wait) = std::sync::mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let tool = LocalFunction::new(card.clone(), move |args| {
        if args["id"] == "slow" {
            entered.notify_one();
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(6))
                .expect("同一智能体的其他会话应能独立执行");
        }
        Ok(json!("done"))
    });
    Runner::global()
        .write()
        .await
        .add_tool_with_tag(Arc::new(tool), "control");
    agent.add_tool_shared(card).await.unwrap();
    let server = async {
        for id in ["slow", "fast"] {
            let (socket, request) = next_request(&listener).await;
            assert_eq!(request["messages"][1]["content"], id);
            complete(socket,json!({"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":json!({"id":id}).to_string()}}]})).await;
        }
        for id in ["fast", "slow"] {
            let (socket, request) = next_request(&listener).await;
            assert_eq!(request["messages"][3]["tool_call_id"], id);
            complete(socket, json!({"role":"assistant","content":id})).await;
        }
    };
    let agent = &agent;
    let invoke = |id: &'static str| async move {
        let session = create_agent_session(Some(id), Some("control"));
        let output = agent
            .invoke_controller(json!({"query":id}), &session)
            .await
            .unwrap();
        assert_eq!(
            ControllerOutputConverter::to_invoke_result(Some(&output))["output"],
            id
        );
    };
    let fast = async {
        ready.notified().await;
        invoke("fast").await;
        unblock.send(()).unwrap();
    };
    timeout(Duration::from_secs(5), async {
        tokio::join!(server, invoke("slow"), fast)
    })
    .await
    .unwrap();
    agent.stop().await;
}

#[tokio::test]
async fn persistent_executor_uses_the_shared_base_session() {
    use openjiuwen_core::duplexagent::turns::{
        DuplexTurnContext, DuplexTurnExecutor, SingleAgentTurnExecutor,
    };
    let (agent, listener) = host(false).await;
    let executor = SingleAgentTurnExecutor::new(agent.clone());
    let server = async {
        for count in 0..2 {
            let (socket, body) = next_request(&listener).await;
            assert_eq!(body["messages"].as_array().unwrap().len(), 2 + 2 * count);
            complete(socket, json!({"role":"assistant","content":"完成"})).await;
        }
    };
    let client = async {
        for idx in 0..2 {
            let output = executor
                .run_turn(DuplexTurnContext::new(
                    format!("turn-{idx}"),
                    "same",
                    json!({"query":"继续"}),
                ))
                .await
                .unwrap();
            assert_eq!(output["output"], "完成");
        }
        agent.stop().await;
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
}

// 首项是被合并的输入，末项是本批输出的接收者。取消其中任意一个都必须重新冻结剩余结果。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_a_contributor_restarts_only_the_surviving_tool_result() {
    for cancel_first in [true, false] {
        timeout(
            Duration::from_secs(10),
            cancel_during_merged_inference(cancel_first),
        )
        .await
        .expect("remaining input must not wait for the cancelled model");
    }
}

async fn cancel_during_merged_inference(cancel_first: bool) {
    use openjiuwen_core::{
        duplexagent::turns::{DuplexTurnContext, DuplexTurnExecutor, SingleAgentTurnExecutor},
        runner::Runner,
        tools::{LocalFunction, ToolCard},
    };
    let id = if cancel_first {
        "cancel_first"
    } else {
        "cancel_owner"
    };
    let (agent, listener) = named_host(id, false).await;
    assert!(agent.configure_window(6000, 0).unwrap());
    assert!(!agent.configure_window(1, 0).unwrap());
    let name = format!("merged_tool_{id}");
    let card = ToolCard::new(&name, &name, "验证合并后撤销单个输入");
    let (start_tx, mut starts) = tokio::sync::mpsc::unbounded_channel();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let tool = LocalFunction::new(card.clone(), move |args| {
        let tool_id = args["id"].as_str().unwrap();
        start_tx.send(tool_id.to_owned()).unwrap();
        if tool_id == "T11" {
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(8))
                .unwrap();
        }
        Ok(json!(tool_id))
    });
    Runner::global()
        .write()
        .await
        .add_tool_with_tag(Arc::new(tool), id);
    agent.add_tool_shared(card).await.unwrap();
    let executor = Arc::new(SingleAgentTurnExecutor::new(agent.clone()));
    let start = |input: &'static str| {
        let executor = executor.clone();
        tokio::spawn(async move {
            executor
                .run_turn(DuplexTurnContext::new(
                    input,
                    "session",
                    json!({"query":input}),
                ))
                .await
        })
    };
    let plan = |tool_id: &str| {
        json!({"role":"assistant","tool_calls":[{
            "id":tool_id,"type":"function","function":{"name":name,
            "arguments":json!({"id":tool_id}).to_string()}
        }]})
    };
    let first = start("first");
    complete(next_request(&listener).await.0, plan("T11")).await;
    assert_eq!(starts.recv().await.as_deref(), Some("T11"));
    let second = start("second");
    complete(next_request(&listener).await.0, plan("T21")).await;
    assert_eq!(starts.recv().await.as_deref(), Some("T21"));
    release.send(()).unwrap();
    let (obsolete, merged) = next_request(&listener).await;
    let tool_ids = |body: &Value| {
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["tool_call_id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert_eq!(tool_ids(&merged), ["T11", "T21"]);
    let (cancel, other, expected) = if cancel_first {
        (first, second, "T21")
    } else {
        (second, first, "T11")
    };
    cancel.abort();
    assert!(cancel.await.unwrap_err().is_cancelled());
    let (current, request) = next_request(&listener).await;
    assert_eq!(tool_ids(&request), [expected]);
    drop(obsolete);
    complete(current, json!({"role":"assistant","content":"kept"})).await;
    assert_eq!(other.await.unwrap().unwrap()["output"], "kept");
    assert!(starts.try_recv().is_err());
    agent.stop().await;
}
