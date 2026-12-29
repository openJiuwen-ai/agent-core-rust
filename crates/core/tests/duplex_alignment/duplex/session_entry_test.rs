use super::*;
use openjiuwen_core::duplexagent::{DuplexReActAgent, Endpoint, SessionObserver, SessionOutput};

// T 的 origin_id 是工具批次标识。和宿主一样，按引擎绑定的输入查找端点。
fn owner(view: &View) -> &str {
    view.environment.get("inputId").unwrap_or(&view.origin_id)
}

#[derive(Default)]
struct Observer(Mutex<Vec<String>>);

#[async_trait]
impl SessionObserver for Observer {
    async fn on_segment(&self, view: &View, seq: u64, text: &str) -> PortResult<()> {
        self.0
            .lock()
            .unwrap()
            .push(format!("{}:{seq}:{text}", owner(view)));
        Ok(())
    }
    fn on_sealed(&self, view: &View, _: u64, _: &str, text: &str) -> PortResult<()> {
        self.0
            .lock()
            .unwrap()
            .push(format!("{}.{}={text}", owner(view), view.source));
        Ok(())
    }
    fn on_failure(&self, _: &View, _: &PortError) {
        self.0.lock().unwrap().push("error".into());
    }
    fn on_end(&self, _: &View, reason: &str) {
        self.0.lock().unwrap().push(reason.into());
    }
}

async fn open(
    boundary: ReceiptBoundary,
) -> (
    Arc<DuplexReActAgent>,
    Session,
    Arc<RecordingPorts>,
    Arc<Observer>,
) {
    let ports = Arc::new(RecordingPorts::default());
    ports
        .policies
        .lock()
        .unwrap()
        .insert("local".into(), Policy::default());
    let receiver = Arc::new(Observer::default());
    let endpoint = Arc::new(Endpoint::new(receiver.clone()));
    let mut bindings = ports.bindings();
    bindings.output = Arc::new(SessionOutput::new(move |v| {
        (owner(v) == "u1").then(|| endpoint.clone())
    }));
    let agent = match boundary {
        ReceiptBoundary::Commit => DuplexReActAgent::for_sessions(definition("{}"), bindings),
        _ => {
            DuplexReActAgent::for_sessions_with_options(definition("{}"), bindings, boundary, None)
        }
    }
    .unwrap();
    assert_eq!(
        agent.refresh_capabilities("tenant", "local").await.status,
        "APPLIED"
    );
    let session = agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    (agent, session, ports, receiver)
}

async fn start(session: &Session, ports: &RecordingPorts) -> RequestReceipt {
    let request = session.submit(input("u1"));
    pump().await;
    assert_eq!(request.admitted().await.status, "ADMITTED");
    let sink = ports.sinks.lock().unwrap()[0].clone();
    assert_eq!(
        sink.accept(frame(1, "", vec![call("t11")])).status,
        "ACCEPTED"
    );
    pump().await;
    assert_eq!(ports.bound.lock().unwrap().len(), 1);
    assert_eq!(
        *ports.invocations.lock().unwrap(),
        ["before:u1", "after:u1"]
    );
    request
}

#[tokio::test(start_paused = true)]
async fn same_submit_and_tool_delivery_for_both_receipt_boundaries() {
    for boundary in [ReceiptBoundary::Commit, ReceiptBoundary::AfterFollowUps] {
        let (agent, session, ports, observer) = open(boundary).await;
        let request = start(&session, &ports).await;
        let second = session.submit(input("u1"));
        let early = tokio::time::timeout(Duration::from_millis(1), request.completed()).await;
        assert_eq!(early.is_ok(), boundary == ReceiptBoundary::Commit);
        let tool = ports.bound.lock().unwrap()[0].clone();
        tool.report(fact(ReportKind::Completed, "late"));
        pump().await;
        let sink = ports.sinks.lock().unwrap()[1].clone();
        sink.accept(frame(1, "spoken", vec![]));
        pump().await;
        let done = second.completed().await;
        assert_eq!(done.status, "COMMITTED");
        assert_eq!(request.completed().await, done);
        assert_eq!(ports.invocations.lock().unwrap().len(), 2);
        let output = observer.0.lock().unwrap().clone();
        assert_eq!(
            output.iter().filter(|s| *s == "u1.T=spoken").count(),
            1,
            "{output:?}"
        );
        assert_eq!(agent.stop_sessions("CANCEL").await.status, "APPLIED");
    }
}

