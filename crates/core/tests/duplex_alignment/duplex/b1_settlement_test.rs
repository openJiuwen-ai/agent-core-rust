use super::*;
use serde_json::{json, Value};
use tokio::sync::Notify;

#[derive(Default)]
struct HeldCallbacks {
    ports: Arc<RecordingPorts>,
    seal: Notify,
    persist: Notify,
}

#[async_trait]
impl Output for HeldCallbacks {
    async fn send(&self, view: &View, seq: u64, text: String) -> PortResult<Receipt> {
        self.ports.send(view, seq, text).await
    }

    async fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<Receipt> {
        let receipt = self.ports.seal(view, cursor, completion).await;
        if view.origin_id == "u3" {
            self.seal.notified().await;
        }
        receipt
    }
}

#[async_trait]
impl Context for HeldCallbacks {
    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        let receipts = self.ports.persist(write).await;
        if write.revision == 3 {
            self.persist.notified().await;
        }
        receipts
    }
}

async fn start(role: &str) -> (Scenario, Arc<HeldCallbacks>, impl Fn(&str) -> Vec<Value>) {
    let held = Arc::new(HeldCallbacks::default());
    let ports = held.ports.clone();
    ports.policies.lock().unwrap().extend([
        ("local".into(), Policy::default()),
        (
            "long".into(),
            Policy {
                execution_class: ExecutionClass::Long,
                ..Default::default()
            },
        ),
    ]);
    let mut bindings = ports.bindings();
    bindings.output = held.clone();
    let context = held.clone();
    bindings.context_factory = Arc::new(move |_, _| context.clone());
    let traces = Arc::new(Mutex::new(Vec::new()));
    let observed = traces.clone();
    let mut config = definition(
        r#"{"concurrentPolicy":true,"maxConcurrentToolCalls":2,"mergeJudgmentEnabled":false}"#,
    );
    config.role = role.into();
    let agent = SessionEngine::start_with_diagnostics(config, bindings, move |_, status, event| {
        if status == "TRACE" {
            observed.lock().unwrap().push(event);
        }
    })
    .unwrap();
    let trace = move |action: &str| -> Vec<Value> {
        traces
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == action)
            .cloned()
            .collect()
    };
    assert_eq!(
        agent.refresh_capabilities("tenant", "local").await.status,
        "APPLIED"
    );
    let session = agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    let s = Scenario {
        ports,
        agent,
        session,
        da: role == "DA",
    };
    (s, held, trace)
}

async fn cancel_waiting_long(s: &Scenario, trace: &impl Fn(&str) -> Vec<Value>) {
    s.turn("u1", vec![call("s1")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.turn("u2", vec![call("s2"), named("l2", "long")]).await;
    s.report(1, fact(ReportKind::Started, "")).await;
    assert_eq!(trace("B2")[0]["call"], "l2");
    assert_eq!(trace("B2")[0]["facts"]["blockers"], json!(["s1"]));

    // 两个执行槽都未归还，S3 无法通过新的容量授权触发下一次结算。
    s.tool(1, "ok2").await;
    assert_eq!(trace("RESULT")[0]["call"], "s2");
    assert!(trace("TOOL_STOPPED").is_empty());
    assert!(trace("READY").is_empty());
    s.turn("u3", vec![call("s3")]).await;
    let cancel = &trace("CANCEL")[0];
    assert_eq!(cancel["detail"], "B1");
    assert_eq!(cancel["call"], "l2");
    assert_eq!(cancel["facts"]["challenger"], "s3");
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    let ready = trace("READY");
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0]["received"], cancel["received"]);
    assert_eq!(ready[0]["at"], cancel["at"]);
    assert_eq!(ready[0]["facts"]["members"], json!(["s2"]));
    assert_eq!(s.count(), 4);
    assert_eq!(s.last().input[0].call_id.as_deref(), Some("s2"));
    assert_eq!(s.bodies(), ["ok2"]);
}

#[tokio::test(start_paused = true)]
async fn cancelling_waiting_long_releases_sibling_before_unrelated_callbacks() {
    let (s, held, trace) = start("SA").await;
    cancel_waiting_long(&s, &trace).await;
    advance(2000).await;
    assert_eq!(trace("OUTPUT").len(), 2);
    assert_eq!(trace("PERSISTED").len(), 2);
    held.seal.notify_one();
    pump().await;
    held.persist.notify_one();
    pump().await;
    assert_eq!(trace("OUTPUT").len(), 3);
    assert_eq!(trace("PERSISTED").len(), 3);
    assert_eq!(trace("READY").len(), 1);
    assert_eq!(s.count(), 4);
}

#[tokio::test(start_paused = true)]
async fn delegated_result_keeps_its_target_and_does_not_wait_for_physical_stop() {
    let (s, held, trace) = start("DA").await;
    cancel_waiting_long(&s, &trace).await;
    assert_eq!(s.last().view.output_target, "reply-u2");
    assert!(trace("TOOL_STOPPED").is_empty());

    let slot = s
        .starts
        .lock()
        .unwrap()
        .iter()
        .position(|start| matches!(start, Start::Tool(1)))
        .unwrap();
    s.stop(slot, "APPLIED");
    pump().await;
    let stopped = &trace("TOOL_STOPPED")[0];
    assert_eq!(stopped["call"], "s2");
    assert!(
        trace("READY")[0]["received"].as_u64().unwrap() < stopped["received"].as_u64().unwrap()
    );
    assert_eq!(s.calls.lock().unwrap()[2].call.call_id, "s3");
    held.seal.notify_one();
    held.persist.notify_one();
    s.finish("news", vec![]).await;
    assert_eq!(trace("READY").len(), 1);
    let replies = s.replies.lock().unwrap();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].target, "reply-u2");
    assert_eq!(replies[0].kind, "FINAL");
}
