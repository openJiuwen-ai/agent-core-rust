//! 使用两个独立引擎，从模型收到的请求核对会话历史。
use super::*;
use openjiuwen_core::store::checkpoint::{default_inmemory, SharedCheckpointer};

async fn turn(
    agent: &DuplexReActAgent,
    listener: &TcpListener,
    id: &str,
    query: &str,
    store: Option<SharedCheckpointer>,
) -> Vec<String> {
    let mut session = create_agent_session(Some(id), Some(agent.card().id()));
    if let Some(store) = store {
        session.set_checkpointer(Some(store));
    }
    let server = async {
        let (socket, request) = next_request(listener).await;
        complete(
            socket,
            json!({"role":"assistant","content":format!("答{query}")}),
        )
        .await;
        request["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["content"].as_str().unwrap().to_owned())
            .collect()
    };
    let client = agent.invoke_controller(json!({"query":query}), &session);
    let (messages, result) = timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
    let output = ControllerOutputConverter::to_invoke_result(Some(&result.unwrap()));
    assert_eq!(output["output"], format!("答{query}"));
    messages
}

#[tokio::test]
async fn checkpoint_is_opt_in_and_isolated_by_agent_and_session() {
    let sid = "history/恢复:01";
    let (first, server) = configured_host("restore-a", false, true).await;
    assert_eq!(
        turn(&first, &server, sid, "一", None).await,
        ["主机指令", "一"]
    );
    first.stop().await;
    drop(first);

    let (disabled, server) = named_host("restore-a", false).await;
    assert_eq!(
        turn(&disabled, &server, sid, "二", None).await,
        ["主机指令", "二"]
    );
    disabled.stop().await;
    let (other, server) = configured_host("restore-b", false, true).await;
    assert_eq!(
        turn(&other, &server, sid, "三", None).await,
        ["主机指令", "三"]
    );
    other.try_release_session(sid).await.unwrap();
    other.stop().await;

    let (next, server) = configured_host("restore-a", false, true).await;
    assert_eq!(
        turn(&next, &server, "other", "四", None).await,
        ["主机指令", "四"]
    );
    assert_eq!(
        turn(&next, &server, sid, "五", None).await,
        ["主机指令", "一", "答一", "五"]
    );
    next.try_release_session("other").await.unwrap();
    next.stop().await;

    let (fresh, server) = configured_host("restore-a", false, true).await;
    fresh.try_release_session(sid).await.unwrap();
    fresh.try_release_session(sid).await.unwrap();
    assert_eq!(
        turn(&fresh, &server, sid, "六", None).await,
        ["主机指令", "六"]
    );
    fresh.try_release_session(sid).await.unwrap();
    fresh.stop().await;
}

#[tokio::test]
async fn host_store_is_pinned_and_only_one_instance_owns_a_live_session() {
    let id = "checkpoint-owner";
    let sid = "shared";
    let store = default_inmemory();
    let (a, server) = configured_host(id, false, true).await;
    let (b, next) = configured_host(id, false, true).await;
    turn(&a, &server, sid, "先", Some(store.clone())).await;
    let mut session = create_agent_session(Some(sid), Some(id));
    session.set_checkpointer(Some(store.clone()));
    let conflict = b
        .stream_via_controller(json!({"query":"并发"}), &session, None)
        .await;
    assert!(conflict.err().unwrap().message().contains("already in use"));
    session.set_checkpointer(Some(default_inmemory()));
    let changed = a
        .stream_via_controller(json!({"query":"更换"}), &session, None)
        .await;
    assert!(changed
        .err()
        .unwrap()
        .message()
        .contains("change the checkpointer"));
    session.set_checkpointer(None);
    assert!(b
        .stream_via_controller(json!({"query":"禁用"}), &session, None)
        .await
        .is_err());
    a.stop().await;
    assert_eq!(
        turn(&b, &next, sid, "后", Some(store)).await,
        ["主机指令", "先", "答先", "后"]
    );
    b.try_release_session(sid).await.unwrap();
    b.stop().await;
}

#[cfg(all(feature = "runner", feature = "tools-local"))]
#[tokio::test]
async fn restored_calls_and_results_do_not_dispatch_tools_twice() {
    use openjiuwen_core::{
        runner::Runner,
        tools::{LocalFunction, ToolCard},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let id = "checkpoint-tools";
    let (a, server) = configured_host(id, false, true).await;
    let (b, next) = configured_host(id, false, true).await;
    let name = "duplex_checkpoint_echo";
    let count = Arc::new(AtomicUsize::new(0));
    let observed = count.clone();
    let card = ToolCard::new(name, name, "本地回显");
    let echo = LocalFunction::new(card.clone(), move |_| {
        observed.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"result":"本地回执"}))
    });
    Runner::global()
        .write()
        .await
        .add_tool_with_tag(Arc::new(echo), id);
    a.add_tool_shared(card.clone()).await.unwrap();
    b.add_tool_shared(card).await.unwrap();
    let model = async {
        let (socket, _) = next_request(&server).await;
        let call =
            json!({"id":"echo-1","type":"function","function":{"name":name,"arguments":"{}"}});
        complete(socket, json!({"role":"assistant","tool_calls":[call]})).await;
        let (socket, before) = next_request(&server).await;
        complete(socket, json!({"role":"assistant","content":"已执行"})).await;
        let (socket, after) = next_request(&next).await;
        let rows = after["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            &rows[..4],
            before["messages"].as_array().unwrap().as_slice()
        );
        assert_eq!(rows[2]["tool_calls"][0]["id"], "echo-1");
        assert_eq!(rows[3]["tool_call_id"], "echo-1");
        assert!(rows[3]["content"].as_str().unwrap().contains("本地回执"));
        assert_eq!(rows[4]["content"], "已执行");
        assert_eq!(rows[5]["content"], "结果呢");
        complete(socket, json!({"role":"assistant","content":"不重复执行"})).await;
    };
    let client = async {
        for (agent, query) in [(&a, "执行"), (&b, "结果呢")] {
            let session = create_agent_session(Some("tool-history"), Some(id));
            let result = agent
                .invoke_controller(json!({"query":query}), &session)
                .await
                .unwrap();
            let value = ControllerOutputConverter::to_invoke_result(Some(&result));
            assert!(value["output"].is_string(), "{value}");
            agent.stop().await;
        }
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(model, client)
    })
    .await
    .unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn invoke_reports_a_failed_checkpoint_even_after_the_answer_was_sealed() {
    use openjiuwen_core::{
        common::exception::{build_error, BaseError, StatusCode},
        store::checkpoint::{Checkpointer, SessionSnapshot},
    };

    struct FailedWrites;

    #[async_trait::async_trait]
    impl Checkpointer for FailedWrites {
        async fn save(&self, _: &str, _: &SessionSnapshot) -> Result<(), BaseError> {
            Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "checkpoint write failed",
            ))
        }

        async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
            Ok(None)
        }

        async fn clear(&self, _: &str) -> Result<(), BaseError> {
            Ok(())
        }
    }

    let id = "duplex-checkpoint-failure";
    let (agent, listener) = configured_host(id, false, true).await;
    let mut session = create_agent_session(Some("failed-save"), Some(id));
    session.set_checkpointer(Some(Arc::new(FailedWrites)));
    let server = async {
        let (socket, _) = next_request(&listener).await;
        complete(socket, json!({"role":"assistant","content":"回答已生成"})).await;
    };
    let mut instance = agent.agent_factory()();
    let client = instance.invoke(json!("查询温度"), Some(session));
    let (_, result) = timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .expect("检查点写入失败后应结束等待");
    let error = result.unwrap_err();
    assert!(error.message().contains("PERSIST_FAILED"), "{error}");
    agent.stop().await;
}
