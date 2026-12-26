use super::*;
use openjiuwen_core::a2a::server::{
    runner_a2a_agent_handler::RunnerA2aAgentHandler, A2aAgentHandler, A2aRequestContext,
    AgentExecutor, ExecutorContext, Message, Part, Role, RustA2aExecutor, StreamResponse,
    TaskState,
};

fn request(task: &str, session: &str, query: &str) -> ExecutorContext {
    let mut message = Message::new(Role::User, vec![Part::text(query)]);
    message.context_id = Some(session.into());
    ExecutorContext {
        message: Some(message),
        task_id: task.into(),
        stored_task: None,
        context_id: "fallback".into(),
        metadata: None,
        user: None,
        service_params: Default::default(),
        tenant: None,
    }
}

#[tokio::test]
async fn runner_native_and_a2a_share_only_the_requested_context() {
    let id = "duplex-cross-entry";
    let (agent, listener) = register(id, false).await;
    let server = async {
        for (length, query) in [(2, "原生"), (4, "标准"), (6, "远程"), (2, "其他")] {
            let (socket, body) = next_request(&listener).await;
            let messages = body["messages"].as_array().unwrap();
            assert_eq!(messages.len(), length, "{body}");
            assert_eq!(messages.last().unwrap()["content"], query);
            if length == 6 {
                assert_eq!(messages[2]["content"], "回复原生");
                assert_eq!(messages[4]["content"], "回复标准");
            }
            complete(
                socket,
                json!({"role":"assistant","content":format!("回复{query}")}),
            )
            .await;
        }
    };
    let client = async {
        let scope = || create_agent_session(Some("mixed"), Some(id));
        agent
            .invoke_controller(json!({"query":"原生"}), &scope())
            .await
            .unwrap();
        let reply = Runner::run_agent(AgentRef::Id(id.into()), json!("标准"), Some(scope())).await;
        assert_eq!(reply.get_value().unwrap()["output"], "回复标准");
        let handler = RunnerA2aAgentHandler::new(id);
        for (session, query) in [("mixed", "远程"), ("separate", "其他")] {
            let context = A2aRequestContext::builder()
                .task_id(format!("task-{session}"))
                .session_id(session)
                .build();
            let reply = handler
                .invoke(json!({"query":query}), &context)
                .await
                .unwrap();
            assert_eq!(reply["response"], format!("回复{query}"));
        }
        let context = A2aRequestContext::builder()
            .task_id("invalid-request")
            .build();
        assert!(handler.invoke(json!({}), &context).await.is_err());
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(server, client);
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[tokio::test]
async fn executor_stream_settles_once_without_duplicating_deltas() {
    let (agent, listener) = register("duplex-executor", true).await;
    let executor = RustA2aExecutor::new(agent.card().id());
    let server = async {
        let (socket, body) = next_request(&listener).await;
        assert_eq!(body["messages"][1]["content"], "远程请求");
        answer_stream(socket).await;
    };
    let client = async {
        let mut stream = executor.execute(request("bridge-task", "bridge-scope", "远程请求"));
        let mut text = String::new();
        let mut tasks = 0;
        let mut last_chunks = 0;
        let mut saw_delta = false;
        while let Some(event) = stream.next().await {
            match event.unwrap() {
                StreamResponse::ArtifactUpdate(update) => {
                    if update.last_chunk == Some(true) {
                        last_chunks += 1;
                    } else {
                        saw_delta = true;
                    }
                    if update.append != Some(true) {
                        text.clear();
                    }
                    for part in update.artifact.parts {
                        text.push_str(part.as_text().unwrap());
                    }
                }
                StreamResponse::Task(task) => {
                    tasks += 1;
                    assert_eq!(task.id, "bridge-task");
                    assert_eq!(task.context_id, "bridge-scope");
                    assert_eq!(task.status.state, TaskState::Completed);
                    assert_eq!(
                        task.status.message.unwrap().parts[0].as_text(),
                        Some("你好")
                    );
                }
                _ => {}
            }
        }
        assert!(saw_delta);
        assert_eq!((last_chunks, tasks), (1, 1));
        assert_eq!(text, "你好");
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(server, client);
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[tokio::test]
async fn handler_cancel_and_dropped_executor_receiver_stop_pending_work() {
    let id = "duplex-disconnect";
    let (agent, listener) = register(id, false).await;
    timeout(Duration::from_secs(8), async {
        let handler = RunnerA2aAgentHandler::new(id);
        let context = A2aRequestContext::builder()
            .task_id("cancel-in-process")
            .session_id("same")
            .build();
        let cancel = async {
            let (mut blocked, _) = next_request(&listener).await;
            handler.cancel(context.task_id());
            assert!(matches!(blocked.read(&mut [0]).await, Ok(0) | Err(_)));
        };
        let (_, reply) = tokio::join!(cancel, handler.invoke(json!({"query":"取消"}), &context));
        assert!(reply.is_err());
        let executor = RustA2aExecutor::new(id);
        let stream = executor.execute(request("disconnect", "same", "断开"));
        let (mut blocked, _) = next_request(&listener).await;
        drop(stream);
        assert!(matches!(blocked.read(&mut [0]).await, Ok(0) | Err(_)));
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[tokio::test]
async fn runner_can_preempt_an_unfinished_a2a_turn_in_the_same_session() {
    let id = "duplex-preempt";
    let (agent, listener) = register(id, false).await;
    let executor = RustA2aExecutor::new(id);
    timeout(Duration::from_secs(12), async {
        let mut first = executor.execute(request("superseded", "live-scope", "上一轮"));
        let (mut blocked, _) = next_request(&listener).await;
        // 保持首轮连接不返回，验证第二个入口能够触发引擎自身的抢占策略。
        let second = Runner::run_agent(
            AgentRef::Id(id.into()),
            json!({"query":"切换任务"}),
            Some(create_agent_session(Some("live-scope"), Some(id))),
        );
        let provider = async {
            let (socket, request) = next_request(&listener).await;
            let last = request["messages"].as_array().unwrap().last().unwrap();
            assert_eq!(last["content"], "切换任务");
            complete(socket, json!({"role":"assistant","content":"新答案"})).await;
            assert!(matches!(blocked.read(&mut [0]).await, Ok(0) | Err(_)));
        };
        let (second, _) = tokio::join!(second, provider);
        assert_eq!(second.get_value().unwrap()["output"], "新答案");
        let mut states = Vec::new();
        while let Some(event) = first.next().await {
            match event.unwrap() {
                StreamResponse::Task(task) => states.push(task.status.state),
                StreamResponse::ArtifactUpdate(_) => panic!("被抢占的轮次不应输出新答案"),
                _ => {}
            }
        }
        assert_eq!(states, [TaskState::Canceled]);
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[tokio::test]
async fn cancellation_targets_one_task_while_another_context_is_running() {
    let id = "duplex-cancel";
    let (agent, listener) = register(id, false).await;
    let executor = RustA2aExecutor::new(id);
    timeout(Duration::from_secs(10), async {
        let mut first = executor.execute(request("cancel-me", "A", "挂起"));
        let (mut blocked, _) = next_request(&listener).await;
        let mut other = executor.execute(request("still-active", "B", "另一轮"));
        let (socket, body) = next_request(&listener).await;
        assert_eq!(body["messages"][1]["content"], "另一轮");
        let cancelled = executor
            .cancel(request("cancel-me", "A", ""))
            .next()
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(cancelled, StreamResponse::Task(t) if t.status.state == TaskState::Canceled)
        );
        assert!(matches!(blocked.read(&mut [0]).await, Ok(0) | Err(_)));
        complete(socket, json!({"role":"assistant","content":"不受影响"})).await;
        while let Some(event) = first.next().await {
            assert!(!matches!(
                event.unwrap(),
                StreamResponse::Task(_) | StreamResponse::ArtifactUpdate(_)
            ));
        }
        let mut completed = false;
        while let Some(event) = other.next().await {
            if let StreamResponse::Task(task) = event.unwrap() {
                assert_eq!(task.status.state, TaskState::Completed);
                completed = true;
            }
        }
        assert!(completed);
        let mut resume = executor.execute(request("resume", "A", "继续"));
        let (socket, _) = next_request(&listener).await;
        complete(socket, json!({"role":"assistant","content":"可继续"})).await;
        let mut response = None;
        while let Some(event) = resume.next().await {
            if let StreamResponse::Task(task) = event.unwrap() {
                response = task.status.message;
            }
        }
        assert_eq!(response.unwrap().parts[0].as_text(), Some("可继续"));
    })
    .await
    .unwrap();
    unregister(&agent).await;
}

#[cfg(feature = "a2a_client")]
#[tokio::test]
async fn real_jsonrpc_server_calls_registered_duplex_agent() {
    use openjiuwen_core::a2a::{
        client::{A2aClient, A2aClientConfig, LfA2aClient},
        server::{build_card_from_json, serve_with_listener},
    };
    let (agent, model) = register("duplex-http", false).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/a2a/jsonrpc/", listener.local_addr().unwrap());
    let card = build_card_from_json(&json!({"name":"duplex-http","endpoint":endpoint})).unwrap();
    let (stop, shutdown) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve_with_listener(
        card,
        RustA2aExecutor::new(agent.card().id()),
        listener,
        async move {
            let _ = shutdown.await;
        },
        None,
    ));
    let provider = async {
        let (socket, body) = next_request(&model).await;
        assert_eq!(body["messages"][1]["content"], "实际请求", "{body}");
        complete(socket, json!({"role":"assistant","content":"双工响应"})).await;
    };
    let client = async {
        let client = LfA2aClient::new(A2aClientConfig::new(endpoint));
        let reply = client
            .send_message(&json!({"query":"实际请求"}), 7.0)
            .await
            .unwrap();
        assert!(reply.contains("双工响应"), "{reply}");
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(provider, client);
    })
    .await
    .unwrap();
    let _ = stop.send(());
    server.await.unwrap().unwrap();
    unregister(&agent).await;
}