#[tokio::test(start_paused = true)]
async fn cancel_after_commit_is_terminal_and_late_tool_cannot_speak() {
    let (agent, session, ports, observer) = open(ReceiptBoundary::AfterFollowUps).await;
    let request = start(&session, &ports).await;
    let cancel = session
        .cancel(Target::Input("u1".into()), "cancelled by user")
        .await;
    assert_eq!(cancel.status, "APPLIED");
    let done = request.completed().await;
    assert_eq!(done.status, "CANCELLED");
    assert_eq!(done.reason, "cancelled by user");
    let before = observer.0.lock().unwrap().clone();
    let tool = ports.bound.lock().unwrap()[0].clone();
    tool.report(fact(ReportKind::Completed, "too late"));
    pump().await;
    assert_eq!(*observer.0.lock().unwrap(), before);
    assert_eq!(ports.requests.lock().unwrap().len(), 1);
    assert_eq!(agent.stop_sessions("CANCEL").await.status, "APPLIED");
}

#[tokio::test(start_paused = true)]
async fn closing_after_commit_fails_only_the_unfinished_receipt() {
    let (agent, session, ports, _) = open(ReceiptBoundary::AfterFollowUps).await;
    let request = start(&session, &ports).await;
    assert_eq!(session.release("offline").await.status, "APPLIED");
    let done = request.completed().await;
    assert_eq!(done.status, "FAILED");
    assert!(done.reason.contains("Session closed before completion"));
    assert_eq!(done.version, ports.writes.lock().unwrap()[0].revision);
    assert_eq!(ports.invocations.lock().unwrap().len(), 2);
    assert_eq!(agent.stop_sessions("CANCEL").await.status, "APPLIED");
}

#[tokio::test(start_paused = true)]
async fn endpoint_deduplicates_segments_reports_gaps_and_never_retargets() {
    let s = Scenario::new("{}").await;
    s.user("u1").await;
    let mut view = s.last().view;
    let observer = Arc::new(Observer::default());
    let endpoint = Arc::new(Endpoint::new(observer.clone()));
    let out = SessionOutput::new(move |v| (owner(v) == "u1").then(|| endpoint.clone()));
    out.send(&view, 1, "A".into()).await.unwrap();
    out.send(&view, 1, "duplicate".into()).await.unwrap();
    assert!(out.send(&view, 3, "gap".into()).await.is_err());
    assert!(out.seal(&view, 2, "early").await.is_err());
    out.seal(&view, 1, "done").await.unwrap();
    out.seal(&view, 1, "duplicate").await.unwrap();
    let old = view.clone();
    view.segment_seq += 1;
    view.source = "T".into();
    out.send(&view, 1, "B".into()).await.unwrap();
    out.send(&old, 2, "stale".into()).await.unwrap();
    out.seal(&view, 1, "done").await.unwrap();
    out.end(&view, "stop").await.unwrap();
    view.environment.insert("inputId".into(), "u2".into());
    assert_eq!(
        out.send(&view, 1, "C".into()).await.unwrap().status,
        "CLOSED"
    );
    assert_eq!(out.seal(&view, 0, "done").await.unwrap().status, "CLOSED");
    assert_eq!(out.end(&view, "stop").await.unwrap().status, "CLOSED");
    assert_eq!(
        *observer.0.lock().unwrap(),
        ["u1:1:A", "error", "error", "u1.U=A", "u1:1:B", "u1.T=B", "stop"]
    );
}
