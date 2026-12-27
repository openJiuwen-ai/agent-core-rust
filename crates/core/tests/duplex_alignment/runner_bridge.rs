use super::*;
#[cfg(feature = "a2a_server")]
#[path = "a2a_bridge.rs"]
mod a2a_bridge;
use openjiuwen_core::{
    common::TagMatchStrategy,
    runner::{AgentRef, Runner},
};

async fn register(id: &str, streaming: bool) -> (Arc<DuplexReActAgent>, TcpListener) {
    let (agent, listener) = named_host(id, streaming).await;
    Runner::resource_mgr().write().await.add_agent(
        agent.card().clone(),
        agent.agent_factory(),
        "duplex-test",
    );
    (agent, listener)
}

async fn unregister(agent: &DuplexReActAgent) {
    Runner::resource_mgr()
        .write()
        .await
        .remove_agent(
            agent.card().id(),
            &["duplex-test".into()],
            TagMatchStrategy::All,
            false,
        )
        .unwrap()
        .unwrap();
    agent.stop().await;
}

async fn answer_stream(socket: TcpStream) {
    let mut body = String::new();
    for delta in ["你", "好"] {
        let item = json!({"choices":[{"index":0,"delta":{"content":delta}}]});
        body.push_str(&format!("data: {item}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    send(socket, "text/event-stream", body).await;
}

#[tokio::test]
async fn runner_by_id_and_instance_share_history_and_stream_once() {
    let id = "duplex-runner";
    let (agent, listener) = register(id, true).await;
    let server = async {
        for expected in [2, 4, 2] {
            let (socket, body) = next_request(&listener).await;
            let messages = body["messages"].as_array().unwrap();
            assert_eq!(messages.len(), expected, "{body}");
            if expected == 4 {
                assert_eq!(messages[2]["content"], "你好");
            }
            answer_stream(socket).await;
        }
    };
    let client = async {
        let session = || Some(create_agent_session(Some("runner-scope"), Some(id)));
        let result = Runner::run_agent(AgentRef::Id(id.into()), json!("第一轮"), session()).await;
        assert!(result.is_ok(), "{:?}", result.get_error());
        assert_eq!(result.get_value().unwrap()["output"], "你好");
        let stream = Runner::run_agent_streaming(
            AgentRef::Instance(agent.agent_factory()()),
            json!({"query":"第二轮"}),
            session(),
        )
        .await
        .unwrap();
        let frames = stream.collect::<Vec<_>>().await;
        let parts = frames
            .iter()
            .filter(|f| f.type_ == "llm_output")
            .map(|f| f.payload["content"].as_str().unwrap())
            .collect::<String>();
        assert_eq!(parts, "你好", "{frames:?}");
        assert_eq!(frames.iter().filter(|f| f.type_ == "answer").count(), 1);
        let last = frames.last().unwrap();
        assert_eq!(last.type_, "answer");
        assert!(last.payload.get("output").is_none());
        agent.release_session("runner-scope").await;
        let result = Runner::run_agent(AgentRef::Id(id.into()), json!("新会话"), session()).await;
        assert_eq!(result.get_value().unwrap()["output"], "你好");
        let invalid = Runner::run_agent(AgentRef::Id(id.into()), json!({}), None).await;
        assert!(invalid.is_error());
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(server, client);
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[tokio::test]
async fn dropping_runner_stream_closes_only_its_model_request() {
    let id = "duplex-drop-stream";
    let (agent, listener) = register(id, false).await;
    timeout(Duration::from_secs(8), async {
        let mut stream = Runner::run_agent_streaming(
            AgentRef::Id(id.into()),
            json!("挂起"),
            Some(create_agent_session(Some("drop"), Some(id))),
        )
        .await
        .unwrap();
        let (mut socket, _) = tokio::select! {
            request = next_request(&listener) => request,
            frame = stream.next() => panic!("提前结束 {frame:?}"),
        };
        drop(stream);
        assert!(matches!(socket.read(&mut [0]).await, Ok(0) | Err(_)));
        let session = create_agent_session(Some("drop"), Some(id));
        let server = async {
            let (socket, _) = next_request(&listener).await;
            complete(socket, json!({"role":"assistant","content":"恢复"})).await;
        };
        let client = agent.invoke_controller(json!({"query":"继续"}), &session);
        let (_, result) = tokio::join!(server, client);
        assert_eq!(
            ControllerOutputConverter::to_invoke_result(Some(&result.unwrap()))["output"],
            "恢复"
        );
    })
    .await
    .unwrap();
    unregister(&agent).await;
}
